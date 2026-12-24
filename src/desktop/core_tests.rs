use super::*;
use orbit_desktop::screen::{DisplayInfo, DisplayScale, Point};

fn target() -> TargetIdentity {
    let rect = Rect {
        x: 0,
        y: 0,
        width: 640,
        height: 480,
    };
    TargetIdentity {
        root: WindowId(1),
        focus: WindowId(2),
        pid: 3,
        born: 4,
        monitor: DisplayId(5),
        rect,
        layout: DisplayTopology::new(vec![DisplayInfo {
            id: DisplayId(5),
            bounds: rect,
            work_area: rect,
            is_primary: true,
            scale: DisplayScale::DEFAULT,
        }])
        .unwrap(),
    }
}
fn setup() -> (SessionCoordinator, Stamp) {
    let c = SessionCoordinator::new();
    let s = c.begin(JobId(1), StopToken::default()).unwrap();
    c.bind(s, target(), Route::Display).unwrap();
    let s = c.observed(s, &target()).unwrap();
    (c, s)
}
fn proposal(stamp: Stamp) -> StepProposal {
    StepProposal {
        stamp,
        target: target(),
        action: Action::Display(InputAction::Click {
            at: Point { x: 12, y: 20 },
            button: MouseButton::Left,
        }),
    }
}
fn approve(c: &SessionCoordinator, s: Stamp) -> Grant {
    let p = proposal(s);
    c.review(&p).unwrap();
    c.approve(&p).unwrap()
}
#[test]
fn hook_token_fences_work_before_takeover_is_published() {
    let (c, s) = setup();
    let grant = approve(&c, s);
    let intent = c.token(s).unwrap();
    let worker = intent.child();
    // The callback sets the shared token before the watcher joins.
    intent.request_stop();
    assert!(worker.cancelled());
    assert!(c.capture(s, &target()).is_err());
    assert!(c
        .dispatch(grant, &proposal(s), &target(), || panic!())
        .is_err());
    assert!(c.verified(s).is_err());
    c.takeover();
    assert!(c.finish(true, false));
    assert_eq!(c.snapshot().1, State::UserTakeover);

    let (c, s) = setup();
    c.review(&proposal(s)).unwrap();
    c.token(s).unwrap().request_stop();
    assert!(c.approve(&proposal(s)).is_err());
}
#[test]
fn reused_handle_and_substituted_action_never_dispatch() {
    let (c, s) = setup();
    let mut reused = target();
    reused.born += 1;
    let g = approve(&c, s);
    assert!(c.dispatch(g, &proposal(s), &reused, || panic!()).is_err());
    let (c, s) = setup();
    let g = approve(&c, s);
    let mut p = proposal(s);
    p.action = Action::Display(InputAction::TypeText { text: "bad".into() });
    assert!(c.dispatch(g, &p, &target(), || panic!()).is_err());
}
#[test]
fn stale_observation_or_epoch_loses_authority() {
    let (c, s) = setup();
    let g = approve(&c, s);
    let fresh = c.observed(s, &target()).unwrap();
    assert!(c.dispatch(g, &proposal(s), &target(), || panic!()).is_err());
    c.pause();
    assert_eq!(c.snapshot().1, State::Paused);
    assert!(c.begin(JobId(2), StopToken::default()).is_err());
    c.finish(true, false);
    let next = c.begin(JobId(1), StopToken::default()).unwrap();
    assert_ne!(fresh.epoch, next.epoch);
    assert!(c.review(&proposal(fresh)).is_err());
}
#[test]
fn cleanup_release_failure_locks_queue_even_after_stop() {
    let (c, s) = setup();
    let g = approve(&c, s);
    c.stop();
    assert!(c.dispatch(g, &proposal(s), &target(), || panic!()).is_err());
    c.finish(false, false);
    assert_eq!(c.snapshot().1, State::Stopping);
    assert!(c.begin(JobId(2), StopToken::default()).is_err());
    assert!(std::iter::from_fn(|| c.poll()).any(|x| matches!(x.event, Event::CleanupResult(false))));
}
#[test]
fn takeover_during_call_preserves_uncertainty_and_prevents_retry() {
    let (c, s) = setup();
    let g = approve(&c, s);
    let result = c.dispatch(g, &proposal(s), &target(), || {
        assert!(c.review(&proposal(s)).is_err());
        c.takeover();
        Ok(())
    });
    assert!(result.is_err());
    assert!(c.uncertain());
    assert_eq!(c.snapshot().1, State::UserTakeover);
    assert!(c.verified(s).is_err());
}
#[test]
fn correction_discards_late_output_and_requires_new_observation() {
    let (c, s) = setup();
    let g = approve(&c, s);
    let old = c.token(s).unwrap();
    c.correct(s, "inspect instead".into()).unwrap();
    assert!(old.cancelled());
    assert!(c.dispatch(g, &proposal(s), &target(), || panic!()).is_err());
    let (fresh, goal) = c.replan().unwrap().unwrap();
    assert_eq!(goal, "inspect instead");
    assert!(fresh.intent > s.intent && fresh.epoch > s.epoch);
    assert!(c.review(&proposal(fresh)).is_err());
    assert!(c
        .publish(s, Lane::Provider, Event::TextDelta("late".into()))
        .is_err());
    assert!(c
        .publish(s, Lane::Asr, Event::FinalTranscript("late".into()))
        .is_err());
}
#[test]
fn partial_and_final_speech_are_never_dispatch_authority() {
    let (c, s) = setup();
    let g = approve(&c, s);
    c.publish(s, Lane::Asr, Event::PartialTranscript("click".into()))
        .unwrap();
    c.publish(s, Lane::Asr, Event::FinalTranscript("do not click".into()))
        .unwrap();
    assert!(c.dispatch(g, &proposal(s), &target(), || panic!()).is_err());
    assert!(c.review(&proposal(s)).is_err());
    assert!(c.publish(s, Lane::Provider, Event::StopRequested).is_err());
}
#[test]
fn restart_drops_pending_grants_and_prior_effects_require_verification() {
    let (c, s) = setup();
    c.dispatch(approve(&c, s), &proposal(s), &target(), || Ok(()))
        .unwrap();
    assert!(c.uncertain());
    assert!(c.review(&proposal(s)).is_err());
    c.verified(s).unwrap();
    assert!(c.review(&proposal(s)).is_err());
    c.finish(true, true);
    assert_eq!(c.snapshot().1, State::Completed);
    let fresh = SessionCoordinator::new();
    assert_eq!(fresh.snapshot(), (None, State::Idle));
    let n = fresh.begin(JobId(1), StopToken::default()).unwrap();
    assert_ne!(s.session, n.session);
    assert!(fresh.review(&proposal(s)).is_err());
}

