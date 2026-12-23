use super::*;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(4);

#[derive(Default)]
struct ManualClock {
    now: AtomicU64,
}

impl ManualClock {
    fn advance(&self, ms: u64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

impl MonotonicClock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct Events {
    list: Mutex<Vec<AudioEvent>>,
    cv: Condvar,
}

impl Events {
    fn push(&self, event: AudioEvent) {
        self.list
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(event);
        self.cv.notify_all();
    }

    fn mark(&self) -> usize {
        self.list
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .len()
    }

    fn snapshot(&self) -> Vec<AudioEvent> {
        self.list
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    fn wait_since<F>(&self, from: usize, mut ready: F) -> Vec<AudioEvent>
    where
        F: FnMut(&[AudioEvent]) -> bool,
    {
        let deadline = Instant::now() + WAIT;
        let mut guard = self
            .list
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        loop {
            let slice = &guard[from..];
            if ready(slice) {
                return slice.to_vec();
            }
            let now = Instant::now();
            if now >= deadline {
                panic!("timed out waiting for events; saw {slice:?}");
            }
            let (next, _) = self
                .cv
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|poison| poison.into_inner());
            guard = next;
        }
    }
}

#[derive(Clone, Default)]
struct Signal {
    pair: Arc<(Mutex<bool>, Condvar)>,
}

impl Signal {
    fn set(&self) {
        let (lock, cv) = &*self.pair;
        *lock.lock().unwrap_or_else(|poison| poison.into_inner()) = true;
        cv.notify_all();
    }

    fn wait(&self, timeout: Duration) -> bool {
        let (lock, cv) = &*self.pair;
        let mut guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
        let deadline = Instant::now() + timeout;
        while !*guard {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (next, _) = cv
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|poison| poison.into_inner());
            guard = next;
        }
        true
    }
}

struct CaptureState {
    active: bool,
    starts: usize,
    stops: usize,
    cancels: usize,
    start_failures: VecDeque<CaptureFailure>,
    stop_failures: VecDeque<CaptureFailure>,
    cancel_failures: VecDeque<CaptureFailure>,
    chunks: VecDeque<Result<AudioClip, CaptureFailure>>,
}

#[derive(Clone)]
struct FakeCapture {
    state: Arc<Mutex<CaptureState>>,
    cv: Arc<Condvar>,
}

impl FakeCapture {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(CaptureState {
                active: false,
                starts: 0,
                stops: 0,
                cancels: 0,
                start_failures: VecDeque::new(),
                stop_failures: VecDeque::new(),
                cancel_failures: VecDeque::new(),
                chunks: VecDeque::new(),
            })),
            cv: Arc::new(Condvar::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CaptureState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn fail_start(&self, reason: MicUnavailableReason) {
        self.lock()
            .start_failures
            .push_back(CaptureFailure::new(reason));
    }

    fn fail_stop(&self, reason: MicUnavailableReason) {
        self.lock()
            .stop_failures
            .push_back(CaptureFailure::new(reason));
    }

    fn fail_cancel(&self, reason: MicUnavailableReason) {
        self.lock()
            .cancel_failures
            .push_back(CaptureFailure::new(reason));
    }

    fn push_chunk(&self, clip: AudioClip) {
        self.lock().chunks.push_back(Ok(clip));
        self.cv.notify_all();
    }

    fn push_error(&self, failure: CaptureFailure) {
        self.lock().chunks.push_back(Err(failure));
        self.cv.notify_all();
    }

    fn stats(&self) -> (bool, usize, usize, usize) {
        let state = self.lock();
        (state.active, state.starts, state.stops, state.cancels)
    }
}

impl LiveCapture for FakeCapture {
    fn start(&mut self) -> Result<(), CaptureFailure> {
        let mut state = self.lock();
        state.starts += 1;
        if let Some(failure) = state.start_failures.pop_front() {
            return Err(failure);
        }
        if state.active {
            return Err(CaptureFailure::new(MicUnavailableReason::Busy));
        }
        state.active = true;
        Ok(())
    }

