//! Opt-in, single-utterance capture. The audio driver owns the pinned buffer
//! until reset and unprepare succeed. Stop never triggers transcription.
// Additive live adapters below are consumed by the integrator's live-session wiring.
#![allow(dead_code)]
use super::{
    agent::safe_text,
    services::{request, Service},
    worker::{Decision, JobUi},
    Fallible,
};
use orbit_desktop::audio::live::{
    AsrReadiness, AudioEvent, AudioRoute, CaptureFailure, ConfigError, LiveCapture, LiveSpeaker,
    LiveTranscriber, MicUnavailableReason, PlaybackControls, PlaybackReport, SpeakerBackend,
    TranscribeError, VoiceConfig, VoiceEngine,
};
use orbit_desktop::audio::AudioClip as LiveClip;
use orbit_desktop::runtime::StopToken;
use std::{
    collections::VecDeque,
    hash::{BuildHasher, RandomState},
    net::{SocketAddr, TcpStream},
    sync::{mpsc::Receiver, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{w, PCWSTR, PSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Media::{
            Audio::*, Speech::*, MMSYSERR_ALLOCATED, MMSYSERR_BADDEVICEID, MMSYSERR_HANDLEBUSY,
            MMSYSERR_INVALPARAM, MMSYSERR_NODRIVER, MMSYSERR_NOTSUPPORTED, MMTIME, TIME_SAMPLES,
        },
        System::Com::*,
        System::Threading::{CreateEventW, WaitForSingleObject},
    },
};
pub const LOCAL: &str = "http://127.0.0.1:8080/inference";
pub const REMOTE: &str = "https://api.openai.com/v1/audio/transcriptions";
pub fn devices() -> u32 {
    unsafe { waveInGetNumDevs() }
}
fn wave(pcm: &[u8]) -> Vec<u8> {
    let n = pcm.len() as u32;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + n).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    for x in [16u32, 0x10001, 16000, 32000, 0x100002] {
        bytes.extend(x.to_le_bytes())
    }
    bytes.extend(b"data");
    bytes.extend(n.to_le_bytes());
    bytes.extend(pcm);
    bytes
}
fn record(ui: &JobUi, finish: Receiver<()>) -> Fallible<Vec<u8>> {
    let mut data = vec![0u8; 32000 * 20];
    let mut hdr = Box::new(WAVEHDR {
        lpData: PSTR(data.as_mut_ptr()),
        dwBufferLength: data.len() as _,
        ..Default::default()
    });
    let format = WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 1,
        nSamplesPerSec: 16000,
        nAvgBytesPerSec: 32000,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut h = HWAVEIN::default();
    let size = size_of::<WAVEHDR>() as u32;
    let error = "Microphone unavailable. Check permission or type instead.";
    ui.stop.check()?;
    unsafe {
        if waveInOpen(
            Some(&mut h),
            WAVE_MAPPER,
            &format,
            None,
            None,
            CALLBACK_NULL,
        ) != 0
        {
            return Err(error);
        }
        let prepared = waveInPrepareHeader(h, &mut *hdr, size) == 0;
        let started = prepared
            && waveInAddBuffer(h, &mut *hdr, size) == 0
            && !ui.stop.cancelled()
            && waveInStart(h) == 0;
        let start = Instant::now();
        if started {
            let _ =
                ui.status("Listening · press Finish or release Hold to talk. Stop discards audio.");
            while !ui.stop.cancelled() && start.elapsed() < Duration::from_secs(20) {
                if !matches!(
                    finish.recv_timeout(Duration::from_millis(15)),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        }
        while waveInReset(h) != 0 || (prepared && waveInUnprepareHeader(h, &mut *hdr, size) != 0) {
            let _ = ui.status("Microphone cleanup unconfirmed. No transcription.");
            std::thread::sleep(Duration::from_millis(200));
        }
        while waveInClose(h) != 0 {
            std::thread::sleep(Duration::from_millis(200))
        }
        if !started {
            return Err(error);
        }
    }
    ui.stop.check()?;
    let n = hdr.dwBytesRecorded as usize;
    if n < 3200 || n > data.len() || !n.is_multiple_of(2) {
        return Err("No clear recording. Type or try again.");
    }
    Ok(wave(&data[..n]))
}
pub fn listen(ui: &JobUi, finish: Receiver<()>, remote: bool) -> Fallible<String> {
    let clip = record(ui, finish)?;
    let url = if remote { REMOTE } else { LOCAL };
    let model = if remote {
        "gpt-transcribe · may charge"
    } else {
        "whisper.cpp · local server"
    };
    let consent=format!("Send this recording once for transcription? {model}\r\n{url}\r\nThai and English unverified. Service and OS may retain audio. Deny to discard.");
    if !matches!(ui.ask(consent, None, None)?, Decision::Allow(None)) {
        return Err("Audio discarded. Type instead.");
    }
    ui.status("Transcribing · Stop discards late results")?;
    let boundary = format!("orbit{:016x}", RandomState::new().hash_one(5));
    let mut body = Vec::new();
    for (key, value) in if remote {
        [("response_format", "json"), ("model", "gpt-transcribe")]
    } else {
        [("response_format", "json"), ("language", "auto")]
    } {
        body.extend(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
            )
            .bytes(),
        );
    }
    body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"clip.wav\"\r\nContent-Type: audio/wav\r\n\r\n").bytes());
    body.extend(clip);
    body.extend(format!("\r\n--{boundary}--\r\n").bytes());
    let result = request(&ui.stop, |client| {
        let r = client
            .post(url)
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body);
        if remote {
            Ok(r.bearer_auth(Service::OpenAI.key()?))
        } else {
            Ok(r)
        }
    })?;
    ui.stop.check()?;
    result["text"]
        .as_str()
        .filter(|s| safe_text(s))
        .map(str::to_owned)
        .ok_or("Unclear transcript. Type instead.")
}
pub fn speak(text: &str, stop: &StopToken) -> Fallible<()> {
    let err = "Windows speech output unavailable.";
    unsafe {
        let voice: ISpVoice =
            CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER).map_err(|_| err)?;
        let s: Vec<_> = text.encode_utf16().chain([0]).collect();
        stop.check()?;
        voice
            .Speak(
                PCWSTR(s.as_ptr()),
                (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as _,
                None,
            )
            .map_err(|_| err)?;
        let start = Instant::now();
        loop {
            if stop.cancelled() || start.elapsed().as_secs() >= 90 {
                voice
                    .Speak(PCWSTR::null(), SPF_PURGEBEFORESPEAK.0 as _, None)
                    .map_err(|_| "Playback cleanup unconfirmed")?;
            }
            let mut state = SPVOICESTATUS::default();
            voice
                .GetStatus(&mut state, std::ptr::null_mut())
                .map_err(|_| "Playback cleanup unconfirmed")?;
            if state.dwRunningState == SPRS_DONE.0 as u32 {
                return stop.check();
            }
            std::thread::sleep(Duration::from_millis(30))
        }
    }
}