#[test]
fn concurrent_lanes_full_queue_mute_and_stop() {
    let (c, s) = setup();
    let (ready, rx) = std::sync::mpsc::sync_channel(4);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (lane, cap) in [
            (Lane::Mic, Capability::Microphone),
            (Lane::Asr, Capability::RemoteAudio),
            (Lane::Observation, Capability::LocalCapture),
            (Lane::Provider, Capability::Text),
        ] {
            let tx = ready.clone();
            let permission = c.permit(s, cap, "test", "fixture").unwrap();
            handles.push(
                c.spawn(scope, lane, permission, "fixture", move |token| {
                    tx.send((lane, token.clone())).unwrap();
                    while !token.cancelled() {
                        std::thread::park_timeout(Duration::from_millis(5))
                    }
                    Ok(42)
                })
                .unwrap(),
            );
        }
        let tokens: Vec<_> = (0..4)
            .map(|_| rx.recv_timeout(Duration::from_secs(3)).unwrap())
            .collect();
        let duplicate = c.permit(s, Capability::Text, "test", "fixture").unwrap();
        assert!(c
            .spawn(scope, Lane::Provider, duplicate, "fixture", |_| Ok(()))
            .is_err());
        for _ in 0..CAPACITY {
            let _ = c.publish(s, Lane::Provider, Event::TextDelta("x".into()));
        }
        assert!(c
            .publish(s, Lane::Provider, Event::TextDelta("full".into()))
            .is_err());
        c.mute();
        for (l, t) in tokens {
            assert_eq!(t.cancelled(), matches!(l, Lane::Mic | Lane::Asr))
        }
        c.stop();
        for h in handles {
            assert!(h.join().unwrap().is_err());
        }
    });
    assert!(c.finish(true, false));
    assert_eq!(c.snapshot().1, State::Stopped);
}
#[test]
fn mismatched_destination_revoke_and_consequential_refused() {
    let (c, s) = setup();
    assert!(c
        .permit(s, Capability::Consequential, "send", "destination")
        .is_err());
    let g = c.permit(s, Capability::RemoteAudio, "asr", "a").unwrap();
    assert!(c.admit(g, Lane::Asr, "b").is_err());
    let g = c
        .permit(s, Capability::LocalCapture, "observe", "local")
        .unwrap();
    c.revoke();
    assert!(c.admit(g, Lane::Observation, "local").is_err());
    assert!(c.capture(s, &target()).is_err());
}
#[test]
fn masked_preview_only_and_explicit_continuous_scope() {
    let (c, s) = setup();
    let frame = ScreenFrame {
        width: 640,
        height: 480,
        media_type: "image/bgra".into(),
        bytes: vec![1; 640 * 480 * 4],
    };
    let mut masked = frame.clone();
    masked.bytes[..4].fill(0);
    let mut bad = masked.clone();
    bad.bytes[4] = 3;
    assert!(validate_preview(&frame, &bad).is_err());
    assert!(c.continuous(s, "model", &frame, &masked, false).is_err());
    let grant = c.continuous(s, "model", &frame, &masked, true).unwrap();
    assert!(c
        .sample(&grant, s, "model", &target(), &frame)
        .unwrap()
        .bytes[..4]
        .iter()
        .all(|b| *b == 0));
    assert!(c.sample(&grant, s, "another", &target(), &frame).is_err());
    let mut reused = target();
    reused.born += 1;
    assert!(c.sample(&grant, s, "model", &reused, &frame).is_err());
    let next = c.observed(s, &target()).unwrap();
    assert!(c.sample(&grant, next, "model", &target(), &frame).is_ok());
    assert!(c.sample(&grant, s, "model", &target(), &frame).is_err());
    c.revoke();
    assert!(c.sample(&grant, s, "model", &target(), &frame).is_err());
}

