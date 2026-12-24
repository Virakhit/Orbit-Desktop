use orbit_desktop::audio::live::{CleanupCause, CleanupResult};

pub(super) fn released(result: &CleanupResult) -> bool {
    result.cause == CleanupCause::SessionClosed
        && result.confirmed
        && result.microphone
        && result.playback
        && result.transcription
}

use super::{
    core_live::{coordinator, Capability, Event, Lane, Stamp, State},
    voice::{self, AsrLanguage, LocalWhisper, NativeMicrophone, SapiSpeaker},
    worker::{Decision, JobUi, Outcome},
    Fallible,
};
use orbit_desktop::{
    audio::live::{
        AudioEvent, AudioStamp, AudioState, ListenMode, SystemClock, VoiceConfig, VoiceEngine,
    },
    job::JobId,
    runtime::StopToken,
};
use std::{
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, TryRecvError},
        Arc,
    },
    time::{Duration, Instant},
};

fn audio_stamp(s: Stamp) -> AudioStamp {
    AudioStamp::new(s.session.0, s.job, s.intent, s.observation, s.epoch)
}

// StopListening only ends a clip. Only CloseSession settles ASR, mic and
// playback together. No final text is returned before this barrier.
fn close(engine: &VoiceEngine, events: &Receiver<AudioEvent>, expected: AudioStamp) -> bool {
    let until = Instant::now() + Duration::from_secs(3);
    if engine.close_session(expected).is_err() {
        return false;
    }
    while let Ok(event) = events.recv_timeout(until.saturating_duration_since(Instant::now())) {
        if let AudioEvent::CleanupResult { stamp, result } = event {
            if stamp != expected || !result.confirmed {
                return false;
            }
            if released(&result) {
                return !engine.snapshot().cleanup_locked;
            }
        }
        if Instant::now() >= until {
            break;
        }
    }
    false
}

fn collect(
    ui: &JobUi,
    s: Stamp,
    stop: &StopToken,
    finish: Receiver<()>,
    engine: &VoiceEngine,
    events: &Receiver<AudioEvent>,
) -> Fallible<String> {
    let core = coordinator();
    let expected = audio_stamp(s);
    let failed = |_| "Audio worker unavailable. Type instead.";
    stop.check()?;
    engine.open_session(expected).map_err(failed)?;
    engine.grant_mic(true).map_err(failed)?;
    engine
        .start_listening(expected, ListenMode::Toggle)
        .map_err(failed)?;
    let started = Instant::now();
    let mut finishing = false;
    loop {
        stop.check()?;
        if started.elapsed() > Duration::from_secs(65) {
            return Err("Voice timed out. Review the task before retrying.");
        }
        if !finishing {
            match finish.try_recv() {
                Err(TryRecvError::Disconnected) => return Err("Audio control closed."),
                Err(TryRecvError::Empty) if started.elapsed() < Duration::from_secs(20) => {}
                _ => {
                    engine.stop_listening(expected).map_err(failed)?;
                    finishing = true;
                }
            }
        }
        let event = match events.recv_timeout(Duration::from_millis(15)) {
            Ok(e) => e,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err("Audio worker closed."),
        };
        match event {
            AudioEvent::AudioState { stamp, state, .. } if stamp == expected => match state {
                AudioState::Listening => {
                    core.phase(s, State::Listening)?;
                    ui.status("Listening · local staged transcription · tap mic to finish")?;
                }
                AudioState::Transcribing => {
                    core.phase(s, State::Transcribing)?;
                    ui.status("Transcribing locally · waiting for final speech")?;
                }
                _ => {}
            },
            AudioEvent::PartialTranscript { stamp, text, .. } if stamp == expected => {
                let _ = core.publish(s, Lane::Asr, Event::PartialTranscript(text));
            }
            AudioEvent::FinalTranscript { stamp, text, .. } if stamp == expected => {
                stop.check()?;
                core.publish(s, Lane::Asr, Event::FinalTranscript(text.clone()))?;
                return Ok(text);
            }
            AudioEvent::RecognitionUnavailable { .. } => {
                return Err(
                    "Local ASR unavailable. Check whisper.cpp on port 8080 or type instead.",
                )
            }
            AudioEvent::MicUnavailable { .. } => {
                return Err("Microphone unavailable. Check device permissions or type instead.")
            }
            AudioEvent::UtteranceDiscarded { .. } => {
                return Err("Voice discarded. Review the command or type instead.")
            }
            AudioEvent::CleanupResult { result, .. } if !result.confirmed => {
                return Err("Audio cleanup unconfirmed.")
            }
            _ => {}
        }
    }
}