// ---------------------------------------------------------------------------
// Additive live voice adapters (v2). Existing `listen`/`speak` entry points
// above remain available for baseline callers.
// ---------------------------------------------------------------------------

const CAPTURE_RATE: u32 = 16_000;
const CAPTURE_CHANNELS: u16 = 1;
const CAPTURE_BUFFERS: usize = 4;
const CAPTURE_FRAMES: usize = 1_600; // 100 ms of 16 kHz mono i16 per pinned buffer
const TRANSCRIBE_MODEL: &str = "gpt-transcribe";

/// Buffers handed to WinMM. The header is boxed separately so its address and
/// the sample pointer stay fixed for as long as the driver owns them.
struct PinnedBuffer {
    header: Box<WAVEHDR>,
    data: Box<[i16]>,
}

/// All resources for one opened capture device. This value is either released
/// after verified `waveInReset` + `waveInUnprepareHeader` + `waveInClose`, or
/// moved into the process-lifetime quarantine below and never freed.
struct CaptureResources {
    device: HWAVEIN,
    event: HANDLE,
    buffers: Vec<PinnedBuffer>,
    prepared: Vec<bool>,
}

// SAFETY: quarantined resources are never touched from Rust again; the OS
// driver alone may still reference their pinned buffers. The mutex only guards
// moving the value into the never-dropped quarantine vector.
unsafe impl Send for CaptureResources {}

static QUARANTINE: Mutex<Vec<CaptureResources>> = Mutex::new(Vec::new());