#[test]
fn display_point_and_desktop_wire_target_must_be_bound() {
    let (c, s) = setup();
    let mut p = proposal(s);
    p.action = Action::Display(InputAction::Click {
        at: Point { x: 700, y: 1 },
        button: MouseButton::Left,
    });
    assert!(c.review(&p).is_err());
    p.action = Action::Desktop(Step {
        version: 1,
        job: 1,
        observation: 1,
        target: "other".into(),
        operation: crate::desktop::agent::Op::Type,
        x: 0,
        y: 0,
        end_x: 0,
        end_y: 0,
        text: "test".into(),
        precondition: "current".into(),
        evidence: "exact_text".into(),
    });
    assert!(c.review(&p).is_err());
}
#[test]
fn emergency_parent_closes_pending_response_without_polling() {
    let c = SessionCoordinator::new();
    let parent = StopToken::default();
    let s = c.begin(JobId(8), parent.clone()).unwrap();
    let token = c.token(s).unwrap();
    parent.request_stop();
    assert!(token.cancelled());
    assert!(c.permit(s, Capability::Text, "ask", "local").is_err());
    assert_eq!(c.snapshot().1, State::Stopping);
    assert!(c.finish(true, false));
    assert_eq!(c.snapshot().1, State::Stopped);
}
#[test]
fn failed_worker_cleanup_cannot_be_relabelled_as_success() {
    let (c, s) = setup();
    std::thread::scope(|scope| {
        let g = c
            .permit(s, Capability::Microphone, "listen", "mic")
            .unwrap();
        let h = c
            .spawn(scope, Lane::Mic, g, "mic", |_| -> Fallible<()> {
                panic!("fault")
            })
            .unwrap();
        assert!(h.join().unwrap().is_err());
    });
    assert!(!c.finish(true, true));
    assert_eq!(c.snapshot().1, State::Stopping);
}

#[test]
fn new_observation_cancels_old_pending_transport_and_rejects_late_data() {
    let (c, s) = setup();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let (release, wait) = std::sync::mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        let g = c
            .permit(s, Capability::RemoteImage, "reviewed image", "model")
            .unwrap();
        let h = c
            .spawn(scope, Lane::Provider, g, "model", move |token| {
                tx.send(token.clone()).unwrap();
                wait.recv_timeout(Duration::from_secs(3)).unwrap();
                Ok("late proposal")
            })
            .unwrap();
        let token = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        c.observed(s, &target()).unwrap();
        release.send(()).unwrap();
        assert!(token.cancelled());
        assert!(h.join().unwrap().is_err());
    });
}
#[test]
fn stale_stop_does_not_open_another_dispatch_after_inflight_speech() {
    let (c, s) = setup();
    let token = c.token(s).unwrap();
    let result = c.dispatch(approve(&c, s), &proposal(s), &target(), || {
        c.publish(s, Lane::Asr, Event::PartialTranscript("stop".into()))?;
        assert!(token.cancelled());
        Ok(())
    });
    assert!(result.is_err());
    assert!(c.uncertain());
}
#[test]
fn stop_wins_over_correction_and_pending_approval() {
    let (c, s) = setup();
    let grant = approve(&c, s);
    c.correct(s, "inspect".into()).unwrap();
    c.stop();
    assert!(c.replan().unwrap().is_none());
    assert!(c
        .dispatch(grant, &proposal(s), &target(), || panic!())
        .is_err());
    assert!(c.finish(true, false));
    let t = c.begin(JobId(2), StopToken::default()).unwrap();
    assert_eq!(t.intent, 1);
    assert!(c.capture(t, &target()).is_err());
}
#[test]
fn stale_continuous_grant_cannot_mask_an_unrelated_source() {
    let (c, s) = setup();
    let frame = ScreenFrame {
        width: 2,
        height: 1,
        media_type: "raw".into(),
        bytes: vec![1; 8],
    };
    let mut mask = frame.clone();
    mask.bytes[..4].fill(0);
    assert!(c.continuous(s, "model", &frame, &mask, true).is_err());
}

#[test]
fn read_only_scope_cannot_be_promoted_by_a_valid_proposal() {
    let c = SessionCoordinator::new();
    let s = c.begin(JobId(3), StopToken::default()).unwrap();
    c.bind(s, target(), Route::Observe).unwrap();
    let s = c.observed(s, &target()).unwrap();
    assert!(c.review(&proposal(s)).is_err());
    let p = StepProposal {
        stamp: s,
        target: target(),
        action: Action::Desktop(Step {
            version: 1,
            job: 3,
            observation: 1,
            target: "window-3-1".into(),
            operation: crate::desktop::agent::Op::Type,
            x: 0,
            y: 0,
            end_x: 0,
            end_y: 0,
            text: "test".into(),
            precondition: "current".into(),
            evidence: "exact_text".into(),
        }),
    };
    assert!(c.review(&p).is_err());
}
#[test]
fn unsolicited_publication_cannot_clear_grants_or_forge_a_proposal() {
    let (c, s) = setup();
    let g = approve(&c, s);
    assert!(c
        .publish(s, Lane::Provider, Event::ProposalReady(proposal(s)))
        .is_err());
    assert!(c
        .publish(s, Lane::Provider, Event::CleanupResult(true))
        .is_err());
    c.dispatch(g, &proposal(s), &target(), || Ok(())).unwrap();
    c.verified(s).unwrap();
    assert!(c.finish(true, true));
}
#[test]
fn worker_errors_do_not_confirm_microphone_release() {
    let (c, s) = setup();
    std::thread::scope(|scope| {
        let g = c
            .permit(s, Capability::Microphone, "listen", "mic")
            .unwrap();
        let h = c
            .spawn(scope, Lane::Mic, g, "mic", |_| -> Fallible<()> {
                Err("release unconfirmed")
            })
            .unwrap();
        assert!(h.join().unwrap().is_err());
    });
    assert!(!c.finish(true, false));
    assert_eq!(c.snapshot().1, State::Stopping);
}