    fn poll_chunk(&mut self, wait: Duration) -> Result<Option<AudioClip>, CaptureFailure> {
        let deadline = Instant::now() + wait;
        let mut state = self.lock();
        loop {
            if !state.active {
                return Ok(None);
            }
            if let Some(item) = state.chunks.pop_front() {
                return item.map(Some);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            let (next, _) = self
                .cv
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(|poison| poison.into_inner());
            state = next;
        }
    }

    fn stop(&mut self) -> Result<(), CaptureFailure> {
        let mut state = self.lock();
        state.stops += 1;
        if let Some(failure) = state.stop_failures.pop_front() {
            return Err(failure);
        }
        state.active = false;
        self.cv.notify_all();
        Ok(())
    }

    fn cancel(&mut self) -> Result<(), CaptureFailure> {
        let mut state = self.lock();
        state.cancels += 1;
        if let Some(failure) = state.cancel_failures.pop_front() {
            return Err(failure);
        }
        state.active = false;
        self.cv.notify_all();
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
struct AsrCall {
    samples: usize,
    sample_rate_hz: u32,
    channels: u16,
    max_abs: f32,
}

enum AsrScript {
    Reply {
        partials: Vec<&'static str>,
        final_text: &'static str,
    },
    Fail(&'static str),
    ObeyCancel {
        started: Signal,
    },
    IgnoreCancel {
        started: Signal,
        release: Signal,
        final_text: &'static str,
    },
    StreamThenBlock {
        started: Signal,
        partial: &'static str,
        release: Signal,
        final_text: &'static str,
    },
}

struct AsrState {
    route: AudioRoute,
    readiness: AsrReadiness,
    scripts: VecDeque<AsrScript>,
    calls: Vec<AsrCall>,
}

#[derive(Clone)]
struct FakeAsr {
    state: Arc<Mutex<AsrState>>,
}

impl FakeAsr {
    fn new(route: AudioRoute, readiness: AsrReadiness) -> Self {
        Self {
            state: Arc::new(Mutex::new(AsrState {
                route,
                readiness,
                scripts: VecDeque::new(),
                calls: Vec::new(),
            })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, AsrState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn script(&self, script: AsrScript) {
        self.lock().scripts.push_back(script);
    }

    fn reply(&self, partials: &[&'static str], final_text: &'static str) {
        self.script(AsrScript::Reply {
            partials: partials.to_vec(),
            final_text,
        });
    }

    fn calls(&self) -> Vec<AsrCall> {
        self.lock().calls.clone()
    }

    fn set_readiness(&self, readiness: AsrReadiness) {
        self.lock().readiness = readiness;
    }
}

impl LiveTranscriber for FakeAsr {
    fn route(&self) -> AudioRoute {
        self.lock().route.clone()
    }

    fn readiness(&mut self) -> AsrReadiness {
        self.lock().readiness
    }

    fn transcribe(
        &mut self,
        clip: &AudioClip,
        cancel: &StopToken,
        on_text: &mut dyn FnMut(&str, bool) -> Result<(), &'static str>,
    ) -> Result<(), TranscribeError> {
        let script = {
            let mut state = self.lock();
            state.calls.push(AsrCall {
                samples: clip.samples.len(),
                sample_rate_hz: clip.sample_rate_hz,
                channels: clip.channels,
                max_abs: clip
                    .samples
                    .iter()
                    .map(|sample| sample.abs())
                    .fold(0.0_f32, f32::max),
            });
            state.scripts.pop_front()
        };
        match script {
            Some(AsrScript::Reply {
                partials,
                final_text,
            }) => {
                for partial in partials {
                    let _ = on_text(partial, false);
                }
                if !final_text.is_empty() {
                    let _ = on_text(final_text, true);
                }
                Ok(())
            }
            Some(AsrScript::Fail(code)) => Err(TranscribeError::new(code)),
            Some(AsrScript::ObeyCancel { started }) => {
                started.set();
                let deadline = Instant::now() + WAIT;
                while !cancel.cancelled() {
                    if Instant::now() >= deadline {
                        return Err(TranscribeError::new("test_wait_timeout"));
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(TranscribeError::new("cancelled"))
            }
            Some(AsrScript::IgnoreCancel {
                started,
                release,
                final_text,
            }) => {
                started.set();
                assert!(release.wait(WAIT), "test must release fake ASR");
                let _ = on_text(final_text, true);
                Ok(())
            }
            Some(AsrScript::StreamThenBlock {
                started,
                partial,
                release,
                final_text,
            }) => {
                started.set();
                let _ = on_text(partial, false);
                assert!(release.wait(WAIT), "test must release fake ASR");
                let _ = on_text(final_text, true);
                Ok(())
            }
            None => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SpeakerCall {
    text: String,
    controls: PlaybackControls,
}

enum SpeakerScript {
    Immediate(PlaybackReport),
    WaitCancel {
        started: Signal,
    },
    IgnoreCancel {
        started: Signal,
        release: Signal,
        cleanup_confirmed: bool,
    },
}

struct SpeakerState {
    backend: SpeakerBackend,
    scripts: VecDeque<SpeakerScript>,
    calls: Vec<SpeakerCall>,
    retry_results: VecDeque<bool>,
}

#[derive(Clone)]
struct FakeSpeaker {
    state: Arc<Mutex<SpeakerState>>,
}

impl FakeSpeaker {
    fn new(backend: SpeakerBackend) -> Self {
        Self {
            state: Arc::new(Mutex::new(SpeakerState {
                backend,
                scripts: VecDeque::new(),
                calls: Vec::new(),
                retry_results: VecDeque::new(),
            })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SpeakerState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn script(&self, script: SpeakerScript) {
        self.lock().scripts.push_back(script);
    }

    fn calls(&self) -> Vec<SpeakerCall> {
        self.lock().calls.clone()
    }

    fn push_retry(&self, result: bool) {
        self.lock().retry_results.push_back(result);
    }
}

impl LiveSpeaker for FakeSpeaker {
    fn backend(&self) -> SpeakerBackend {
        self.lock().backend.clone()
    }

    fn speak(
        &mut self,
        text: &str,
        controls: &PlaybackControls,
        cancel: &StopToken,
    ) -> PlaybackReport {
        let script = {
            let mut state = self.lock();
            state.calls.push(SpeakerCall {
                text: text.to_owned(),
                controls: controls.clone(),
            });
            state.scripts.pop_front()
        };
        match script {
            Some(SpeakerScript::Immediate(report)) => report,
            Some(SpeakerScript::WaitCancel { started }) => {
                started.set();
                let deadline = Instant::now() + WAIT;
                while !cancel.cancelled() {
                    if Instant::now() >= deadline {
                        return PlaybackReport::failed("test_wait_timeout", true);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                PlaybackReport::cancelled()
            }
            Some(SpeakerScript::IgnoreCancel {
                started,
                release,
                cleanup_confirmed,
            }) => {
                started.set();
                assert!(release.wait(WAIT), "test must release fake speaker");
                PlaybackReport {
                    outcome: if cancel.cancelled() {
                        PlaybackOutcome::Cancelled
                    } else {
                        PlaybackOutcome::Completed
                    },
                    cleanup_confirmed,
                    reason: if cleanup_confirmed {
                        None
                    } else {
                        Some("purge_failed")
                    },
                }
            }
            None => PlaybackReport::completed(),
        }
    }

    fn retry_cleanup(&mut self) -> bool {
        self.lock().retry_results.pop_front().unwrap_or(false)
    }
}

struct Harness {
    engine: VoiceEngine,
    events: Arc<Events>,
    clock: Arc<ManualClock>,
    capture: FakeCapture,
    asr: FakeAsr,
    speaker: FakeSpeaker,
}

impl Harness {
    fn new(config: VoiceConfig, route: AudioRoute, readiness: AsrReadiness) -> Self {
        Self::with_backend(config, route, readiness, SpeakerBackend::LocalSapi)
    }

    fn with_backend(
        config: VoiceConfig,
        route: AudioRoute,
        readiness: AsrReadiness,
        backend: SpeakerBackend,
    ) -> Self {
        let capture = FakeCapture::new();
        let asr = FakeAsr::new(route, readiness);
        let speaker = FakeSpeaker::new(backend);
        let events = Arc::new(Events::default());
        let clock = Arc::new(ManualClock::default());
        let sink = Arc::clone(&events);
        let engine = VoiceEngine::spawn_with_clock(
            capture.clone(),
            asr.clone(),
            speaker.clone(),
            config,
            move |event| sink.push(event),
            clock.clone(),
        )
        .expect("test config must be valid");
        Self {
            engine,
            events,
            clock,
            capture,
            asr,
            speaker,
        }
    }

    fn wait_snapshot<F>(&self, mut ready: F) -> VoiceSnapshot
    where
        F: FnMut(&VoiceSnapshot) -> bool,
    {
        let deadline = Instant::now() + WAIT;
        loop {
            let snapshot = self.engine.snapshot();
            if ready(&snapshot) {
                return snapshot;
            }
            if Instant::now() >= deadline {
                panic!("timed out waiting for snapshot; last: {snapshot:?}");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn open_and_grant(&self, stamp: AudioStamp) {
        self.engine.open_session(stamp).unwrap();
        self.wait_snapshot(|s| s.live && s.state == AudioState::Ready);
        self.engine.grant_mic(true).unwrap();
        self.wait_snapshot(|s| s.mic_consent);
    }

    fn start_listening(&self, stamp: AudioStamp, mode: ListenMode) {
        self.engine.start_listening(stamp, mode).unwrap();
        self.wait_snapshot(|s| s.state == AudioState::Listening && s.mic_active);
    }

    fn stop_listening(&self, stamp: AudioStamp) {
        self.engine.stop_listening(stamp).unwrap();
        self.wait_snapshot(|s| !s.mic_active && s.state != AudioState::Listening);
    }
}

fn local_route() -> AudioRoute {
    AudioRoute::LocalWhisper {
        endpoint: "http://127.0.0.1:8080/inference".to_owned(),
    }
}

fn remote_asr_route() -> AudioRoute {
    AudioRoute::RemoteOpenAiTranscription {
        endpoint: "https://api.openai.com/v1/audio/transcriptions".to_owned(),
        model: "gpt-transcribe".to_owned(),
    }
}

fn stamp(job: u64, intent: u64, epoch: u64) -> AudioStamp {
    AudioStamp::new(41, JobId(job), intent, 7, epoch)
}

fn clip(ms: u32, kind: &str) -> AudioClip {
    let rate = 16_000u32;
    let len = (rate * ms / 1000) as usize;
    let samples = match kind {
        "speech" => (0..len)
            .map(|i| {
                let t = i as f32 / rate as f32;
                0.35 * (2.0 * std::f32::consts::PI * 180.0 * t).sin()
            })
            .collect(),
        "noise" => (0..len)
            .map(|i| if i % 2 == 0 { 0.004 } else { -0.004 })
            .collect(),
        _ => vec![0.0; len],
    };
    AudioClip {
        sample_rate_hz: rate,
        channels: 1,
        samples,
    }
}

fn speech_chunk(ms: u32) -> AudioClip {
    clip(ms, "speech")
}

fn silence_chunk(ms: u32) -> AudioClip {
    clip(ms, "silence")
}

fn has<F: Fn(&AudioEvent) -> bool>(events: &[AudioEvent], predicate: F) -> bool {
    events.iter().any(predicate)
}

fn count<F: Fn(&AudioEvent) -> bool>(events: &[AudioEvent], predicate: F) -> usize {
    events.iter().filter(|event| predicate(event)).count()
}

fn final_texts(events: &[AudioEvent]) -> Vec<(AudioStamp, u64, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            AudioEvent::FinalTranscript {
                stamp,
                utterance,
                text,
            } => Some((*stamp, *utterance, text.clone())),
            _ => None,
        })
        .collect()
}

fn partial_texts(events: &[AudioEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            AudioEvent::PartialTranscript { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn compact_config() -> VoiceConfig {
    VoiceConfig {
        max_utterance_ms: 4_000,
        min_speech_ms: 120,
        trailing_silence_ms: 300,
        pre_roll_ms: 100,
        max_chunk_ms: 250,
        partial_chunk_stride_ms: 0,
        partial_window_ms: 1_000,
        cleanup_grace_ms: 2_000,
        ..VoiceConfig::default()
    }
}

#[test]
fn microphone_stays_off_until_explicit_opt_in_and_cleanup_ends_it() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(1, 1, 1);
    assert_eq!(h.engine.snapshot().state, AudioState::Stopped);
    assert_eq!(h.capture.stats(), (false, 0, 0, 0));

    // No live session: explicit start is rejected without touching hardware.
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    let seen = h.events.wait_since(0, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::LiveSessionRequired,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::MicUnavailable {
            reason: MicUnavailableReason::LiveSessionRequired,
            ..
        }
    )));
    assert_eq!(h.capture.stats().1, 0);

    // Opening a live session and granting mic consent does not record.
    h.engine.open_session(s).unwrap();
    h.wait_snapshot(|snap| snap.live && snap.state == AudioState::Ready);
    h.engine.grant_mic(true).unwrap();
    h.wait_snapshot(|snap| snap.mic_consent);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(h.capture.stats().1, 0);
    assert!(!h.capture.stats().0);

    // Muted start is refused without touching the device.
    h.engine.set_muted(true).unwrap();
    h.wait_snapshot(|snap| snap.muted);
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    let seen = h.events.wait_since(0, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::Muted,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::MicUnavailable {
            reason: MicUnavailableReason::Muted,
            ..
        }
    )));
    assert_eq!(h.capture.stats().1, 0);
    h.engine.set_muted(false).unwrap();
    h.wait_snapshot(|snap| !snap.muted && snap.state == AudioState::Ready);
    h.engine.grant_mic(false).unwrap();
    h.wait_snapshot(|snap| !snap.mic_consent);
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    h.events.wait_since(0, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::MicConsentRequired,
                    ..
                }
            )
        })
    });
    assert_eq!(h.capture.stats().1, 0);

    // With separate mic consent, explicit start opens capture.
    h.engine.grant_mic(true).unwrap();
    h.wait_snapshot(|snap| snap.mic_consent);
    h.start_listening(s, ListenMode::PushToTalk);
    assert!(h.capture.stats().0);

    // Ending the session releases the mic and clears consent; it never restarts.
    let mark = h.events.mark();
    h.engine.close_session(s).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(
            ev,
            |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed),
        ) && h.engine.snapshot().state == AudioState::Stopped
    });
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::SessionClosed)
    ));
    let snap = h.wait_snapshot(|snap| {
        !snap.live && snap.state == AudioState::Stopped && !snap.cleanup_locked
    });
    assert!(!snap.mic_consent);
    assert!(!snap.mic_active);
    let mark = h.capture.stats();
    assert!(!mark.0);
    h.engine.start_listening(s, ListenMode::Continuous).unwrap();
    h.events.wait_since(0, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::LiveSessionRequired,
                    ..
                }
            )
        })
    });
    assert_eq!(h.capture.stats(), mark);
    h.engine.shutdown().unwrap();
}

#[test]
fn push_to_talk_captures_only_after_start_and_transcribes_after_stop() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    h.asr.reply(&[], "open display settings");
    let s = stamp(2, 3, 4);
    h.open_and_grant(s);
    let opening = h.events.mark();
    h.start_listening(s, ListenMode::PushToTalk);
    h.events.wait_since(opening,|ev| has(ev,|e|matches!(e,AudioEvent::AudioState{stamp,state:AudioState::Listening,mic_active:true,..} if *stamp==s)));
    // Capture may consume a queued chunk before push_chunk even returns.
    let mark = h.events.mark();
    h.capture.push_chunk(speech_chunk(200));
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::VoiceActivity {
                    activity: VoiceActivity::SpeechStart,
                    ..
                }
            )
        })
    });
    assert!(matches!(
        seen[0],
        AudioEvent::VoiceActivity {
            stamp: seen_stamp,
            utterance: 1,
            activity: VoiceActivity::SpeechStart,
        } if seen_stamp == s
    ));
    // Holding the button does not send audio yet.
    std::thread::sleep(Duration::from_millis(30));
    assert!(h.asr.calls().is_empty());
    assert_eq!(h.engine.snapshot().state, AudioState::Listening);

    let mark = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
            && h.engine.snapshot().state == AudioState::Ready
    });
    let finals = final_texts(&seen);
    assert_eq!(finals, vec![(s, 1, "open display settings".to_owned())]);
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::UtteranceEnd)
    ));
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::VoiceActivity {
            activity: VoiceActivity::SpeechEnd,
            ..
        }
    )));
    let calls = h.asr.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].sample_rate_hz, 16_000);
    assert_eq!(calls[0].channels, 1);
    assert!(calls[0].samples >= 3_200);
    assert!(calls[0].max_abs <= 1.0 && calls[0].max_abs > 0.2);
    let snap = h.wait_snapshot(|snap| snap.state == AudioState::Ready);
    assert!(!snap.mic_active);
    assert!(!h.capture.stats().0);
    assert_eq!(h.capture.stats().2, 1);
    // No job, input or second transcription is created by a final transcript.
    assert_eq!(h.asr.calls().len(), 1);
    h.engine.shutdown().unwrap();
}