impl CaptureResources {
    fn release(mut self) -> Result<(), CaptureFailure> {
        unsafe {
            let device = self.device;
            let mut healthy = waveInReset(device) == 0;
            if !healthy {
                for _ in 0..3 {
                    thread::sleep(Duration::from_millis(5));
                    if waveInReset(device) == 0 {
                        healthy = true;
                        break;
                    }
                }
            }
            if healthy {
                for (index, buffer) in self.buffers.iter_mut().enumerate() {
                    if !self.prepared[index] {
                        continue;
                    }
                    let mut released = false;
                    for _ in 0..3 {
                        let header_ptr = std::ptr::from_mut(buffer.header.as_mut());
                        let code =
                            waveInUnprepareHeader(device, header_ptr, size_of::<WAVEHDR>() as u32);
                        if code == 0 {
                            released = true;
                            break;
                        }
                        thread::sleep(Duration::from_millis(5));
                    }
                    if !released {
                        healthy = false;
                        break;
                    }
                }
            }
            if healthy {
                let mut closed = false;
                for _ in 0..3 {
                    if waveInClose(device) == 0 {
                        closed = true;
                        break;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                healthy = closed;
            }
            if healthy {
                let _ = CloseHandle(self.event);
                return Ok(());
            }
        }
        // Unconfirmed cleanup: keep device handle, event and every pinned
        // header/data allocation alive for the rest of the process. The live
        // engine reports CleanupResult(false) and locks admission.
        QUARANTINE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(self);
        Err(CaptureFailure::new(
            MicUnavailableReason::CleanupUnconfirmed,
        ))
    }
}

/// Native WinMM capture implementing the bounded live capture port.
///
/// Format is fixed at 16 kHz mono signed 16-bit PCM; a device that rejects it
/// yields `UnsupportedFormat` rather than a silent resample or device change.
pub struct NativeMicrophone {
    parent: StopToken,
    resources: Option<CaptureResources>,
    pending: VecDeque<LiveClip>,
    cleanup_failed: bool,
}

impl NativeMicrophone {
    /// Creates an inactive capture adapter. Construction touches no device.
    pub fn new() -> Self {
        Self {
            parent: StopToken::default(),
            resources: None,
            pending: VecDeque::new(),
            cleanup_failed: false,
        }
    }
    pub(super) fn bound(parent: StopToken) -> Self {
        Self {
            parent,
            resources: None,
            pending: VecDeque::new(),
            cleanup_failed: false,
        }
    }
}

impl Default for NativeMicrophone {
    fn default() -> Self {
        Self::new()
    }
}

fn map_wave_error(code: u32) -> MicUnavailableReason {
    match code {
        0 => MicUnavailableReason::DriverFailure,
        MMSYSERR_ALLOCATED | MMSYSERR_HANDLEBUSY => MicUnavailableReason::Busy,
        MMSYSERR_NODRIVER | MMSYSERR_BADDEVICEID => MicUnavailableReason::NoDevice,
        code if code == WAVERR_BADFORMAT
            || code == MMSYSERR_NOTSUPPORTED
            || code == MMSYSERR_INVALPARAM =>
        {
            MicUnavailableReason::UnsupportedFormat
        }
        _ => MicUnavailableReason::DriverFailure,
    }
}

impl LiveCapture for NativeMicrophone {
    fn start(&mut self) -> Result<(), CaptureFailure> {
        if self.parent.cancelled() {
            return Err(CaptureFailure::new(MicUnavailableReason::PermissionDenied));
        }
        if self.cleanup_failed {
            return Err(CaptureFailure::new(
                MicUnavailableReason::CleanupUnconfirmed,
            ));
        }
        if self.resources.is_some() {
            return Err(CaptureFailure::new(MicUnavailableReason::Busy));
        }
        self.pending.clear();
        if unsafe { waveInGetNumDevs() } == 0 {
            return Err(CaptureFailure::new(MicUnavailableReason::NoDevice));
        }
        let event = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
            .map_err(|_| CaptureFailure::new(MicUnavailableReason::DriverFailure))?;
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: CAPTURE_CHANNELS,
            nSamplesPerSec: CAPTURE_RATE,
            nAvgBytesPerSec: CAPTURE_RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut device = HWAVEIN::default();
        let open = unsafe {
            waveInOpen(
                Some(&mut device),
                WAVE_MAPPER,
                &format,
                Some(event.0 as usize),
                None,
                CALLBACK_EVENT,
            )
        };
        if open != 0 {
            unsafe {
                let _ = CloseHandle(event);
            }
            return Err(CaptureFailure::new(map_wave_error(open)));
        }
        let mut buffers: Vec<PinnedBuffer> = Vec::with_capacity(CAPTURE_BUFFERS);
        let mut prepared: Vec<bool> = Vec::with_capacity(CAPTURE_BUFFERS);
        let mut setup_ok = true;
        for _ in 0..CAPTURE_BUFFERS {
            let mut data = vec![0_i16; CAPTURE_FRAMES].into_boxed_slice();
            let header = Box::new(WAVEHDR {
                lpData: PSTR(data.as_mut_ptr().cast()),
                dwBufferLength: (data.len() * 2) as u32,
                ..Default::default()
            });
            buffers.push(PinnedBuffer { header, data });
            prepared.push(false);
            let index = buffers.len() - 1;
            let header_ptr = std::ptr::from_mut(buffers[index].header.as_mut());
            let size = size_of::<WAVEHDR>() as u32;
            if unsafe { waveInPrepareHeader(device, header_ptr, size) } != 0 {
                setup_ok = false;
                break;
            }
            prepared[index] = true;
            if unsafe { waveInAddBuffer(device, header_ptr, size) } != 0 {
                setup_ok = false;
                break;
            }
        }
        if setup_ok && (self.parent.cancelled() || unsafe { waveInStart(device) } != 0) {
            setup_ok = false;
        }
        let resources = CaptureResources {
            device,
            event,
            buffers,
            prepared,
        };
        if !setup_ok {
            return match resources.release() {
                Ok(()) => Err(CaptureFailure::new(MicUnavailableReason::DriverFailure)),
                Err(failure) => {
                    self.cleanup_failed = true;
                    Err(failure)
                }
            };
        }
        self.resources = Some(resources);
        Ok(())
    }

    fn poll_chunk(&mut self, wait: Duration) -> Result<Option<LiveClip>, CaptureFailure> {
        if self.parent.cancelled() {
            return Ok(None);
        }
        if let Some(clip) = self.pending.pop_front() {
            return Ok(Some(clip));
        }
        if self.cleanup_failed {
            return Err(CaptureFailure::new(
                MicUnavailableReason::CleanupUnconfirmed,
            ));
        }
        let Some(resources) = self.resources.as_mut() else {
            return Err(CaptureFailure::new(MicUnavailableReason::Disconnected));
        };
        let wait_ms = wait.as_millis().min(u32::MAX as u128) as u32;
        let waited = unsafe { WaitForSingleObject(resources.event, wait_ms) };
        if waited == WAIT_TIMEOUT {
            return Ok(None);
        }
        if waited != WAIT_OBJECT_0 {
            return Err(CaptureFailure::new(MicUnavailableReason::DriverFailure));
        }
        let mut position = MMTIME {
            wType: TIME_SAMPLES,
            ..Default::default()
        };
        if unsafe { waveInGetPosition(resources.device, &mut position, size_of::<MMTIME>() as u32) }
            != 0
        {
            return Err(CaptureFailure::new(MicUnavailableReason::Disconnected));
        }
        let device = resources.device;
        let mut produced: Vec<LiveClip> = Vec::new();
        let mut failure: Option<MicUnavailableReason> = None;
        let size = size_of::<WAVEHDR>() as u32;
        for index in 0..resources.buffers.len() {
            let buffer = &mut resources.buffers[index];
            let header = std::ptr::from_mut(buffer.header.as_mut());
            let done = unsafe { (*header).dwFlags & WHDR_DONE != 0 };
            if !done {
                continue;
            }
            let recorded =
                (unsafe { (*header).dwBytesRecorded } as usize).min(buffer.data.len() * 2) & !1;
            if recorded > 0 {
                let count = recorded / 2;
                let mut samples = Vec::with_capacity(count);
                for sample in &buffer.data[..count] {
                    samples.push(f32::from(*sample) / 32768.0);
                }
                produced.push(LiveClip {
                    sample_rate_hz: CAPTURE_RATE,
                    channels: CAPTURE_CHANNELS,
                    samples,
                });
            }
            // The buffer is done; unprepare before modifying/requeuing it.
            if resources.prepared[index] {
                if unsafe { waveInUnprepareHeader(device, header, size) } != 0 {
                    failure = Some(MicUnavailableReason::Disconnected);
                    break;
                }
                resources.prepared[index] = false;
            }
            unsafe {
                (*header).dwBytesRecorded = 0;
                (*header).dwFlags = 0;
                (*header).dwLoops = 0;
                (*header).lpNext = std::ptr::null_mut();
            }
            if unsafe { waveInPrepareHeader(device, header, size) } != 0 {
                failure = Some(MicUnavailableReason::Disconnected);
                break;
            }
            resources.prepared[index] = true;
            if self.parent.cancelled() {
                return Ok(None);
            }
            if unsafe { waveInAddBuffer(device, header, size) } != 0 {
                failure = Some(MicUnavailableReason::Disconnected);
                break;
            }
        }
        if let Some(reason) = failure {
            return Err(CaptureFailure::new(reason));
        }
        for clip in produced {
            // The consumer side is a fixed four-buffer ring. If the engine is
            // stalled and completed buffers pile up, drop the oldest pending
            // clip rather than growing memory without bound.
            if self.pending.len() >= CAPTURE_BUFFERS {
                self.pending.pop_front();
            }
            self.pending.push_back(clip);
        }
        Ok(self.pending.pop_front())
    }

    fn stop(&mut self) -> Result<(), CaptureFailure> {
        self.pending.clear();
        if self.cleanup_failed {
            return Err(CaptureFailure::new(
                MicUnavailableReason::CleanupUnconfirmed,
            ));
        }
        let Some(resources) = self.resources.take() else {
            return Ok(());
        };
        match resources.release() {
            Ok(()) => Ok(()),
            Err(failure) => {
                self.cleanup_failed = true;
                Err(failure)
            }
        }
    }

    fn cancel(&mut self) -> Result<(), CaptureFailure> {
        self.pending.clear();
        if self.cleanup_failed {
            return Err(CaptureFailure::new(
                MicUnavailableReason::CleanupUnconfirmed,
            ));
        }
        let Some(resources) = self.resources.take() else {
            return Ok(());
        };
        match resources.release() {
            Ok(()) => Ok(()),
            Err(failure) => {
                self.cleanup_failed = true;
                Err(failure)
            }
        }
    }
}

impl Drop for NativeMicrophone {
    fn drop(&mut self) {
        self.pending.clear();
        if let Some(resources) = self.resources.take() {
            let _ = resources.release();
        }
    }
}

/// ASR language selection sent to the configured local/remote service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AsrLanguage {
    /// Let the service auto-detect (reported as `auto`).
    Auto,
    /// Thai (`th`).
    Thai,
    /// English (`en`).
    English,
}

impl AsrLanguage {
    /// Request language code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Thai => "th",
            Self::English => "en",
        }
    }
}