#[test]
fn desktop_edit_is_one_shot_and_correction_keeps_verified_history() {
    let c = SessionCoordinator::new();
    let s = c.begin(JobId(7), StopToken::default()).unwrap();
    c.record_goal(s, "click Details then type: test").unwrap();
    c.bind(s, target(), Route::Desktop(Mode::Navigate)).unwrap();
    let s = c.observed(s, &target()).unwrap();
    assert!(c.review(&proposal(s)).is_err());
    let step = Step {
        version: 1,
        job: 7,
        observation: 1,
        target: "window-7-1".into(),
        operation: crate::desktop::agent::Op::Type,
        x: 0,
        y: 0,
        end_x: 0,
        end_y: 0,
        text: "ทดสอบ".into(),
        precondition: "current".into(),
        evidence: "exact_text".into(),
    };
    let mut p = StepProposal {
        stamp: s,
        target: target(),
        action: Action::Desktop(step.clone()),
    };
    if let Action::Desktop(wrong) = &mut p.action {
        wrong.target = "window-7-2".into();
    }
    assert!(c.review(&p).is_err());
    p.action = Action::Desktop(step);
    c.review(&p).unwrap();
    let g = c.approve(&p).unwrap();
    assert!(c.approve(&p).is_err());
    let mut editor = String::new();
    c.dispatch(g, &p, &target(), || {
        editor.push_str("ทดสอบ");
        Ok(())
    })
    .unwrap();
    assert_eq!(editor, "ทดสอบ");
    c.verified(s).unwrap();
    assert!(c.review(&p).is_err());
    c.correct(s, "inspect now".into()).unwrap();
    let (next, _) = c.replan().unwrap().unwrap();
    assert!(c.prior_effects().contains("verified UI steps: 1"));
    assert!(c.capture(next, &target()).is_err());
    assert!(c.review(&p).is_err());
}
#[test]
fn expiry_and_timeout_cannot_replay_a_one_shot_grant() {
    let (c, s) = setup();
    let mut g = approve(&c, s);
    g.issued -= Duration::from_secs(31);
    assert!(c.dispatch(g, &proposal(s), &target(), || panic!()).is_err());
    c.lock().active.as_mut().unwrap().started -= TIMEOUT;
    assert!(c.capture(s, &target()).is_err());
    assert!(c
        .permit(s, Capability::Microphone, "test", "local")
        .is_err());
}
#[test]
fn stalled_worker_locks_switch_until_owner_confirms_join_and_cleanup() {
    let (c, s) = setup();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let (release, wait) = std::sync::mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        let g = c.permit(s, Capability::Text, "ask", "provider").unwrap();
        let h = c
            .spawn(scope, Lane::Provider, g, "provider", move |_| {
                tx.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(3)).unwrap();
                Ok("cancelled response")
            })
            .unwrap();
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        c.stop();
        assert_eq!(c.snapshot().1, State::Stopping);
        assert!(c.begin(JobId(2), StopToken::default()).is_err());
        assert!(c.prior_effects().contains("may have reached"));
        release.send(()).unwrap();
        assert!(h.join().unwrap().is_err());
    });
    assert!(c.finish(true, false));
    let next = c.begin(JobId(2), StopToken::default()).unwrap();
    assert_ne!(s.epoch, next.epoch);
    assert!(c.prior_effects().is_empty());
    assert!(c.review(&proposal(s)).is_err());
}

#[test]
fn stop_during_prompt_discards_late_approval_and_wipes_pending_events() {
    let (c, s) = setup();
    let result = c.request(s, Capability::RemoteImage, || {
        assert_eq!(c.snapshot().1, State::Approval);
        assert!(std::iter::from_fn(|| c.poll())
            .any(|e| matches!(e.event, Event::ApprovalNeeded(Capability::RemoteImage))));
        c.stop();
        Ok(true)
    });
    assert!(result.is_err());
    assert!(c.finish(true, false));
    assert!(std::iter::from_fn(|| c.poll()).all(|e| !matches!(e.event, Event::ApprovalNeeded(_))));
}

#[test]
fn probes_are_bound_to_credential_revision_mode_and_active_job() {
    let (c, s) = setup();
    let choice = crate::desktop::services::Choice::default();
    let k = choice.readiness_key("fixture", s.session.0);
    assert!(c.gate(s, &k, Mode::Answer).is_err());
    c.record_probe(s, &k, Mode::TextProbe).unwrap();
    assert_eq!(c.gate(s, &k, Mode::Answer), Ok(false));
    assert!(c.gate(s, &k, Mode::Inspect).is_err());
    c.record_probe(s, &k, Mode::VisualProbe).unwrap();
    assert_eq!(c.gate(s, &k, Mode::Navigate), Ok(false));
    let mut changed = k.clone();
    changed.credential_revision += 1;
    assert!(c.gate(s, &changed, Mode::Answer).is_err());
    c.stop();
    assert!(c.record_probe(s, &changed, Mode::TextProbe).is_err());
    assert!(c.gate(s, &k, Mode::Answer).is_err());
}
#[test]
fn native_evidence_and_audio_cleanup_are_not_interchangeable() {
    use orbit_desktop::{
        audio::live::{CleanupCause, CleanupResult},
        input::DispatchReport,
        screen::ObservationRevision,
    };
    let (_, s) = setup();
    let rev = ObservationRevision(s.observation);
    assert!(!crate::desktop::core_native::confirmed(
        s,
        DispatchReport::delivered(rev)
    ));
    assert!(!crate::desktop::core_native::confirmed(
        s,
        DispatchReport::confirmed(ObservationRevision(99))
    ));
    assert!(crate::desktop::core_native::confirmed(
        s,
        DispatchReport::confirmed(rev)
    ));
    let mut result = CleanupResult {
        cause: CleanupCause::UtteranceEnd,
        confirmed: true,
        microphone: true,
        playback: true,
        transcription: true,
    };
    assert!(!crate::desktop::core_audio::released(&result));
    result.cause = CleanupCause::SessionClosed;
    assert!(crate::desktop::core_audio::released(&result));
    result.transcription = false;
    assert!(!crate::desktop::core_audio::released(&result));
}