#[test]
fn continuous_listening_uses_bounded_utterances_and_requires_explicit_stop() {
    let mut config = compact_config();
    config.trailing_silence_ms = 300;
    let h = Harness::new(
        config,
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    h.asr.reply(&[], "first command");
    h.asr.reply(&[], "second command");
    let s = stamp(3, 1, 2);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::Continuous);

    // Continuous capture runs until explicit stop and ignores silence.
    h.capture.push_chunk(silence_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    assert!(h.asr.calls().is_empty());
    assert_eq!(h.engine.snapshot().state, AudioState::Listening);

    let mark = h.events.mark();
    h.capture.push_chunk(speech_chunk(200));
    for _ in 0..3 {
        h.capture.push_chunk(silence_chunk(100));
    }
    let seen = h.events.wait_since(mark, |ev| {
        count(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. })) == 1
    });
    assert_eq!(final_texts(&seen), vec![(s, 1, "first command".to_owned())]);
    // Capture stays active after the first utterance for live conversation.
    assert!(h.capture.stats().0);
    assert_eq!(h.engine.snapshot().state, AudioState::Listening);

    let mark = h.events.mark();
    h.capture.push_chunk(speech_chunk(200));
    for _ in 0..3 {
        h.capture.push_chunk(silence_chunk(100));
    }
    let seen = h.events.wait_since(mark, |ev| {
        count(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. })) == 1
    });
    assert_eq!(
        final_texts(&seen),
        vec![(s, 2, "second command".to_owned())]
    );
    assert_eq!(h.asr.calls().len(), 2);
    assert_eq!(h.engine.snapshot().state, AudioState::Listening);

    // Stopping continuous listening releases the mic and does not transcribe
    // later pushed chunks.
    let mark = h.events.mark();
    h.engine.stop_listening(s).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::UtteranceEnd))
            && h.engine.snapshot().state == AudioState::Ready
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::UtteranceDiscarded {
            reason: DiscardReason::Silence,
            ..
        }
    )));
    assert!(!h.capture.stats().0);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(h.asr.calls().len(), 2);
    assert_eq!(final_texts(&h.events.snapshot()).len(), 2);
    h.engine.shutdown().unwrap();
}

#[test]
fn silence_noise_and_short_blips_never_reach_asr_or_emit_final_text() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(4, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(silence_chunk(200));
    h.capture.push_chunk(clip(200, "noise"));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::UtteranceDiscarded {
                    reason: DiscardReason::Silence,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::UtteranceDiscarded {
            reason: DiscardReason::Silence,
            ..
        }
    )));
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    assert!(h.asr.calls().is_empty());
    assert_eq!(h.engine.snapshot().state, AudioState::Ready);

    // A short voiced blip below min_speech_ms is discarded, not transcribed.
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(50));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::UtteranceDiscarded {
                    reason: DiscardReason::TooShort,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::UtteranceDiscarded {
            reason: DiscardReason::TooShort,
            ..
        }
    )));
    assert!(h.asr.calls().is_empty());
    assert!(!has(&h.events.snapshot(), |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    h.engine.shutdown().unwrap();
}

#[test]
fn thai_and_english_synthetic_utterances_preserve_text_and_stamp() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    h.asr.reply(&[], "เปิดการตั้งค่าแล้วบอกความละเอียดหน้าจอ");
    h.asr.reply(
        &["open set"],
        "open display settings and read the resolution",
    );
    let thai_stamp = stamp(10, 2, 11);
    let english_stamp = stamp(11, 3, 12);
    h.open_and_grant(thai_stamp);

    h.start_listening(thai_stamp, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(25));
    let mark = h.events.mark();
    h.stop_listening(thai_stamp);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(
        final_texts(&seen),
        vec![(thai_stamp, 1, "เปิดการตั้งค่าแล้วบอกความละเอียดหน้าจอ".to_owned())]
    );
    h.wait_snapshot(|snap| snap.state == AudioState::Ready);

    h.start_listening(english_stamp, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(25));
    let mark = h.events.mark();
    h.stop_listening(english_stamp);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(partial_texts(&seen), vec!["open set".to_owned()]);
    assert_eq!(final_texts(&seen), vec![system_text()]);
    h.engine.shutdown().unwrap();
}

fn system_text() -> (AudioStamp, u64, String) {
    (
        stamp(11, 3, 12),
        2,
        "open display settings and read the resolution".to_owned(),
    )
}

