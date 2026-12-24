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