#[test]
fn correction_replaces_prompt_channel_and_rejects_late_approval() {
    use crate::desktop::worker::Message;
    let (c, s) = setup();
    let grant = approve(&c, s);
    let (tx, rx) = std::sync::mpsc::channel();
    c.correct_ui(s, "review only".into(), tx).unwrap();
    assert!(c
        .dispatch(grant, &proposal(s), &target(), || panic!())
        .is_err());
    let (fresh, _) = c.replan().unwrap().unwrap();
    assert!(c.take_sender(s).is_none());
    c.take_sender(fresh)
        .unwrap()
        .send(Message::Status("new".into()))
        .unwrap();
    assert!(matches!(rx.try_recv(), Ok(Message::Status(msg)) if msg=="new"));
    assert!(c.take_sender(fresh).is_none());
    assert!(c.replan().unwrap().is_none());
    assert!(c.correct(fresh, "too late".into()).is_err());
}

#[test]
fn session_reset_cannot_unlock_cleanup_or_reuse_an_epoch() {
    let (c, s) = setup();
    assert!(c.new_session().is_err());
    assert!(c.finish(true, true));
    c.new_session().unwrap();
    assert!(c.poll().is_none());
    let fresh = c.begin(s.job, StopToken::default()).unwrap();
    assert_ne!(s.session, fresh.session);
    assert_ne!(s.epoch, fresh.epoch);
    assert!(!c.finish(false, false));
    assert!(c.new_session().is_err());
}

#[test]
fn ui_projection_drops_proposal_payload_and_preserves_received_revision() {
    use crate::desktop::{core_ui, ui::presentation as panel};
    let (c, s) = setup();
    let mut p = proposal(s);
    p.action = Action::Display(InputAction::TypeText {
        text: "private".into(),
    });
    c.lock().emit(Event::ProposalReady(p));
    let mut found = false;
    while let Some((current, received, event)) = core_ui::poll_from(&c) {
        if let panel::Event::ProposalReady(label) = event {
            assert!(!label.contains("private"));
            assert_eq!(received.epoch, s.epoch);
            assert_eq!(current, received);
            found = true;
        }
    }
    assert!(found);
    c.observed(s, &target()).unwrap();
    c.lock().events.push_front(Envelope {
        stamp: s,
        event: Event::TextDelta("old".into()),
    });
    let (current, received, _) = core_ui::poll_from(&c).unwrap();
    assert_ne!(current.observation, received.observation);
    assert_eq!(received.observation, s.observation);
}

#[test]
fn stream_selection_requires_exact_success_and_expires_on_retest() {
    let (c, s) = setup();
    let choice = crate::desktop::services::Choice::default();
    let key = provider::key(&choice, s);
    c.record_probe(s, &key, Mode::TextProbe).unwrap();
    assert_eq!(c.gate(s, &key, Mode::Answer), Ok(false));
    c.record_probe(s, &key, Mode::StreamProbe).unwrap();
    assert_eq!(c.gate(s, &key, Mode::Answer), Ok(true));
    assert!(c.streaming(&choice));
    let mut other = choice.clone();
    other.model.push('x');
    assert!(!c.streaming(&other));
    c.reset_stream();
    assert_eq!(c.gate(s, &key, Mode::Answer), Ok(false));
    assert!(!c.streaming(&choice));
}
#[test]
fn provider_bursts_coalesce_only_inside_current_text_revision() {
    let (c, s) = setup();
    while c.poll().is_some() {}
    for _ in 0..256 {
        c.delta(s, "ab").unwrap();
    }
    assert_eq!(c.poll().unwrap().event, Event::TextDelta("ab".repeat(256)));
    assert!(c.poll().is_none());
    c.stop();
    assert!(c.delta(s, "old").is_err());
}
#[test]
fn successful_final_transcript_waits_for_review_without_completing_a_task() {
    let (c, s) = setup();
    c.publish(s, Lane::Asr, Event::FinalTranscript("draft".into()))
        .unwrap();
    assert!(c.finish(true, true));
    assert_eq!(c.snapshot(), (None, State::Waiting));
}