fn capture(ui: &JobUi, s: Stamp, finish: Receiver<()>, safe: &mut bool) -> Fallible<String> {
    let core = coordinator();
    let expected = audio_stamp(s);
    let stop = core.token(s)?;
    let language = ui
        .request
        .origin
        .as_ref()
        .map_or(AsrLanguage::Auto, |o| o.language);
    let prompt=format!("Allow one live microphone clip and local transcription ({})?\r\n{} · whisper.cpp\r\nUp to 20 s. Repeated short segments for draft text and one final clip. Local server identity and retention unverified. Clear final speech submits automatically from the bar.",language.code(),voice::LOCAL);
    if !matches!(
        core.request(s, Capability::RemoteAudio, || ui.ask(prompt, None, None))?,
        Decision::Allow(None)
    ) {
        return Err("Local transcription declined. No audio captured.");
    }
    // The bar requires an explicit microphone click and the decision above.
    core.admit(
        core.permit(s, Capability::Microphone, "one clip", "WinMM")?,
        Lane::Mic,
        "WinMM",
    )?;
    core.admit(
        core.permit(
            s,
            Capability::RemoteAudio,
            "local draft and final",
            voice::LOCAL,
        )?,
        Lane::Asr,
        voice::LOCAL,
    )?;
    if !matches!(finish.try_recv(), Err(TryRecvError::Empty)) {
        return Err("Recording ended before permission. No microphone opened.");
    }
    let (tx, events) = mpsc::sync_channel(64);
    let engine = VoiceEngine::spawn_bound(
        NativeMicrophone::bound(stop.clone()),
        LocalWhisper::new(language),
        SapiSpeaker,
        VoiceConfig::default(),
        move |event| {
            let _ = tx.try_send(event);
        },
        Arc::new(SystemClock::new()),
        stop.clone(),
    )
    .map_err(|_| "Voice worker unavailable.")?;
    let result = collect(ui, s, &stop, finish, &engine, &events);
    *safe = close(&engine, &events, expected);
    let _ = engine.shutdown();
    stop.check()?;
    result
}

pub(super) fn listen(ui: &JobUi, finish: Receiver<()>) -> Outcome {
    let (mut outcome, speech) = listen_final(ui, finish);
    if let Some(s) = speech {
        outcome.text = format!("Transcript\n{s}");
    }
    outcome
}
pub(super) fn listen_final(ui: &JobUi, finish: Receiver<()>) -> (Outcome, Option<String>) {
    let core = coordinator();
    let s = match core.begin(JobId(ui.number), ui.stop.clone()) {
        Ok(s) => s,
        Err(e) => {
            return (
                Outcome {
                    text: e.into(),
                    safe: core.snapshot().0.is_none(),
                },
                None,
            )
        }
    };
    let mut clean = true;
    let result = capture(ui, s, finish, &mut clean);
    let safe = core.finish(clean, result.is_ok());
    let text = if !safe {
        "Stopping · audio cleanup unconfirmed. New work disabled.".into()
    } else if ui.stop.cancelled() {
        "Stopped. Audio discarded.".into()
    } else {
        match result {
            Ok(text) => {
                return (
                    Outcome {
                        text: String::new(),
                        safe,
                    },
                    Some(text),
                )
            }
            Err(e) => e.into(),
        }
    };
    (Outcome { text, safe }, None)
}