#[test]
fn chunked_local_partials_are_heuristic_and_negation_only_reaches_final_transcript() {
    let mut config = compact_config();
    config.partial_chunk_stride_ms = 100;
    config.partial_window_ms = 400;
    config.max_utterance_ms = 3_000;
    config.min_speech_ms = 100;
    let h = Harness::new(
        config,
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    // First call is the bounded local chunk (partial display). Second call is
    // the final whole-utterance rematch whose corrected text supersedes it.
    h.asr.reply(&[], "click");
    h.asr.reply(&["do not click"], "do not click delete at all");
    let s = stamp(20, 4, 5);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    let mark = h.events.mark();
    h.capture.push_chunk(speech_chunk(100));
    let seen = h.events.wait_since(mark, |ev| {
        has(
            ev,
            |e| matches!(e, AudioEvent::PartialTranscript { text, .. } if text == "click"),
        )
    });
    assert_eq!(partial_texts(&seen), vec!["click".to_owned()]);
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    assert_eq!(
        h.asr.calls().len(),
        1,
        "a heuristic partial must be a separate bounded call"
    );
    assert!(h.asr.calls()[0].samples <= 6_400);

    // The partial callback is display-only; only the final text is final.
    let mark2 = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark2, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(partial_texts(&seen), vec!["do not click".to_owned()]);
    assert_eq!(
        final_texts(&seen),
        vec![(s, 1, "do not click delete at all".to_owned())]
    );
    assert_eq!(h.asr.calls().len(), 2);
    assert_eq!(
        count(&h.events.snapshot(), |e| matches!(
            e,
            AudioEvent::FinalTranscript { .. }
        )),
        1
    );
    h.engine.shutdown().unwrap();
}

#[test]
fn native_streaming_callbacks_are_forwarded_and_cancel_drops_late_final() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: true },
    );
    let started = Signal::default();
    let release = Signal::default();
    h.asr.script(AsrScript::StreamThenBlock {
        started: started.clone(),
        partial: "open set",
        release: release.clone(),
        final_text: "open settings",
    });
    let s = stamp(21, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.engine.stop_listening(s).unwrap();
    assert!(started.wait(WAIT));
    let seen = h.events.wait_since(mark, |ev| {
        has(
            ev,
            |e| matches!(e, AudioEvent::PartialTranscript { text, .. } if text == "open set"),
        )
    });
    assert_eq!(partial_texts(&seen), vec!["open set".to_owned()]);
    // Stop while streaming: late final must not become a transcript.
    let mark2 = h.events.mark();
    let stop_stamp = stamp(21, 2, 2);
    h.engine.stop_all(stop_stamp).unwrap();
    release.set();
    let seen = h.events.wait_since(mark2, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Stop))
            && h.engine.snapshot().state == AudioState::Ready
    });
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    std::thread::sleep(Duration::from_millis(30));
    assert!(!has(&h.events.snapshot()[mark2..], |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    h.engine.shutdown().unwrap();
}

#[test]
fn remote_asr_requires_separate_exact_consent_and_revocation_cancels_in_flight() {
    let route = remote_asr_route();
    let h = Harness::new(
        compact_config(),
        route.clone(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(30, 1, 1);
    h.open_and_grant(s);
    // Mic consent alone does not authorize sending audio to a remote service.
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    h.events.wait_since(0, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::RecognitionUnavailable {
                    reason: "remote_audio_not_consented",
                    ..
                }
            )
        })
    });
    assert_eq!(h.capture.stats().1, 0);

    // Consent for a different model does not match the adapter destination.
    let wrong = AudioRoute::RemoteOpenAiTranscription {
        endpoint: "https://api.openai.com/v1/audio/transcriptions".to_owned(),
        model: "other-model".to_owned(),
    };
    h.engine.consent_remote_audio(wrong, true).unwrap();
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(h.capture.stats().1, 0);
    assert_eq!(h.engine.snapshot().state, AudioState::Ready);

    // Exact consent allows capture and a single transcription call.
    h.engine.consent_remote_audio(route.clone(), true).unwrap();
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    h.asr.reply(&[], "remote transcript");
    let mark = h.events.mark();
    h.stop_listening(s);
    h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(h.asr.calls().len(), 1);
    h.wait_snapshot(|snap| snap.state == AudioState::Ready);

    // Revoking while transcription is pending cancels it and drops late text.
    let started = Signal::default();
    h.asr.script(AsrScript::ObeyCancel {
        started: started.clone(),
    });
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.engine.stop_listening(s).unwrap();
    assert!(started.wait(WAIT));
    h.engine.consent_remote_audio(route.clone(), false).unwrap();
    h.events.wait_since(mark, |ev| {
        has(
            ev,
            |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed),
        ) && h.engine.snapshot().state == AudioState::Ready
    });
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(
        h.asr.calls().len(),
        2,
        "revocation must not issue new audio"
    );
    assert!(!has(&h.events.snapshot()[mark..], |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    // After revocation, starting again is refused before capture.
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(h.engine.snapshot().state, AudioState::Ready);
    assert_eq!(h.asr.calls().len(), 2);
    h.engine.shutdown().unwrap();
}

#[test]
fn missing_asr_readiness_refuses_capture_and_transcription_errors_are_typed() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Unavailable("local_model_missing"),
    );
    let s = stamp(31, 1, 1);
    h.open_and_grant(s);
    let mark = h.events.mark();
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::RecognitionUnavailable {
                    reason: "local_model_missing",
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::RecognitionUnavailable {
            reason: "local_model_missing",
            ..
        }
    )));
    assert_eq!(h.capture.stats().1, 0);
    assert_eq!(h.engine.snapshot().state, AudioState::Ready);

    h.asr
        .set_readiness(AsrReadiness::Ready { streaming: false });
    h.asr.script(AsrScript::Fail("local_asr_unreachable"));
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::UtteranceDiscarded {
                    reason: DiscardReason::AsrUnavailable("local_asr_unreachable"),
                    ..
                }
            )
        })
    });
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));

    // Empty / punctuation-only final text is unclear, not a command.
    h.asr.reply(&[], " ... ");
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::UtteranceDiscarded {
                    reason: DiscardReason::Unclear,
                    ..
                }
            )
        })
    });
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    h.engine.shutdown().unwrap();
}

#[test]
fn buffer_overflow_stops_capture_and_discards_samples_without_transcription() {
    let mut config = compact_config();
    config.max_utterance_ms = 300;
    config.min_speech_ms = 100;
    config.trailing_silence_ms = 100;
    config.pre_roll_ms = 50;
    let h = Harness::new(
        config,
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(40, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::Continuous);
    let mark = h.events.mark();
    h.capture.push_chunk(speech_chunk(100));
    h.capture.push_chunk(speech_chunk(100));
    h.capture.push_chunk(speech_chunk(100));
    h.capture.push_chunk(speech_chunk(100));
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::UtteranceDiscarded {
                    reason: DiscardReason::BufferOverflow,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::UtteranceDiscarded {
            reason: DiscardReason::BufferOverflow,
            ..
        }
    )));
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Error)
    ));
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    assert!(h.asr.calls().is_empty());
    let snap = h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.mic_active);
    assert!(!snap.cleanup_locked);
    assert!(!h.capture.stats().0);
    // Later audio is ignored because capture was released.
    h.capture.push_chunk(speech_chunk(100));
    std::thread::sleep(Duration::from_millis(30));
    assert!(h.asr.calls().is_empty());
    h.engine.shutdown().unwrap();
}

#[test]
fn busy_missing_format_mismatch_and_unplugged_devices_are_reported_and_cleaned() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(41, 1, 1);
    h.open_and_grant(s);
    for reason in [MicUnavailableReason::Busy, MicUnavailableReason::NoDevice] {
        h.capture.fail_start(reason);
        let mark = h.events.mark();
        h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
        let seen = h.events.wait_since(mark, |ev| {
            has(ev, |e| matches!(e, AudioEvent::MicUnavailable { reason: seen_reason, .. } if *seen_reason == reason))
        });
        assert!(has(
            &seen,
            |e| matches!(e, AudioEvent::MicUnavailable { reason: seen_reason, .. } if *seen_reason == reason)
        ));
        let snap = h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.cleanup_locked);
        assert!(!snap.mic_active);
        assert!(!h.capture.stats().0);
        assert!(h.asr.calls().is_empty());
    }
    // Start failure with failed cleanup is unconfirmed and locks admission.
    h.capture.fail_start(MicUnavailableReason::DriverFailure);
    h.capture.fail_cancel(MicUnavailableReason::DriverFailure);
    let mark = h.events.mark();
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(
            ev,
            |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed),
        )
    });
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed && !result.microphone)
    ));
    assert!(h.engine.snapshot().cleanup_locked);
    let mark = h.events.mark();
    h.engine.retry_cleanup(s).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Retry))
    });
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed)
    ));
    h.wait_snapshot(|snap| !snap.cleanup_locked);
    h.open_and_grant(s);

    // Format mismatch: wrong sample rate chunk fails closed, releases capture.
    h.start_listening(s, ListenMode::PushToTalk);
    let mark = h.events.mark();
    h.capture.push_chunk(AudioClip {
        sample_rate_hz: 48_000,
        channels: 1,
        samples: vec![0.1; 480],
    });
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::UnsupportedFormat,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::MicUnavailable {
            reason: MicUnavailableReason::UnsupportedFormat,
            ..
        }
    )));
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.mic_active);
    assert!(h.asr.calls().is_empty());

    // Unplug while speech is active: discard, release and report Disconnected.
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.capture
        .push_error(CaptureFailure::new(MicUnavailableReason::Disconnected));
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::Disconnected,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::UtteranceDiscarded {
            reason: DiscardReason::CaptureFailed,
            ..
        }
    )));
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Error)
    ));
    h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.mic_active);
    assert!(h.asr.calls().is_empty());
    h.engine.shutdown().unwrap();
}