#[test]
fn full_permission_is_session_local_and_never_authorizes_egress() {
    use crate::desktop::control::Window;
    let c = SessionCoordinator::new();
    assert!(!c.full());
    assert!(c.select_windows(vec![], true).is_err());
    let t = target();
    c.select_windows(vec![Window::fixture(&t)], true).unwrap();
    let s = c.begin(JobId(9), StopToken::default()).unwrap();
    assert!(c.covered(s, &t, Capability::LocalCapture).unwrap());
    c.record_goal(s, "click Details then type: test").unwrap();
    c.bind(s, t.clone(), Route::Desktop(Mode::Navigate))
        .unwrap();
    assert!(c.covered(s, &t, Capability::Control).unwrap());
    for cap in [
        Capability::RemoteImage,
        Capability::Text,
        Capability::Microphone,
        Capability::RemoteAudio,
        Capability::Consequential,
    ] {
        assert!(!c.covered(s, &t, cap).unwrap());
    }
    let mut other = t.clone();
    other.born += 1;
    assert!(c.covered(s, &other, Capability::Control).is_err());
    assert!(c.finish(true, true));
    assert!(c.full());
    c.new_session().unwrap();
    assert!(!c.full() && c.windows().is_empty());
}
#[test]
fn switch_requires_exact_destination_and_new_observation() {
    use crate::desktop::{agent::Op, control::Window};
    let c = SessionCoordinator::new();
    let t = target();
    let mut next = t.clone();
    next.pid += 1;
    next.born += 1;
    next.root = WindowId(55);
    next.focus = WindowId(56);
    c.select_windows(vec![Window::fixture(&t), Window::fixture(&next)], true)
        .unwrap();
    let s = c.begin(JobId(8), StopToken::default()).unwrap();
    c.record_goal(s, "click Details then type: test").unwrap();
    c.bind(s, t.clone(), Route::Desktop(Mode::Navigate))
        .unwrap();
    let s = c.observed(s, &t).unwrap();
    let p = StepProposal {
        stamp: s,
        target: t.clone(),
        action: Action::Desktop(Step {
            version: 1,
            job: 8,
            observation: 1,
            target: "window-8-1".into(),
            operation: Op::Switch,
            x: 1,
            y: 0,
            end_x: 0,
            end_y: 0,
            text: String::new(),
            precondition: "current".into(),
            evidence: "changed".into(),
        }),
    };
    assert!(c.switch_target(s, 2).is_err());
    c.review(&p).unwrap();
    c.dispatch(c.approve(&p).unwrap(), &p, &t, || Ok(()))
        .unwrap();
    assert!(c.verified(s).is_err());
    let mut wrong = next.clone();
    wrong.focus = WindowId(888);
    assert!(c.switched(s, &wrong).is_err());
    assert!(c.uncertain());
    c.switched(s, &next).unwrap();
    assert!(c.review(&p).is_err());
    assert!(c.capture(s, &next).is_err());
    let s = c.observed(c.current().unwrap(), &next).unwrap();
    assert!(c.covered(s, &next, Capability::Control).unwrap());
    let token = c.token(s).unwrap();
    c.revoke();
    assert!(token.cancelled() && !c.full());
    assert!(c.capture(s, &next).is_err() && c.covered(s, &next, Capability::Control).is_err());
}

#[test]
fn transfer_readback_requires_current_grant_and_provider() {
    let c = SessionCoordinator::new();
    c.grant_desktop().unwrap();
    let t = target();
    let s = c.begin(JobId(1), StopToken::default()).unwrap();
    c.record_goal(s, "click Details then type: test").unwrap();
    c.bind(s, t.clone(), Route::Desktop(Mode::Navigate))
        .unwrap();
    let s = c.observed(s, &t).unwrap();
    let f = ScreenFrame {
        width: 640,
        height: 480,
        media_type: "image/bgra".into(),
        bytes: vec![3; 640 * 480 * 4],
    };
    let g = c.desktop_sharing(s, "provider", &f, &f).unwrap();
    let token = c.check_sample(&g, s, "provider", &t).unwrap();
    assert!(c.check_sample(&g, s, "different", &t).is_err());
    c.revoke();
    assert!(token.cancelled());
    assert!(c.check_sample(&g, s, "provider", &t).is_err());
    assert!(c.covered(s, &t, Capability::Control).is_err());
}
#[test]
fn desktop_scope_follows_a_verified_fifth_successor_not_an_unsolicited_focus_change() {
    use crate::desktop::{agent::Op, control::Window};
    let c = SessionCoordinator::new();
    c.grant_desktop().unwrap();
    let t = target();
    let s = c.begin(JobId(88), StopToken::default()).unwrap();
    assert!(c.covered(s, &t, Capability::LocalCapture).unwrap());
    c.record_goal(s, "click Details then type: test").unwrap();
    c.bind(s, t.clone(), Route::Desktop(Mode::Navigate))
        .unwrap();
    let s = c.observed(s, &t).unwrap();
    let frame = ScreenFrame {
        width: 640,
        height: 480,
        media_type: "image/bgra".into(),
        bytes: vec![120; 640 * 480 * 4],
    };
    let mut sharing = c.desktop_sharing(s, "endpoint", &frame, &frame).unwrap();
    let mut local = c.continuous(s, "endpoint", &frame, &frame, true).unwrap();
    let mut masked = frame.clone();
    masked.bytes[0..4].fill(0);
    assert!(c.desktop_sharing(s, "endpoint", &frame, &masked).is_err());
    let mut slots = vec![Window::fixture(&t)];
    let mut other = t.clone();
    for n in 1..=9 {
        other.pid += 1;
        other.born += 1;
        other.root = WindowId(90 + n);
        other.focus = WindowId(90 + n);
        slots.push(Window::fixture(&other));
    }
    c.catalog_windows(s, &t, slots).unwrap();
    assert!(c.covered(s, &other, Capability::Control).is_err());
    assert!(!c.covered(s, &t, Capability::Consequential).unwrap());
    assert!(c.switch_target(s, 9).is_ok());
    assert!(c.switch_target(s, 10).is_err());
    let p = StepProposal {
        stamp: s,
        target: t.clone(),
        action: Action::Desktop(Step {
            version: 1,
            job: 88,
            observation: 1,
            target: "window-88-1".into(),
            operation: Op::Switch,
            x: 9,
            y: 0,
            end_x: 0,
            end_y: 0,
            text: String::new(),
            precondition: "current".into(),
            evidence: "changed".into(),
        }),
    };
    c.review(&p).unwrap();
    assert!(c.catalog_windows(s, &t, vec![Window::fixture(&t)]).is_err());
    c.dispatch(c.approve(&p).unwrap(), &p, &t, || Ok(()))
        .unwrap();
    let mut swapped = other.clone();
    swapped.born += 1;
    assert!(c.switched(s, &swapped).is_err());
    other.focus = WindowId(121);
    c.switched(s, &other).unwrap();
    assert!(!c.follow_switch(&mut local, &t, &other).unwrap());
    assert!(c.follow_switch(&mut sharing, &t, &other).unwrap());
    let new = c.observed(c.current().unwrap(), &other).unwrap();
    assert!(c.sample(&sharing, new, "other", &other, &frame).is_err());
    assert!(c.sample(&local, new, "endpoint", &other, &frame).is_err());
    assert!(c.sample(&sharing, new, "endpoint", &other, &frame).is_ok());
    c.takeover();
    assert!(!c.desktop_wide() && !c.full() && c.windows().is_empty());
    assert!(c.sample(&sharing, new, "endpoint", &other, &frame).is_err());
}
#[test]
fn continuous_voice_interrupts_old_proposal_and_cannot_resume_after_stop() {
    let c = SessionCoordinator::new();
    let s = c.begin(JobId(10), StopToken::default()).unwrap();
    let voice = c.voice_session(s).unwrap();
    assert!(c.finish(true, true));
    let job = c.begin(JobId(11), StopToken::default()).unwrap();
    c.bind(job, target(), Route::Display).unwrap();
    let job = c.observed(job, &target()).unwrap();
    let g = approve(&c, job);
    c.interrupt_voice_turn(s);
    assert!(c
        .dispatch(g, &proposal(job), &target(), || panic!())
        .is_err());
    assert!(!voice.cancelled());
    c.stop();
    assert!(voice.cancelled());
    assert!(c.finish(true, false));
    c.new_session().unwrap();
    let next = c.begin(JobId(12), StopToken::default()).unwrap();
    c.interrupt_voice_turn(s);
    assert_eq!(c.current().unwrap(), next);
}