fn clip_to_pcm16(clip: &LiveClip) -> Fallible<Vec<u8>> {
    clip.validate().map_err(|_| "Invalid audio clip")?;
    if clip.sample_rate_hz != CAPTURE_RATE || clip.channels != CAPTURE_CHANNELS {
        return Err("Unsupported audio format");
    }
    let mut pcm = Vec::with_capacity(clip.samples.len() * 2);
    for sample in &clip.samples {
        let scaled = (sample * 32_767.0)
            .round()
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
        pcm.extend(scaled.to_le_bytes());
    }
    Ok(pcm)
}

fn asr_multipart(fields: &[(&str, &str)], clip: &LiveClip, boundary: &str) -> Fallible<Vec<u8>> {
    let pcm = clip_to_pcm16(clip)?;
    let mut body = Vec::new();
    for (key, value) in fields {
        body.extend(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
            )
            .bytes(),
        );
    }
    body.extend(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"clip.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .bytes(),
    );
    body.extend(wave(&pcm));
    body.extend(format!("\r\n--{boundary}--\r\n").bytes());
    Ok(body)
}

fn map_transcribe_error(error: &'static str, cancel: &StopToken) -> TranscribeError {
    if cancel.cancelled() {
        return TranscribeError::new("cancelled");
    }
    let code = if error.contains("Authentication")
        || error.contains("Credential")
        || error.contains("No stored key")
    {
        "authentication_denied"
    } else if error.contains("Rate limited") {
        "rate_limited"
    } else if error.contains("Request failed") || error == "Transport unavailable" {
        "endpoint_unreachable"
    } else if error.contains("Service unavailable") {
        "service_unavailable"
    } else if error.contains("Response too large") {
        "response_too_large"
    } else if error.contains("Model or requested format") {
        "format_rejected"
    } else if error == "Invalid audio clip" || error == "Unsupported audio format" {
        "unsupported_audio_format"
    } else if error.contains("Cancelled") || error.contains("Stop requested") {
        "cancelled"
    } else {
        "transcription_failed"
    };
    TranscribeError::new(code)
}