#[test]
fn capture_stop_failure_discards_capture_and_unconfirmed_cancel_locks_until_retry() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(42, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    h.capture.fail_stop(MicUnavailableReason::DriverFailure);
    let mark = h.events.mark();
    h.engine.stop_listening(s).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::DriverFailure,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::UtteranceDiscarded {
            reason: DiscardReason::CaptureFailed,
            ..
        }
    )));
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::UtteranceEnd)
    ));
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    assert!(h.asr.calls().is_empty());
    h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.mic_active);

    // Stop and cancel both failing leaves admission locked and mic inactive.
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    h.capture.fail_stop(MicUnavailableReason::Busy);
    h.capture.fail_cancel(MicUnavailableReason::Busy);
    let mark = h.events.mark();
    h.engine.stop_listening(s).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(
            ev,
            |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed),
        )
    });
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed && !result.microphone)
    ));
    let snap = h.wait_snapshot(|snap| snap.cleanup_locked);
    assert_eq!(snap.state, AudioState::Error);
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    h.events.wait_since(0, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::CleanupPending,
                    ..
                }
            )
        })
    });
    let starts = h.capture.stats().1;
    let mark = h.events.mark();
    h.engine.retry_cleanup(s).unwrap();
    h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Retry))
    });
    h.wait_snapshot(|snap| !snap.cleanup_locked && snap.state == AudioState::Stopped);
    assert_eq!(
        h.capture.stats().1,
        starts,
        "locked engine must not call capture.start"
    );
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::LiveSessionRequired,
                    ..
                }
            )
        })
    });
    h.engine.shutdown().unwrap();
}

#[test]
fn mute_releases_mic_cancels_utterance_and_only_continuous_or_toggle_resumes() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(50, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.engine.set_muted(true).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Mute))
    });
    assert!(seen.iter().any(|e| matches!(
        e,
        AudioEvent::AudioState {
            muted: true,
            mic_active: false,
            state: AudioState::Ready,
            ..
        }
    )));
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    assert!(!h.capture.stats().0);
    assert!(h.asr.calls().is_empty());
    assert_eq!(h.engine.snapshot().state, AudioState::Ready);
    assert!(h.engine.snapshot().muted);
    // PTT mute does not arm or record while muted; unmute needs a fresh press.
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    h.events.wait_since(0, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::Muted,
                    ..
                }
            )
        })
    });
    let starts_before = h.capture.stats().1;
    let mark = h.events.mark();
    h.engine.set_muted(false).unwrap();
    h.wait_snapshot(|snap| !snap.muted && snap.state == AudioState::Ready);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(h.capture.stats().1, starts_before);
    assert!(!has(&h.events.snapshot()[mark..], |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));

    // Continuous mute pauses and unmute resumes capture without old audio.
    h.start_listening(s, ListenMode::Continuous);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.engine.set_muted(true).unwrap();
    h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Mute))
    });
    assert!(!h.capture.stats().0);
    assert!(h.asr.calls().is_empty());
    let starts_before = h.capture.stats().1;
    h.engine.set_muted(false).unwrap();
    h.wait_snapshot(|snap| snap.state == AudioState::Listening && snap.mic_active && !snap.muted);
    assert_eq!(h.capture.stats().1, starts_before + 1);
    h.asr.reply(&[], "after unmute");
    let mark = h.events.mark();
    h.capture.push_chunk(speech_chunk(200));
    for _ in 0..3 {
        h.capture.push_chunk(silence_chunk(100));
    }
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(final_texts(&seen), vec![(s, 3, "after unmute".to_owned())]);
    assert_eq!(h.asr.calls().len(), 1);
    h.engine.shutdown().unwrap();
}

#[test]
fn stop_while_capturing_cancels_mic_and_never_transcribes() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(51, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::Continuous);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.engine.stop_all(stamp(51, 2, 2)).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Stop))
            && h.engine.snapshot().state == AudioState::Ready
    });
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    assert!(h.asr.calls().is_empty());
    let stats = h.capture.stats();
    assert!(!stats.0);
    assert_eq!(stats.2, 0, "abandoning capture must cancel, not stop");
    assert_eq!(stats.3, 1);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    assert!(h.asr.calls().is_empty());
    assert_eq!(h.engine.snapshot().state, AudioState::Ready);
    h.engine.shutdown().unwrap();
}

#[test]
fn stop_during_transcription_obeys_cancel_and_drops_late_result() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let started = Signal::default();
    h.asr.script(AsrScript::ObeyCancel {
        started: started.clone(),
    });
    let s = stamp(52, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.engine.stop_listening(s).unwrap();
    assert!(started.wait(WAIT));
    h.wait_snapshot(|snap| snap.state == AudioState::Transcribing);
    let stop_mark = h.events.mark();
    h.engine.stop_all(stamp(52, 2, 2)).unwrap();
    let seen = h.events.wait_since(stop_mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Stop))
            && h.engine.snapshot().state == AudioState::Ready
    });
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    assert!(!has(&seen, |e| matches!(
        e,
        AudioEvent::PartialTranscript { .. }
    )));
    std::thread::sleep(Duration::from_millis(30));
    assert!(!has(&h.events.snapshot()[mark..], |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));

    // The live session remains open for a new explicit utterance.
    h.asr.reply(&[], "fresh utterance");
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(
        final_texts(&seen),
        vec![(s, 2, "fresh utterance".to_owned())]
    );
    h.engine.shutdown().unwrap();
}

#[test]
fn stalled_transcription_reports_unconfirmed_cleanup_then_late_result_is_dropped() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let started = Signal::default();
    let release = Signal::default();
    h.asr.script(AsrScript::IgnoreCancel {
        started: started.clone(),
        release: release.clone(),
        final_text: "late final must not appear",
    });
    let s = stamp(53, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.engine.stop_listening(s).unwrap();
    assert!(started.wait(WAIT));
    h.wait_snapshot(|snap| snap.state == AudioState::Transcribing);
    let stop_mark = h.events.mark();
    h.engine.stop_all(stamp(53, 2, 2)).unwrap();
    h.wait_snapshot(|snap| snap.state == AudioState::Stopping && snap.cleanup_pending);
    h.clock.advance(2_001);
    let seen = h.events.wait_since(stop_mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed && !result.transcription))
    });
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed && !result.transcription && result.cause == CleanupCause::Stop)
    ));
    let snap = h.wait_snapshot(|snap| snap.state == AudioState::Error && snap.cleanup_locked);
    assert!(!snap.live);
    // Admission is locked while transcription cleanup is unconfirmed.
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    h.events.wait_since(0, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::CleanupPending,
                    ..
                }
            )
        })
    });
    let release_mark = h.events.mark();
    release.set();
    let seen = h.events.wait_since(release_mark, |ev| {
        has(
            ev,
            |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed),
        )
    });
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Stop)
    ));
    let snap = h.wait_snapshot(|snap| snap.state == AudioState::Stopped && !snap.cleanup_locked);
    assert!(!snap.live);
    assert!(!has(&h.events.snapshot()[mark..], |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    assert!(!has(&h.events.snapshot()[mark..], |e| matches!(
        e,
        AudioEvent::PartialTranscript { .. }
    )));
    h.engine.shutdown().unwrap();
}

#[test]
fn barge_in_cancels_playback_once_without_creating_a_job() {
    let mut config = compact_config();
    config.min_speech_ms = 100;
    config.trailing_silence_ms = 2_000;
    config.max_utterance_ms = 4_000;
    config.max_chunk_ms = 250;
    let h = Harness::new(
        config,
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let started = Signal::default();
    h.speaker.script(SpeakerScript::WaitCancel {
        started: started.clone(),
    });
    let s = stamp(60, 1, 1);
    let speak_stamp = stamp(60, 1, 2);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::Continuous);
    let mark = h.events.mark();
    h.engine
        .speak(
            speak_stamp,
            "Here is the answer text companion",
            PlaybackControls::default(),
        )
        .unwrap();
    assert!(started.wait(WAIT));
    h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Speaking,
                    ..
                }
            )
        })
    });
    assert_eq!(h.engine.snapshot().state, AudioState::Listening);

    // User speaks while output is playing: one barge-in cancels playback and
    // the same chunk starts the new utterance for display only.
    let barge_mark = h.events.mark();
    h.capture.push_chunk(speech_chunk(150));
    let seen = h.events.wait_since(barge_mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::BargeIn { .. }))
            && has(ev, |e| {
                matches!(
                    e,
                    AudioEvent::PlaybackState {
                        state: PlaybackState::Cancelled,
                        ..
                    }
                )
            })
    });
    let barge_events: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            AudioEvent::BargeIn {
                stamp,
                playback,
                utterance,
            } => Some((*stamp, *playback, *utterance)),
            _ => None,
        })
        .collect();
    assert_eq!(barge_events, vec![(s, 1, 1)]);
    assert_eq!(h.engine.snapshot().state, AudioState::Listening);

    // More speech does not re-emit barge-in for the already cancelled playback.
    h.capture.push_chunk(speech_chunk(150));
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(
        count(&h.events.snapshot(), |e| matches!(
            e,
            AudioEvent::BargeIn { .. }
        )),
        1
    );
    assert!(
        h.asr.calls().is_empty(),
        "partial speech or barge-in must not submit a job"
    );

    // The user's new utterance is still explicit to finish; only ASR runs.
    h.asr.reply(&[], "actually open settings");
    let mark = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(
        final_texts(&seen),
        vec![(s, 1, "actually open settings".to_owned())]
    );
    assert_eq!(
        count(&h.events.snapshot(), |e| matches!(
            e,
            AudioEvent::BargeIn { .. }
        )),
        1
    );
    assert_eq!(h.speaker.calls().len(), 1);
    h.engine.shutdown().unwrap();
}