#[test]
#[ignore = "Loopback-only independent frame receiver, synthetic windows"]
fn three_frames_one_grant_then_revoke() {
    use crate::desktop::agent::Scope;
    use crate::desktop::{agent::Op, control::Window, services};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::{
        io::{BufRead, BufReader, Cursor, Read, Write},
        net::TcpListener,
    };
    let c = SessionCoordinator::new();
    c.grant_desktop().unwrap();
    let mut active = target();
    let mut s = c.begin(JobId(98), StopToken::default()).unwrap();
    c.record_goal(s, "click Details then type: test").unwrap();
    c.bind(s, active.clone(), Route::Desktop(Mode::Navigate))
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let mut sharing = None;
    let mut signals = Vec::new();
    for i in 1..=3u8 {
        s = c.observed(s, &active).unwrap();
        let frame = ScreenFrame {
            width: 640,
            height: 480,
            media_type: "image/bgra".into(),
            bytes: vec![i; 640 * 480 * 4],
        };
        if i == 1 {
            sharing = Some(c.desktop_sharing(s, &url, &frame, &frame).unwrap());
        }
        let grant = sharing.as_mut().unwrap();
        let approved = c.sample(grant, s, &url, &active, &frame).unwrap();
        let png = crate::desktop::model::encode(&approved).unwrap();
        let observation = Scope {
            job: 98,
            revision: s.observation as _,
            width: 640,
            height: 480,
            target: format!("window-98-{}", active.root.0),
            mode: Mode::Navigate,
        };
        let body = services::payload(
            &services::Choice {
                model: "gpt-6.1-terra".into(),
                ..Default::default()
            },
            "Synthetic fixture",
            Some(&STANDARD.encode(&png.bytes)),
            Some(observation.schema()),
        )
        .unwrap();
        let mut next = active.clone();
        next.root.0 += 10;
        next.focus.0 += 10;
        next.pid += 1;
        next.born += 1;
        // Each subsequent target is first discovered on its own iteration.
        c.catalog_windows(
            s,
            &active,
            vec![Window::fixture(&active), Window::fixture(&next)],
        )
        .unwrap();
        let proposal = StepProposal {
            stamp: s,
            target: active.clone(),
            action: Action::Desktop(Step {
                version: 1,
                job: 98,
                observation: s.observation as _,
                target: format!("window-98-{}", active.root.0),
                operation: Op::Switch,
                x: 1,
                y: 0,
                end_x: 0,
                end_y: 0,
                text: String::new(),
                precondition: "current".into(),
                evidence: "changed".into(),
            }),
        };
        let g = c
            .permit(s, Capability::RemoteImage, "synthetic PNG", &url)
            .unwrap();
        std::thread::scope(|scope| {
            let h = c
                .spawn(scope, Lane::Provider, g, &url, |token| {
                    services::request(token, |client| {
                        c.capture(s, &active)?;
                        Ok(client
                            .post(&url)
                            .header("Content-Type", "application/json")
                            .body(serde_json::to_vec(&body).unwrap()))
                    })
                })
                .unwrap();
            let (conn, _) = listener.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut reader = BufReader::new(conn);
            let mut len = 0;
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(size) = line.to_lowercase().strip_prefix("content-length: ") {
                    len = size.trim().parse::<usize>().unwrap();
                }
            }
            assert!((1..1_000_000).contains(&len));
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes).unwrap();
            let request: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(request["service_tier"], "default");
            assert_eq!(request["input"].as_array().unwrap().len(), 1);
            let content = request["input"][0]["content"].as_array().unwrap();
            assert_eq!(content.len(), 2);
            assert_eq!(content[1]["type"], "input_image");
            let image = content[1]["image_url"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap();
            let mut decoder = png::Decoder::new(Cursor::new(STANDARD.decode(image).unwrap()))
                .read_info()
                .unwrap();
            let mut pixels = vec![0; decoder.output_buffer_size().unwrap()];
            decoder.next_frame(&mut pixels).unwrap();
            assert!(pixels.iter().all(|p| *p == i));
            signals.push(i);
            if i == 3 {
                c.revoke();
                assert!(c.capture(s, &active).is_err());
                assert!(c.sample(grant, s, &url, &active, &frame).is_err());
                assert!(c
                    .permit(s, Capability::RemoteImage, "post revoke", &url)
                    .is_err());
                assert!(c.review(&proposal).is_err());
            }
            let _ = reader
                .get_mut()
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
            assert_eq!(h.join().unwrap().is_ok(), i != 3);
        });
        if i < 3 {
            c.review(&proposal).unwrap();
            c.dispatch(c.approve(&proposal).unwrap(), &proposal, &active, || Ok(()))
                .unwrap();
            c.switched(s, &next).unwrap();
            assert!(c.follow_switch(grant, &active, &next).unwrap());
            active = next;
            s = c.current().unwrap();
        }
    }
    assert_eq!(signals, [1, 2, 3]);
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert!(c.finish(true, false));
    eprintln!(
        "One grant, decoded PNG sentinels {signals:?}, no post-revoke admission or late result."
    );
}