/// Voice lives in the coordinator's interactive session, independently of the
/// shorter task epochs. No transcript callback has access to the input driver.
pub(super) struct Conversation {
    stamp: Stamp,
    stop: StopToken,
    engine: VoiceEngine,
    rx: Receiver<AudioEvent>,
    latest: u64,
    echo: Option<u64>,
    said: String,
}
pub(super) enum Turn {
    Interrupt,
    Draft(String),
    Final(String),
    Review(String),
    Off(&'static str),
}

pub(super) fn conversation(ui: &JobUi, tx: std::sync::mpsc::Sender<Conversation>) -> Outcome {
    let core = coordinator();
    let Ok(s) = core.begin(JobId(ui.number), ui.stop.clone()) else {
        return Outcome {
            text: "Audio busy".into(),
            safe: false,
        };
    };
    let result = (|| -> Fallible<()> {
        let language = ui
            .request
            .origin
            .as_ref()
            .map_or(AsrLanguage::Auto, |o| o.language);
        let prompt=format!("Enable continuous mic and Windows speech until Stop, mic off or 2 min silence?\r\nLocal staged whisper.cpp ({}) · {}. Trust this local service before enabling. It may retain audio. Use headphones. Clear final turns submit automatically. Screen and model calls still require consent.",language.code(),voice::LOCAL);
        if !matches!(
            core.request(s, Capability::RemoteAudio, || ui.ask(prompt, None, None))?,
            Decision::Allow(None)
        ) {
            return Err("Microphone off.");
        }
        core.admit(
            core.permit(
                s,
                Capability::Microphone,
                "continuous conversation",
                "WinMM",
            )?,
            Lane::Mic,
            "WinMM",
        )?;
        core.admit(
            core.permit(
                s,
                Capability::RemoteAudio,
                "local staged turns",
                voice::LOCAL,
            )?,
            Lane::Asr,
            voice::LOCAL,
        )?;
        let stop = core.voice_session(s)?;
        let token = stop.clone();
        let (events, rx) = mpsc::sync_channel(64);
        let engine = VoiceEngine::spawn_bound(
            NativeMicrophone::bound(stop.clone()),
            LocalWhisper::new(language),
            SapiSpeaker,
            VoiceConfig {
                min_speech_ms: 280,
                trailing_silence_ms: 850,
                ..Default::default()
            },
            move |event| {
                if matches!(
                    event,
                    AudioEvent::VoiceActivity {
                        activity: orbit_desktop::audio::live::VoiceActivity::SpeechStart,
                        ..
                    }
                ) {
                    coordinator().interrupt_voice_turn(s);
                }
                if events.try_send(event).is_err() {
                    token.request_stop();
                }
            },
            Arc::new(SystemClock::new()),
            stop.clone(),
        )
        .map_err(|_| "Audio unavailable.")?;
        let expected = audio_stamp(s);
        let c = Conversation {
            stamp: s,
            stop,
            engine,
            rx,
            latest: 0,
            echo: None,
            said: String::new(),
        };
        c.engine
            .open_session(expected)
            .and_then(|_| c.engine.grant_mic(true))
            .and_then(|_| c.engine.start_listening(expected, ListenMode::Continuous))
            .map_err(|_| "Cannot start voice session.")?;
        ui.stop.check()?;
        tx.send(c).map_err(|_| "Audio session was cancelled.")
    })();
    if result.is_err() {
        core.close_voice(s)
    }
    Outcome {
        safe: core.finish(true, result.is_ok()),
        text: result.err().unwrap_or_default().into(),
    }
}
fn clear_turn(text: &str) -> bool {
    let t = text.trim();
    super::agent::safe_text(t)
        && t.chars().filter(|c| c.is_alphabetic()).count() >= 2
        && !["...", "…", "-"].iter().any(|v| t.ends_with(v))
        && !t.contains(['[', ']', '(', ')'])
        && !matches!(t.to_lowercase().as_str(), "um" | "uh" | "เอ่อ" | "อืม")
        && super::command::route(t) != super::command::Intent::Clarify
}
impl Conversation {
    pub fn token(&self) -> StopToken {
        self.stop.clone()
    }
    pub fn say(&mut self, report: &str) {
        if self.stop.cancelled() {
            return;
        }
        self.said = report
            .lines()
            .take(3)
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(480)
            .collect();
        let _ = self.engine.speak(
            audio_stamp(self.stamp),
            self.said.clone(),
            Default::default(),
        );
    }
    pub fn poll(&mut self) -> Option<Turn> {
        use orbit_desktop::audio::live::VoiceActivity;
        if self.stop.cancelled() {
            return Some(Turn::Off("Voice authorization ended."));
        }
        while let Ok(e) = self.rx.try_recv() {
            match e {
                AudioEvent::BargeIn { utterance, .. } => self.echo = Some(utterance),
                AudioEvent::VoiceActivity {
                    utterance,
                    activity: VoiceActivity::SpeechStart,
                    ..
                } => {
                    self.latest = utterance;
                    return Some(Turn::Interrupt);
                }
                AudioEvent::PartialTranscript {
                    utterance, text, ..
                } if utterance == self.latest => return Some(Turn::Draft(text)),
                AudioEvent::FinalTranscript {
                    stamp,
                    utterance,
                    text,
                } if stamp == audio_stamp(self.stamp)
                    && utterance == self.latest
                    && utterance != 0 =>
                {
                    self.latest = 0;
                    let speech = text.trim().trim_end_matches(['.', '!', '。']).to_string();
                    if super::command::route(&speech) == super::command::Intent::Stop {
                        return Some(Turn::Final(speech));
                    }
                    // Acoustic overlap is ambiguous without echo cancellation.
                    // Interrupt immediately, but never auto-submit an overlap.
                    if self.echo == Some(utterance)
                        || (!self.said.is_empty()
                            && self.said.to_lowercase().contains(&speech.to_lowercase()))
                        || !clear_turn(&speech)
                    {
                        return Some(Turn::Review(speech));
                    }
                    return Some(Turn::Final(speech));
                }
                AudioEvent::CleanupResult { result, .. }
                    if !result.confirmed || result.cause == CleanupCause::IdleTimeout =>
                {
                    return Some(Turn::Off(
                        "Listening ended. Check audio or tap mic to restart.",
                    ))
                }
                AudioEvent::RecognitionUnavailable { .. } => {
                    return Some(Turn::Off(
                        "Local whisper.cpp unavailable at 127.0.0.1:8080. Microphone off.",
                    ))
                }
                AudioEvent::MicUnavailable { .. } => {
                    return Some(Turn::Off("Microphone unavailable."))
                }
                AudioEvent::UtteranceDiscarded { .. } => {
                    return Some(Turn::Draft("Unclear audio. Please repeat.".into()))
                }
                _ => {}
            }
        }
        None
    }
    pub fn shutdown(self) -> bool {
        coordinator().close_voice(self.stamp);
        let ok = close(&self.engine, &self.rx, audio_stamp(self.stamp));
        self.engine.shutdown().is_ok() && ok
    }
}
#[test]
fn incomplete_or_ambiguous_speech_never_auto_submits() {
    for s in ["um", "[music]", "...", "open…", "do it", "เอ่อ", "พิมพ์รหัสผ่าน"]
    {
        assert!(!clear_turn(s))
    }
    assert!(clear_turn("เปิดหน้าต่างใหม่"));
    assert!(clear_turn("read the display"));
}