#[test]
fn explicit_ptt_speaks_over_playback_and_stop_or_interrupt_do_not_emit_barge_in() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(61, 1, 1);
    h.open_and_grant(s);
    let started = Signal::default();
    h.speaker.script(SpeakerScript::WaitCancel {
        started: started.clone(),
    });
    let mark = h.events.mark();
    h.engine
        .speak(speak_stamp(s), "response", PlaybackControls::default())
        .unwrap();
    assert!(started.wait(WAIT));
    h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Speaking,
                    ..
                }
            )
        })
    });
    // Pressing listen while speaking is an explicit barge-in.
    let mark = h.events.mark();
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    h.wait_snapshot(|snap| snap.state == AudioState::Listening && snap.mic_active);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::BargeIn { .. }))
            && has(ev, |e| {
                matches!(
                    e,
                    AudioEvent::PlaybackState {
                        state: PlaybackState::Cancelled,
                        ..
                    }
                )
            })
    });
    assert_eq!(count(&seen, |e| matches!(e, AudioEvent::BargeIn { .. })), 1);
    h.engine.stop_listening(s).unwrap();
    h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.mic_active);

    // Central Stop cancels playback without the BargeIn event.
    let started = Signal::default();
    h.speaker.script(SpeakerScript::WaitCancel {
        started: started.clone(),
    });
    let mark = h.events.mark();
    h.engine
        .speak(
            speak_stamp(s),
            "second response",
            PlaybackControls::default(),
        )
        .unwrap();
    assert!(started.wait(WAIT));
    h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Speaking,
                    ..
                }
            )
        })
    });
    let stop_mark = h.events.mark();
    h.engine.stop_all(stamp(61, 2, 2)).unwrap();
    let seen = h.events.wait_since(stop_mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::PlaybackState { state: PlaybackState::Cancelled, .. }))
            && has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Stop))
    });
    assert!(!has(&seen, |e| matches!(e, AudioEvent::BargeIn { .. })));
    h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.speaking);

    // Explicit InterruptPlayback also cancels without BargeIn.
    let started = Signal::default();
    h.speaker.script(SpeakerScript::WaitCancel {
        started: started.clone(),
    });
    let mark = h.events.mark();
    h.engine
        .speak(
            speak_stamp(s),
            "third response",
            PlaybackControls::default(),
        )
        .unwrap();
    assert!(started.wait(WAIT));
    h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Speaking,
                    ..
                }
            )
        })
    });
    let int_mark = h.events.mark();
    h.engine.interrupt_playback(stamp(61, 3, 3)).unwrap();
    let seen = h.events.wait_since(int_mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Cancelled,
                    ..
                }
            )
        })
    });
    assert!(!has(&seen, |e| matches!(e, AudioEvent::BargeIn { .. })));
    h.engine.shutdown().unwrap();
}

fn speak_stamp(stamp: AudioStamp) -> AudioStamp {
    AudioStamp {
        epoch: stamp.epoch + 1,
        ..stamp
    }
}

#[test]
fn speech_output_forwards_voice_and_language_controls_and_remote_tts_needs_consent() {
    let local = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    local
        .speaker
        .script(SpeakerScript::Immediate(PlaybackReport::completed()));
    let controls = PlaybackControls {
        voice: Some("Microsoft Premwadee".to_owned()),
        language: Some("th-TH".to_owned()),
        rate: Some(-1),
        volume: Some(85),
    };
    let s = stamp(70, 1, 1);
    let mark = local.events.mark();
    local.engine.speak(s, "สวัสดีค่ะ", controls.clone()).unwrap();
    let seen = local.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Completed,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::PlaybackState {
            state: PlaybackState::Speaking,
            ..
        }
    )));
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::PlaybackState { state: PlaybackState::Completed, stamp: seen_stamp, .. } if *seen_stamp == s)
    ));
    assert_eq!(
        local.speaker.calls(),
        vec![SpeakerCall {
            text: "สวัสดีค่ะ".to_owned(),
            controls,
        }]
    );
    assert!(
        has(&local.events.snapshot(), |e| matches!(
            e,
            AudioEvent::AudioState {
                state: AudioState::Stopped,
                ..
            }
        )) || local.engine.snapshot().state == AudioState::Stopped
    );

    let endpoint = "https://tts.example/v1/speak".to_owned();
    let model = "tts-voice-1".to_owned();
    let remote = Harness::with_backend(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
        SpeakerBackend::RemoteTts {
            endpoint: endpoint.clone(),
            model: model.clone(),
        },
    );
    remote
        .speaker
        .script(SpeakerScript::Immediate(PlaybackReport::completed()));
    remote
        .speaker
        .script(SpeakerScript::Immediate(PlaybackReport::completed()));
    let remote_controls = PlaybackControls {
        voice: Some("th-voice".to_owned()),
        language: Some("th-TH".to_owned()),
        rate: None,
        volume: None,
    };
    let mark = remote.events.mark();
    remote
        .engine
        .speak(s, "remote text", remote_controls.clone())
        .unwrap();
    let seen = remote.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Denied,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::PlaybackState {
            state: PlaybackState::Denied,
            reason: Some("remote_audio_not_consented"),
            ..
        }
    )));
    assert!(remote.speaker.calls().is_empty());
    // Consent for different voice controls does not match.
    let wrong_route = AudioRoute::RemoteTts {
        endpoint: endpoint.clone(),
        model: model.clone(),
        voice: Some("en-voice".to_owned()),
        language: Some("en-US".to_owned()),
    };
    remote
        .engine
        .consent_remote_audio(wrong_route, true)
        .unwrap();
    let mark = remote.events.mark();
    remote
        .engine
        .speak(s, "remote text", remote_controls.clone())
        .unwrap();
    remote.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Denied,
                    ..
                }
            )
        })
    });
    assert!(remote.speaker.calls().is_empty());
    // Exact route consent (endpoint, model, voice and language) is required.
    let exact_route = AudioRoute::RemoteTts {
        endpoint,
        model,
        voice: remote_controls.voice.clone(),
        language: remote_controls.language.clone(),
    };
    remote
        .engine
        .consent_remote_audio(exact_route, true)
        .unwrap();
    let mark = remote.events.mark();
    remote
        .engine
        .speak(s, "remote text", remote_controls.clone())
        .unwrap();
    let seen = remote.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Completed,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::PlaybackState {
            state: PlaybackState::Speaking,
            ..
        }
    )));
    assert_eq!(remote.speaker.calls().len(), 1);
    assert_eq!(remote.speaker.calls()[0].controls, remote_controls);
    local.engine.shutdown().unwrap();
    remote.engine.shutdown().unwrap();
}

#[test]
fn playback_cleanup_failure_locks_admission_until_retry_confirms() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    h.speaker.script(SpeakerScript::Immediate(PlaybackReport {
        outcome: PlaybackOutcome::Completed,
        cleanup_confirmed: false,
        reason: Some("purge_failed"),
    }));
    let s = stamp(71, 1, 1);
    let mark = h.events.mark();
    h.engine
        .speak(s, "will fail cleanup", PlaybackControls::default())
        .unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::PlaybackState { state: PlaybackState::CleanupUnconfirmed, .. }))
            && has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed && !result.playback))
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::PlaybackState {
            state: PlaybackState::CleanupUnconfirmed,
            reason: Some("purge_failed"),
            ..
        }
    )));
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed && !result.playback && result.cause == CleanupCause::Error)
    ));
    let snap = h.wait_snapshot(|snap| snap.cleanup_locked && snap.state == AudioState::Error);
    assert!(!snap.speaking);
    let mark = h.events.mark();
    h.engine
        .speak(s, "must be denied", PlaybackControls::default())
        .unwrap();
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Denied,
                    reason: Some("cleanup_pending"),
                    ..
                }
            )
        }) && has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::CleanupPending,
                    ..
                }
            )
        })
    });
    assert_eq!(
        count(&seen, |e| matches!(
            e,
            AudioEvent::PlaybackState {
                state: PlaybackState::Denied,
                ..
            }
        )),
        1
    );
    assert_eq!(
        h.speaker.calls().len(),
        1,
        "locked engine must not call speaker.speak"
    );
    assert_eq!(
        h.capture.stats().1,
        0,
        "locked engine must not open capture"
    );

    h.speaker.push_retry(true);
    let mark = h.events.mark();
    h.engine.retry_cleanup(stamp(71, 2, 2)).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Retry))
    });
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.playback)
    ));
    let snap = h.wait_snapshot(|snap| snap.state == AudioState::Stopped && !snap.cleanup_locked);
    assert!(
        !snap.live,
        "after unconfirmed cleanup a live session must be reopened"
    );
    h.engine.shutdown().unwrap();
}