fn transcribe_http(
    endpoint: &'static str,
    fields: &[(&str, &str)],
    clip: &LiveClip,
    cancel: &StopToken,
    bearer: Option<String>,
) -> Result<String, TranscribeError> {
    if cancel.cancelled() {
        return Err(TranscribeError::new("cancelled"));
    }
    let boundary = format!("orbit{:016x}", RandomState::new().hash_one(11_u64));
    let body = asr_multipart(fields, clip, &boundary)
        .map_err(|error| map_transcribe_error(error, cancel))?;
    let content_type = format!("multipart/form-data; boundary={boundary}");
    let value = request(cancel, move |client| {
        let builder = client
            .post(endpoint)
            .header("Content-Type", content_type)
            .body(body);
        Ok(match bearer {
            Some(key) => builder.bearer_auth(key),
            None => builder,
        })
    })
    .map_err(|error| map_transcribe_error(error, cancel))?;
    cancel
        .check()
        .map_err(|_| TranscribeError::new("cancelled"))?;
    let text = value
        .get("text")
        .and_then(|value| value.as_str())
        .ok_or_else(|| TranscribeError::new("invalid_response"))?;
    Ok(text.trim().to_owned())
}

/// Owner-configured loopback whisper.cpp adapter (`POST /inference`).
///
/// It never installs or downloads a model and never changes Windows audio
/// configuration. `/inference` is treated as non-streaming: the engine may
/// use clearly heuristic bounded chunk partials for local display. Readiness
/// checks only that a loopback listener answers; model presence, Thai/English
/// capability and retention behavior remain owner-verified.
pub struct LocalWhisper {
    language: AsrLanguage,
}

impl LocalWhisper {
    /// Creates a local whisper adapter for the selected language hint.
    pub fn new(language: AsrLanguage) -> Self {
        Self { language }
    }

    fn route_value() -> AudioRoute {
        AudioRoute::LocalWhisper {
            endpoint: LOCAL.to_owned(),
        }
    }
}

fn local_listener_reachable() -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], 8080));
    TcpStream::connect_timeout(&address, Duration::from_millis(120)).is_ok()
}

impl LiveTranscriber for LocalWhisper {
    fn route(&self) -> AudioRoute {
        Self::route_value()
    }

    fn readiness(&mut self) -> AsrReadiness {
        if local_listener_reachable() {
            AsrReadiness::Ready { streaming: false }
        } else {
            AsrReadiness::Unavailable("local_asr_unreachable")
        }
    }

    fn transcribe(
        &mut self,
        clip: &LiveClip,
        cancel: &StopToken,
        on_text: &mut dyn FnMut(&str, bool) -> Result<(), &'static str>,
    ) -> Result<(), TranscribeError> {
        let fields = [
            ("response_format", "json"),
            ("language", self.language.code()),
        ];
        let text = transcribe_http(LOCAL, &fields, clip, cancel, None)?;
        if cancel.cancelled() {
            return Err(TranscribeError::new("cancelled"));
        }
        if !text.is_empty() {
            on_text(&text, true).map_err(|_| {
                TranscribeError::new(if cancel.cancelled() {
                    "cancelled"
                } else {
                    "callback_rejected"
                })
            })?;
        }
        Ok(())
    }
}

/// Optional OpenAI transcription adapter. Sending audio requires both the
/// engine's exact remote-route consent and an explicitly selected remote ASR
/// mode; the task model is never involved.
pub struct OpenAiTranscriber {
    language: AsrLanguage,
}

impl OpenAiTranscriber {
    /// Creates a remote adapter for the selected language hint.
    pub fn new(language: AsrLanguage) -> Self {
        Self { language }
    }
}

impl LiveTranscriber for OpenAiTranscriber {
    fn route(&self) -> AudioRoute {
        AudioRoute::RemoteOpenAiTranscription {
            endpoint: REMOTE.to_owned(),
            model: TRANSCRIBE_MODEL.to_owned(),
        }
    }

    fn readiness(&mut self) -> AsrReadiness {
        if Service::OpenAI.key().is_ok() {
            AsrReadiness::Ready { streaming: false }
        } else {
            AsrReadiness::Unavailable("openai_credential_missing")
        }
    }