fn synthetic_edit(s: Stamp) -> StepProposal {
    StepProposal {
        stamp: s,
        target: target(),
        action: Action::Desktop(Step {
            version: 1,
            job: s.job.0,
            observation: s.observation as u32,
            target: format!("window-{}-1", s.job.0),
            operation: crate::desktop::agent::Op::Type,
            x: 0,
            y: 0,
            end_x: 0,
            end_y: 0,
            text: "test".into(),
            precondition: "current".into(),
            evidence: "exact_text".into(),
        }),
    }
}

#[test]
fn planner_ceiling_before_bind_with_full_permission() {
    use crate::desktop::{command, session::planned_mode};
    for goal in [
        "Summarize this window",
        "Summarize this window?",
        "Write a summary of this window",
        "click \"Details\"?",
        "click Details if available",
        "เปิดหน้าต่างนี้ได้ไหม",
        "สรุปหน้านี้",
        "สรุปหน้านี้?",
        "How do I open Settings",
        "Explain the result",
        "point to Details",
        "ช่วยชี้ปุ่ม",
        "can I click this",
        "maybe open Settings",
        "don't click this",
        "อย่าคลิก",
        "click or scroll",
        "do it",
    ] {
        let c = SessionCoordinator::new();
        c.grant_desktop().unwrap();
        let s = c.begin(JobId(3), StopToken::default()).unwrap();
        c.record_goal(s, goal).unwrap();
        let mut editor = String::new();
        let mut dispatched = 0;
        let plan = Step {
            version: 1,
            job: 3,
            observation: 0,
            target: "intent".into(),
            operation: crate::desktop::agent::Op::Plan,
            x: 0,
            y: 0,
            end_x: 0,
            end_y: 0,
            text: "navigate".into(),
            precondition: "current".into(),
            evidence: "answer".into(),
        };
        Scope {
            job: 3,
            revision: 0,
            target: "intent".into(),
            width: 0,
            height: 0,
            mode: Mode::Answer,
        }
        .validate(&plan)
        .unwrap();
        let result = planned_mode(goal, &plan.text).and_then(|mode| {
            c.bind(s, target(), Route::Desktop(mode))?;
            let p = synthetic_edit(c.observed(s, &target())?);
            c.review(&p)?;
            let grant = c.approve(&p)?;
            c.dispatch(grant, &p, &target(), || {
                dispatched += 1;
                editor.push_str("test");
                Ok(())
            })
        });
        assert_eq!(
            (dispatched, editor.as_str()),
            (0, ""),
            "{goal} {:?}",
            command::route(goal)
        );
        assert!(result.is_err(), "{goal}");
        assert!(planned_mode(goal, &plan.text).is_err());
        assert!(c.bind(s, target(), Route::Desktop(Mode::Navigate)).is_err());
    }
}

#[test]
fn planner_ceiling_correction_and_forged_bind() {
    use crate::desktop::session::planned_mode;
    for goal in [
        "open Settings and click Display",
        "ช่วยเปิด Notepad แล้วพิมพ์ Hello",
        "Click Details then fill Title",
        "ลากจากซ้ายไปขวา",
        "Please select the first visible item",
    ] {
        let c = SessionCoordinator::new();
        c.grant_desktop().unwrap();
        let s = c.begin(JobId(3), StopToken::default()).unwrap();
        assert!(c.bind(s, target(), Route::Desktop(Mode::Navigate)).is_err());
        c.record_goal(s, goal).unwrap();
        let m = planned_mode(goal, "navigate").unwrap();
        c.bind(s, target(), Route::Desktop(m)).unwrap();
        assert!(c.covered(s, &target(), Capability::Control).unwrap());
        let s = c.observed(s, &target()).unwrap();
        let p = synthetic_edit(s);
        c.review(&p).unwrap();
        let grant = c.approve(&p).unwrap();
        c.correct(s, "อ่านหน้าต่างนี้".into()).unwrap();
        let (next, _) = c.replan().unwrap().unwrap();
        assert!(c
            .dispatch(grant, &p, &target(), || panic!("stale input"))
            .is_err());
        assert!(c.record_goal(next, goal).is_err());
        assert!(c
            .bind(next, target(), Route::Desktop(Mode::Navigate))
            .is_err());
        c.bind(next, target(), Route::Desktop(Mode::Inspect))
            .unwrap();
        assert!(!c.covered(next, &target(), Capability::Control).unwrap());
        let new = synthetic_edit(c.observed(next, &target()).unwrap());
        assert!(c.review(&new).is_err());
        assert!(c.approve(&new).is_err());
    }
}