#[test]
fn stalled_playback_cancel_reports_unconfirmed_then_settles_when_released() {
    let mut config = compact_config();
    config.cleanup_grace_ms = 500;
    let h = Harness::new(
        config,
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let started = Signal::default();
    let release = Signal::default();
    h.speaker.script(SpeakerScript::IgnoreCancel {
        started: started.clone(),
        release: release.clone(),
        cleanup_confirmed: true,
    });
    let s = stamp(72, 1, 1);
    let mark = h.events.mark();
    h.engine
        .speak(s, "stalled output", PlaybackControls::default())
        .unwrap();
    assert!(started.wait(WAIT));
    h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Speaking,
                    ..
                }
            )
        })
    });
    h.engine.stop_all(s).unwrap();
    h.wait_snapshot(|snap| snap.state == AudioState::Stopping);
    h.clock.advance(501);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::PlaybackState { state: PlaybackState::CleanupUnconfirmed, .. }))
            && has(ev, |e| matches!(e, AudioEvent::CleanupResult { result, .. } if !result.confirmed && !result.playback))
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::PlaybackState {
            state: PlaybackState::CleanupUnconfirmed,
            ..
        }
    )));
    let snap = h.wait_snapshot(|snap| snap.cleanup_locked && snap.state == AudioState::Error);
    assert_eq!(snap.state, AudioState::Error);
    let mark2 = h.events.mark();
    release.set();
    let seen = h.events.wait_since(mark2, |ev| {
        has(
            ev,
            |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed),
        )
    });
    assert!(has(
        &seen,
        |e| matches!(e, AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::Stop)
    ));
    let snap = h.wait_snapshot(|snap| snap.state == AudioState::Stopped && !snap.cleanup_locked);
    assert!(!snap.live);
    assert_eq!(
        count(&h.events.snapshot(), |e| matches!(
            e,
            AudioEvent::BargeIn { .. }
        )),
        0
    );
    h.engine.shutdown().unwrap();
}

#[test]
fn toggle_listening_and_repeated_start_stop_remain_bounded() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(80, 1, 1);
    h.open_and_grant(s);
    for _ in 0..5 {
        h.asr.reply(&[], "ok");
    }
    for index in 0..5 {
        let toggle_stamp = stamp(80, index + 1, index + 2);
        h.engine.toggle_listening(toggle_stamp).unwrap();
        h.wait_snapshot(|snap| snap.state == AudioState::Listening && snap.mic_active);
        h.capture.push_chunk(speech_chunk(200));
        std::thread::sleep(Duration::from_millis(25));
        let mark = h.events.mark();
        h.engine.toggle_listening(toggle_stamp).unwrap();
        let seen = h.events.wait_since(mark, |ev| {
            has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
        });
        let finals = final_texts(&seen);
        assert_eq!(finals.len(), 1);
        assert_eq!(finals[0].0, toggle_stamp);
        assert_eq!(finals[0].2, "ok");
        h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.mic_active);
    }
    let stats = h.capture.stats();
    assert!(!stats.0);
    assert_eq!(stats.1, 5);
    assert_eq!(stats.2, 5);
    assert_eq!(stats.3, 0);
    assert_eq!(h.asr.calls().len(), 5);
    assert_eq!(
        count(&h.events.snapshot(), |e| matches!(
            e,
            AudioEvent::FinalTranscript { .. }
        )),
        5
    );
    h.engine.shutdown().unwrap();
}

#[test]
fn start_while_active_is_rejected_without_second_capture_and_closed_handle_is_bounded() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(81, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    let mark = h.events.mark();
    h.engine.start_listening(s, ListenMode::PushToTalk).unwrap();
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::AlreadyListening,
                    ..
                }
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::MicUnavailable {
            reason: MicUnavailableReason::AlreadyListening,
            ..
        }
    )));
    assert_eq!(h.capture.stats().1, 1);
    h.stop_listening(s);
    h.engine.shutdown().unwrap();
    // After shutdown, the worker exits; further commands fail closed.
    let deadline = Instant::now() + WAIT;
    loop {
        match h.engine.open_session(s) {
            Err(CommandError::Closed) => break,
            Ok(()) | Err(CommandError::Busy) => {
                assert!(Instant::now() < deadline, "engine did not close");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
    assert_eq!(h.engine.snapshot().state, AudioState::Stopped);
    assert!(!h.capture.stats().0);
}

#[test]
fn engine_never_persists_audio_or_transcripts_to_disk() {
    let dir = std::env::temp_dir().join(format!("orbit-voice-ephemeral-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let before: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    h.asr.reply(&[], "ephemeral transcript ไทย");
    h.speaker
        .script(SpeakerScript::Immediate(PlaybackReport::completed()));
    let s = stamp(82, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.stop_listening(s);
    h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    h.speaker
        .script(SpeakerScript::Immediate(PlaybackReport::completed()));
    let mark = h.events.mark();
    h.engine
        .speak(s, "ephemeral reply", PlaybackControls::default())
        .unwrap();
    h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::PlaybackState {
                    state: PlaybackState::Completed,
                    ..
                }
            )
        })
    });
    h.engine.shutdown().unwrap();
    let after: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(before.len(), after.len());
    assert!(before.is_empty() && after.is_empty());
    // Events carry text/typed metadata only; no AudioClip or sample buffers.
    let events = h.events.snapshot();
    assert!(events.iter().any(|e| matches!(e, AudioEvent::FinalTranscript { text, .. } if text == "ephemeral transcript ไทย")));
    assert!(matches!(events[0], AudioEvent::AudioState { .. }));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ptt_mute_via_hold_and_toggle_exposes_clear_controls_and_config_validation() {
    // Invalid configs are rejected before spawning or opening hardware.
    let mut config = compact_config();
    config.sample_rate_hz = 0;
    let capture = FakeCapture::new();
    let asr = FakeAsr::new(local_route(), AsrReadiness::Ready { streaming: false });
    let speaker = FakeSpeaker::new(SpeakerBackend::LocalSapi);
    let result = VoiceEngine::spawn(
        capture.clone(),
        asr.clone(),
        speaker.clone(),
        config,
        |_| {},
    );
    assert!(result.is_err());
    assert_eq!(capture.stats(), (false, 0, 0, 0));

    // StopListening while nothing is active is a safe no-op; repeated stop is idempotent.
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(83, 1, 1);
    h.open_and_grant(s);
    h.engine.stop_listening(s).unwrap();
    h.engine.stop_listening(s).unwrap();
    std::thread::sleep(Duration::from_millis(25));
    assert_eq!(h.capture.stats().1, 0);
    assert_eq!(h.capture.stats().2, 0);
    h.asr.reply(&[], "first");
    h.asr.reply(&[], "second");
    for text in ["first", "second"] {
        h.start_listening(s, ListenMode::PushToTalk);
        h.capture.push_chunk(speech_chunk(200));
        std::thread::sleep(Duration::from_millis(25));
        let mark = h.events.mark();
        h.stop_listening(s);
        let seen = h.events.wait_since(mark, |ev| {
            has(ev, |e| matches!(e, AudioEvent::FinalTranscript { text: seen_text, .. } if seen_text == text))
        });
        assert!(has(
            &seen,
            |e| matches!(e, AudioEvent::FinalTranscript { text: seen_text, .. } if seen_text == text)
        ));
        h.wait_snapshot(|snap| snap.state == AudioState::Ready);
    }
    assert_eq!(h.asr.calls().len(), 2);
    h.engine.shutdown().unwrap();
}

#[test]
fn superseding_binding_drops_old_transcript_and_session_reopen_cancels_voice() {
    let h = Harness::new(
        compact_config(),
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let old_stamp = stamp(90, 1, 1);
    let new_stamp = stamp(91, 1, 2);
    let old_started = Signal::default();
    let old_release = Signal::default();
    h.asr.script(AsrScript::IgnoreCancel {
        started: old_started.clone(),
        release: old_release.clone(),
        final_text: "old superseded transcript",
    });
    h.open_and_grant(old_stamp);
    h.start_listening(old_stamp, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.engine.stop_listening(old_stamp).unwrap();
    assert!(old_started.wait(WAIT));
    assert!(h.wait_snapshot(|snap| snap.transcribing).transcribing);

    // The UI starts a new utterance bound to a newer intent/epoch while the
    // old transcription is still stalled. The old job is cancelled.
    h.asr.reply(&[], "new intent transcript");
    h.engine
        .start_listening(new_stamp, ListenMode::PushToTalk)
        .unwrap();
    h.wait_snapshot(|snap| snap.state == AudioState::Listening && snap.mic_active);
    old_release.set();
    std::thread::sleep(Duration::from_millis(40));
    assert!(!has(&h.events.snapshot()[mark..], |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark2 = h.events.mark();
    h.stop_listening(new_stamp);
    let seen = h.events.wait_since(mark2, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(
        final_texts(&seen),
        vec![(new_stamp, 2, "new intent transcript".to_owned())]
    );

    // Reopening a live session while a transcription is still blocked cancels
    // it, clears microphone consent and requires fresh explicit setup.
    let third_started = Signal::default();
    let third_release = Signal::default();
    h.asr.script(AsrScript::IgnoreCancel {
        started: third_started.clone(),
        release: third_release.clone(),
        final_text: "old session transcript",
    });
    h.start_listening(new_stamp, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let session_mark = h.events.mark();
    h.engine.stop_listening(new_stamp).unwrap();
    assert!(third_started.wait(WAIT));
    let reopen_stamp = stamp(92, 1, 3);
    h.engine.open_session(reopen_stamp).unwrap();
    h.wait_snapshot(|snap| snap.state == AudioState::Stopping && snap.cleanup_pending);
    third_release.set();
    let seen = h.events.wait_since(session_mark, |ev| {
        has(ev, |e| matches!(
            e,
            AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::SessionClosed
        )) && h.engine.snapshot().state == AudioState::Ready
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::CleanupResult { result, .. } if result.confirmed && result.cause == CleanupCause::SessionClosed
    )));
    let snap = h.wait_snapshot(|snap| snap.state == AudioState::Ready);
    assert!(!snap.mic_consent);
    assert!(!snap.mic_active);
    assert!(!has(&h.events.snapshot()[session_mark..], |e| matches!(
        e,
        AudioEvent::FinalTranscript { .. }
    )));
    let starts_before = h.capture.stats().1;
    h.engine
        .start_listening(reopen_stamp, ListenMode::PushToTalk)
        .unwrap();
    h.events.wait_since(session_mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::MicUnavailable {
                    reason: MicUnavailableReason::MicConsentRequired,
                    ..
                }
            )
        })
    });
    assert_eq!(h.capture.stats().1, starts_before);
    h.engine.shutdown().unwrap();
}

#[test]
fn silent_continuous_listening_pauses_on_idle_timeout() {
    let mut config = compact_config();
    config.trailing_silence_ms = 300;
    config.continuous_idle_pause_ms = 500;
    let h = Harness::new(
        config,
        local_route(),
        AsrReadiness::Ready { streaming: false },
    );
    let s = stamp(93, 1, 1);
    h.open_and_grant(s);
    h.start_listening(s, ListenMode::Continuous);
    let mark = h.events.mark();
    h.clock.advance(499);
    std::thread::sleep(Duration::from_millis(30));
    assert!(h.engine.snapshot().mic_active);
    h.clock.advance(2);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| {
            matches!(
                e,
                AudioEvent::CleanupResult { result, .. }
                    if result.confirmed && result.cause == CleanupCause::IdleTimeout
            )
        })
    });
    assert!(has(&seen, |e| matches!(
        e,
        AudioEvent::CleanupResult { result, .. }
            if result.confirmed && result.cause == CleanupCause::IdleTimeout
    )));
    let snap = h.wait_snapshot(|snap| snap.state == AudioState::Ready && !snap.mic_active);
    assert!(snap.live);
    assert!(!snap.cleanup_locked);
    let stats = h.capture.stats();
    assert!(!stats.0);
    assert_eq!(stats.2, 1);
    assert!(h.asr.calls().is_empty());
    // The paused lane ignores audio until the user explicitly starts again.
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    assert!(h.asr.calls().is_empty());
    h.asr.reply(&[], "after pause");
    h.start_listening(s, ListenMode::PushToTalk);
    h.capture.push_chunk(speech_chunk(200));
    std::thread::sleep(Duration::from_millis(30));
    let mark = h.events.mark();
    h.stop_listening(s);
    let seen = h.events.wait_since(mark, |ev| {
        has(ev, |e| matches!(e, AudioEvent::FinalTranscript { .. }))
    });
    assert_eq!(final_texts(&seen), vec![(s, 1, "after pause".to_owned())]);
    h.engine.shutdown().unwrap();
}

