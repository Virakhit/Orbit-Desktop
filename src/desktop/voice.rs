//! Opt-in, single-utterance capture. The audio driver owns the pinned buffer
//! until reset and unprepare succeed. Stop never triggers transcription.
use super::{
    agent::safe_text,
    services::{request, Service},
    worker::{Decision, JobUi},
    Fallible,
};
use orbit_desktop::runtime::StopToken;
use std::{
    hash::{BuildHasher, RandomState},
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};
use windows::{
    core::{PCWSTR, PSTR},
    Win32::{
        Media::{Audio::*, Speech::*},
        System::Com::*,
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
#[cfg(test)]
#[test]
fn wav_contract() {
    let b = wave(&[1, 2, 3, 4]);
    assert_eq!(b.len(), 48);
    assert_eq!(&b[44..], &[1, 2, 3, 4]);
    assert_eq!(&b[24..28], &16000u32.to_le_bytes())
}