    fn transcribe(
        &mut self,
        clip: &LiveClip,
        cancel: &StopToken,
        on_text: &mut dyn FnMut(&str, bool) -> Result<(), &'static str>,
    ) -> Result<(), TranscribeError> {
        let key = Service::OpenAI
            .key()
            .map_err(|_| TranscribeError::new("credential_unavailable"))?;
        let code = self.language.code();
        let mut fields: Vec<(&str, &str)> =
            vec![("response_format", "json"), ("model", TRANSCRIBE_MODEL)];
        if self.language != AsrLanguage::Auto {
            fields.push(("language", code));
        }
        let text = transcribe_http(REMOTE, &fields, clip, cancel, Some(key))?;
        if cancel.cancelled() {
            return Err(TranscribeError::new("cancelled"));
        }
        if !text.is_empty() {
            on_text(&text, true).map_err(|_| {
                TranscribeError::new(if cancel.cancelled() {
                    "cancelled"
                } else {
                    "callback_rejected"
                })
            })?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// SAPI speech output with configured voice/language controls
// ---------------------------------------------------------------------------

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

unsafe fn take_pwstr(pointer: PWSTR) -> Option<String> {
    if pointer.0.is_null() {
        return None;
    }
    let value = pointer.to_string().ok();
    CoTaskMemFree(Some(pointer.0 as *const core::ffi::c_void));
    value
}

fn language_lcid(language: &str) -> Option<u16> {
    let normalized = language.trim().to_ascii_lowercase().replace('_', "-");
    match normalized.as_str() {
        "th" | "th-th" | "thai" => Some(0x041e),
        "en" | "en-us" | "english" => Some(0x0409),
        "en-gb" => Some(0x0809),
        _ if (3..=4).contains(&normalized.len())
            && normalized.chars().all(|ch| ch.is_ascii_hexdigit()) =>
        {
            u16::from_str_radix(&normalized, 16).ok()
        }
        _ => None,
    }
}

fn token_language_matches(attribute: &str, lcid: u16) -> bool {
    attribute.split(';').any(|part| {
        u16::from_str_radix(part.trim(), 16)
            .map(|value| value == lcid)
            .unwrap_or(false)
    })
}

fn voice_name_matches(name: &str, id: &str, wanted: &str) -> bool {
    let wanted = wanted.trim().to_ascii_lowercase();
    if wanted.is_empty() {
        return false;
    }
    let name = name.trim().to_ascii_lowercase();
    let id = id.trim().to_ascii_lowercase();
    name == wanted || name.contains(&wanted) || id.contains(&wanted)
}

unsafe fn find_voice_token(
    controls: &PlaybackControls,
) -> Result<Option<ISpObjectToken>, &'static str> {
    let lcid = match &controls.language {
        Some(language) => Some(language_lcid(language).ok_or("unsupported_language_control")?),
        None => None,
    };
    let category: ISpObjectTokenCategory =
        CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_INPROC_SERVER)
            .map_err(|_| "voice_catalog_unavailable")?;
    category
        .SetId(SPCAT_VOICES, false)
        .map_err(|_| "voice_catalog_unavailable")?;
    let tokens = category
        .EnumTokens(PCWSTR::null(), PCWSTR::null())
        .map_err(|_| "voice_catalog_unavailable")?;
    let mut count = 0_u32;
    tokens
        .GetCount(&mut count)
        .map_err(|_| "voice_catalog_unavailable")?;
    for index in 0..count.min(256) {
        let token = match tokens.Item(index) {
            Ok(token) => token,
            Err(_) => continue,
        };
        let name = take_pwstr(token.GetStringValue(w!("Name")).unwrap_or(PWSTR::null()))
            .unwrap_or_default();
        let id = take_pwstr(token.GetId().unwrap_or(PWSTR::null())).unwrap_or_default();
        if let Some(wanted) = controls.voice.as_deref() {
            if !voice_name_matches(&name, &id, wanted) {
                continue;
            }
        }
        if let Some(wanted_lcid) = lcid {
            let language_attribute = take_pwstr(
                token
                    .GetStringValue(w!("Language"))
                    .unwrap_or(PWSTR::null()),
            )
            .unwrap_or_default();
            if !token_language_matches(&language_attribute, wanted_lcid) {
                continue;
            }
        }
        return Ok(Some(token));
    }
    Ok(None)
}

unsafe fn purge_sapi(voice: &ISpVoice) -> bool {
    let confirmed = voice
        .Speak(PCWSTR::null(), SPF_PURGEBEFORESPEAK.0 as u32, None)
        .is_ok();
    if !confirmed {
        return false;
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let mut status = SPVOICESTATUS::default();
        match voice.GetStatus(&mut status, std::ptr::null_mut()) {
            Ok(()) if status.dwRunningState == SPRS_DONE.0 as u32 => return true,
            Ok(()) => {}
            Err(_) => return false,
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(15));
    }
}

fn sapi_speak(text: &str, controls: &PlaybackControls, cancel: &StopToken) -> PlaybackReport {
    if cancel.cancelled() {
        return PlaybackReport::cancelled();
    }
    let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    if !initialized {
        return PlaybackReport::failed("com_unavailable", true);
    }
    let _com = ComGuard(true);
    unsafe {
        let voice: ISpVoice = match CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER) {
            Ok(voice) => voice,
            Err(_) => return PlaybackReport::failed("speech_output_unavailable", true),
        };
        if let Some(rate) = controls.rate {
            if voice.SetRate(rate.clamp(-10, 10)).is_err() {
                return PlaybackReport::failed("invalid_voice_control", true);
            }
        }
        if let Some(volume) = controls.volume {
            if voice.SetVolume(u16::from(volume.min(100))).is_err() {
                return PlaybackReport::failed("invalid_voice_control", true);
            }
        }
        if controls.voice.is_some() || controls.language.is_some() {
            match find_voice_token(controls) {
                Ok(Some(token)) => {
                    if voice.SetVoice(&token).is_err() {
                        return PlaybackReport::failed("voice_select_failed", true);
                    }
                }
                Ok(None) => return PlaybackReport::failed("voice_not_found", true),
                Err(code) => return PlaybackReport::failed(code, true),
            }
        }
        if cancel.cancelled() {
            return PlaybackReport::cancelled();
        }
        let utf16: Vec<u16> = text.encode_utf16().chain([0]).collect();
        if voice
            .Speak(
                PCWSTR(utf16.as_ptr()),
                (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32,
                None,
            )
            .is_err()
        {
            return PlaybackReport::failed("speak_start_failed", true);
        }
        let start = Instant::now();
        loop {
            if cancel.cancelled() {
                let confirmed = purge_sapi(&voice);
                return if confirmed {
                    PlaybackReport::cancelled()
                } else {
                    PlaybackReport::failed("playback_cleanup_unconfirmed", false)
                };
            }
            let mut status = SPVOICESTATUS::default();
            if voice.GetStatus(&mut status, std::ptr::null_mut()).is_err() {
                let confirmed = purge_sapi(&voice);
                return if confirmed {
                    PlaybackReport::failed("speech_status_failed", true)
                } else {
                    PlaybackReport::failed("playback_cleanup_unconfirmed", false)
                };
            }
            if status.dwRunningState == SPRS_DONE.0 as u32 {
                return PlaybackReport::completed();
            }
            if start.elapsed() >= Duration::from_secs(120) {
                let confirmed = purge_sapi(&voice);
                return if confirmed {
                    PlaybackReport::failed("speech_timeout", true)
                } else {
                    PlaybackReport::failed("playback_cleanup_unconfirmed", false)
                };
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Native SAPI speech-output adapter implementing the interruptible port.
pub struct SapiSpeaker;

impl LiveSpeaker for SapiSpeaker {
    fn backend(&self) -> SpeakerBackend {
        SpeakerBackend::LocalSapi
    }

    fn speak(
        &mut self,
        text: &str,
        controls: &PlaybackControls,
        cancel: &StopToken,
    ) -> PlaybackReport {
        sapi_speak(text, controls, cancel)
    }
}

/// Creates the native live voice engine: WinMM capture, selected ASR route and
/// SAPI output. The initial engine state is Stopped; no device is opened until
/// the owner opens a live session, grants microphone consent and explicitly
/// starts listening. Remote ASR additionally needs exact route consent.
pub fn spawn_live_voice_with_config(
    language: AsrLanguage,
    remote_asr: bool,
    config: VoiceConfig,
    on_event: impl FnMut(AudioEvent) + Send + 'static,
) -> Result<VoiceEngine, ConfigError> {
    let capture = NativeMicrophone::new();
    if remote_asr {
        VoiceEngine::spawn(
            capture,
            OpenAiTranscriber::new(language),
            SapiSpeaker,
            config,
            on_event,
        )
    } else {
        VoiceEngine::spawn(
            capture,
            LocalWhisper::new(language),
            SapiSpeaker,
            config,
            on_event,
        )
    }
}

/// Convenience native engine factory with default bounded configuration.
pub fn spawn_live_voice(
    language: AsrLanguage,
    remote_asr: bool,
    on_event: impl FnMut(AudioEvent) + Send + 'static,
) -> Result<VoiceEngine, ConfigError> {
    spawn_live_voice_with_config(language, remote_asr, VoiceConfig::default(), on_event)
}

/// Readiness helper for UI before any listening starts. For local whisper.cpp
/// this only confirms a loopback listener; it does not send audio or verify a
/// model. For the remote route it only checks that a credential is stored.
pub fn live_asr_readiness(remote_asr: bool, language: AsrLanguage) -> AsrReadiness {
    if remote_asr {
        OpenAiTranscriber::new(language).readiness()
    } else {
        LocalWhisper::new(language).readiness()
    }
}

#[cfg(test)]
#[test]
fn wav_contract() {
    let b = wave(&[1, 2, 3, 4]);
    assert_eq!(b.len(), 48);
    assert_eq!(&b[44..], &[1, 2, 3, 4]);
    assert_eq!(&b[24..28], &16000u32.to_le_bytes())
}

#[test]
fn clip_to_wav_and_multipart_contract_without_persisting_audio() {
    let clip = LiveClip {
        sample_rate_hz: 16_000,
        channels: 1,
        samples: vec![0.0, 1.0, -1.0, 0.5],
    };
    let pcm = clip_to_pcm16(&clip).expect("16 kHz mono normalized clip must encode");
    assert_eq!(pcm.len(), 8);
    assert_eq!(i16::from_le_bytes([pcm[0], pcm[1]]), 0);
    assert_eq!(i16::from_le_bytes([pcm[2], pcm[3]]), 32_767);
    assert_eq!(i16::from_le_bytes([pcm[4], pcm[5]]), -32_767);
    assert_eq!(i16::from_le_bytes([pcm[6], pcm[7]]), 16_384);
    let body = asr_multipart(
        &[("response_format", "json"), ("language", "th")],
        &clip,
        "boundary-test",
    )
    .expect("multipart body builds in memory");
    assert!(body.starts_with(b"--boundary-test\r\n"));
    assert!(body.windows(4).any(|window| window == b"RIFF"));
    assert!(body.windows(4).any(|window| window == b"WAVE"));
    assert!(body.windows(4).any(|window| window == b"data"));
    assert!(body.windows(11).any(|window| window == b"filename=\"c"));
    assert!(body.ends_with(b"\r\n--boundary-test--\r\n"));
    let language_part = b"name=\"language\"\r\n\r\nth\r\n";
    assert!(body
        .windows(language_part.len())
        .any(|window| window == language_part));
    let stereo = LiveClip {
        sample_rate_hz: 16_000,
        channels: 2,
        samples: vec![0.0, 0.0],
    };
    assert_eq!(clip_to_pcm16(&stereo), Err("Unsupported audio format"));
    let bad_rate = LiveClip {
        sample_rate_hz: 48_000,
        channels: 1,
        samples: vec![0.0],
    };
    assert_eq!(clip_to_pcm16(&bad_rate), Err("Unsupported audio format"));
    let non_finite = LiveClip {
        sample_rate_hz: 16_000,
        channels: 1,
        samples: vec![f32::NAN],
    };
    assert_eq!(clip_to_pcm16(&non_finite), Err("Invalid audio clip"));
}

#[test]
fn configured_voice_and_language_controls_match_only_exact_tokens() {
    assert_eq!(language_lcid("th-TH"), Some(0x041e));
    assert_eq!(language_lcid("th"), Some(0x041e));
    assert_eq!(language_lcid("en-US"), Some(0x0409));
    assert_eq!(language_lcid("en_gb"), Some(0x0809));
    assert_eq!(language_lcid("0409"), Some(0x0409));
    assert_eq!(language_lcid("klingon"), None);
    assert_eq!(language_lcid("12"), None);

    assert!(token_language_matches("409", 0x0409));
    assert!(token_language_matches("40E;409", 0x0409));
    assert!(token_language_matches("041E", 0x041e));
    assert!(!token_language_matches("409", 0x041e));
    assert!(!token_language_matches("", 0x0409));
    assert!(!token_language_matches("zzzz", 0x0409));

    assert!(voice_name_matches(
        "Microsoft Premwadee",
        "TTS_MS_TH-TH_PREMWADEE",
        "premwadee"
    ));
    assert!(voice_name_matches(
        "Microsoft Zira Desktop",
        "TTS_MS_EN-US_ZIRA",
        "TTS_MS_EN-US_ZIRA"
    ));
    assert!(!voice_name_matches(
        "Microsoft Zira Desktop",
        "TTS_MS_EN-US_ZIRA",
        "Premwadee"
    ));
    assert!(!voice_name_matches(
        "Microsoft Zira Desktop",
        "TTS_MS_EN-US_ZIRA",
        "  "
    ));
}

#[test]
fn native_error_mapping_and_language_codes_are_stable() {
    assert_eq!(
        map_wave_error(MMSYSERR_ALLOCATED),
        MicUnavailableReason::Busy
    );
    assert_eq!(
        map_wave_error(MMSYSERR_HANDLEBUSY),
        MicUnavailableReason::Busy
    );
    assert_eq!(
        map_wave_error(MMSYSERR_NODRIVER),
        MicUnavailableReason::NoDevice
    );
    assert_eq!(
        map_wave_error(MMSYSERR_BADDEVICEID),
        MicUnavailableReason::NoDevice
    );
    assert_eq!(
        map_wave_error(WAVERR_BADFORMAT),
        MicUnavailableReason::UnsupportedFormat
    );
    assert_eq!(
        map_wave_error(MMSYSERR_NOTSUPPORTED),
        MicUnavailableReason::UnsupportedFormat
    );
    assert_eq!(map_wave_error(999), MicUnavailableReason::DriverFailure);
    assert_eq!(AsrLanguage::Auto.code(), "auto");
    assert_eq!(AsrLanguage::Thai.code(), "th");
    assert_eq!(AsrLanguage::English.code(), "en");
    let cancel = StopToken::default();
    assert_eq!(
        map_transcribe_error("Authentication or access denied.", &cancel).code,
        "authentication_denied"
    );
    assert_eq!(
        map_transcribe_error("Rate limited. No retry or fallback.", &cancel).code,
        "rate_limited"
    );
    assert_eq!(
        map_transcribe_error("Request failed or timed out. Delivery unknown.", &cancel).code,
        "endpoint_unreachable"
    );
    assert_eq!(
        map_transcribe_error("Unsupported audio format", &cancel).code,
        "unsupported_audio_format"
    );
    assert_eq!(
        map_transcribe_error("some unknown wire failure", &cancel).code,
        "transcription_failed"
    );
    cancel.request_stop();
    assert_eq!(
        map_transcribe_error("Rate limited. No retry or fallback.", &cancel).code,
        "cancelled"
    );
}