#[test]
fn coordinator_stop_prevents_queued_capture_even_after_engine_consent() {
    let capture = FakeCapture::new();
    let token = StopToken::default();
    let (tx, rx) = std::sync::mpsc::channel();
    let engine = VoiceEngine::spawn_bound(
        capture.clone(),
        FakeAsr::new(local_route(), AsrReadiness::Ready { streaming: false }),
        FakeSpeaker::new(SpeakerBackend::LocalSapi),
        compact_config(),
        move |e| {
            let _ = tx.send(e);
        },
        Arc::new(ManualClock::default()),
        token.clone(),
    )
    .unwrap();
    let s = stamp(53, 1, 1);
    engine.open_session(s).unwrap();
    engine.grant_mic(true).unwrap();
    token.request_stop();
    engine.start_listening(s, ListenMode::Toggle).unwrap();
    engine.close_session(s).unwrap();
    loop {
        if let AudioEvent::CleanupResult { stamp, result } = rx.recv_timeout(WAIT).unwrap() {
            assert_eq!(stamp, s);
            assert!(result.confirmed);
            break;
        }
    }
    assert_eq!(capture.stats().1, 0);
    engine.shutdown().unwrap();
}

#[test]
fn cleanup_callback_cannot_observe_pre_mute_listening_snapshot() {
    // Hold the worker inside its callback. The first consumer to observe
    // cleanup must already see the settled state, even before callback return.
    let (seen_tx, seen_rx) = std::sync::mpsc::channel();
    let (ack_tx, ack_rx) = std::sync::mpsc::channel();
    let engine=VoiceEngine::spawn(
        FakeCapture::new(),
        FakeAsr::new(local_route(),AsrReadiness::Ready{streaming:false}),
        FakeSpeaker::new(SpeakerBackend::LocalSapi),
        compact_config(),
        move |event| {
            if matches!(event,AudioEvent::CleanupResult{result,..} if result.cause==CleanupCause::Mute && result.confirmed) {
                seen_tx.send(()).unwrap();
                ack_rx.recv_timeout(WAIT).unwrap();
            }
        },
    ).unwrap();
    let s = stamp(54, 1, 1);
    engine.open_session(s).unwrap();
    engine.grant_mic(true).unwrap();
    engine.start_listening(s, ListenMode::Continuous).unwrap();
    engine.set_muted(true).unwrap();
    seen_rx.recv_timeout(WAIT).unwrap();
    let snapshot = engine.snapshot();
    ack_tx.send(()).unwrap();
    engine.shutdown().unwrap();
    assert_eq!(snapshot.state, AudioState::Ready);
    assert!(snapshot.muted);
    assert!(!snapshot.mic_active && !snapshot.cleanup_pending);
}

#[test]
fn stop_queued_during_async_drain_beats_a_completed_transcript() {
    let s = stamp(55, 1, 1);
    let (commands, rx) = std::sync::mpsc::sync_channel(4);
    let events = Arc::new(Events::default());
    let sink = events.clone();
    let snapshot = Arc::new(Mutex::new(VoiceSnapshot {
        state: AudioState::Stopped,
        live: false,
        muted: false,
        mic_consent: false,
        mic_active: false,
        cleanup_locked: false,
        speaking: false,
        transcribing: false,
        cleanup_pending: false,
    }));
    let mut worker = Worker::new(
        FakeCapture::new(),
        FakeAsr::new(local_route(), AsrReadiness::Ready { streaming: true }),
        FakeSpeaker::new(SpeakerBackend::LocalSapi),
        compact_config(),
        move |event| {
            if matches!(event, AudioEvent::PartialTranscript { .. }) {
                commands
                    .try_send(VoiceCommand::StopAll { stamp: s })
                    .unwrap();
            }
            sink.push(event);
        },
        Arc::new(ManualClock::default()),
        rx,
        snapshot,
    );
    worker.live = true;
    worker.asr_job = Some(ActiveAsr {
        job_id: 1,
        kind: AsrJobKind::Final,
        utterance: 1,
        stamp: s,
        cancel: StopToken::default(),
        cancel_requested: false,
        thread: None,
    });
    worker
        .asr_partial_tx
        .send(AsrPartial {
            job_id: 1,
            text: "draft".into(),
        })
        .unwrap();
    worker
        .asr_done_tx
        .send(AsrDone {
            job_id: 1,
            result: Ok(Some("stale".into())),
        })
        .unwrap();
    worker.drain_async();
    let seen = events.snapshot();
    assert_eq!(partial_texts(&seen), vec!["draft".to_owned()]);
    assert!(final_texts(&seen).is_empty());
    assert!(has(
        &seen,
        |event| matches!(event,AudioEvent::CleanupResult{result,..} if result.cause==CleanupCause::Stop && result.confirmed)
    ));
}
