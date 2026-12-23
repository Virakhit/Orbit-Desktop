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
    c.bind(s, target()).unwrap();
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
        width: 2,
        height: 1,
        media_type: "raw".into(),
        bytes: vec![1; 8],
    };
    let mut masked = frame.clone();
    masked.bytes[..4].fill(0);
    let mut bad = masked.clone();
    bad.bytes[4] = 3;
    assert!(validate_preview(&frame, &bad).is_err());
    assert!(c.continuous(s, "model", &frame, &masked, false).is_err());
    let grant = c.continuous(s, "model", &frame, &masked, true).unwrap();
    assert!(c.sample(&grant, s, "model", &frame).unwrap().bytes[..4]
        .iter()
        .all(|b| *b == 0));
    assert!(c.sample(&grant, s, "another", &frame).is_err());
    c.revoke();
    assert!(c.sample(&grant, s, "model", &frame).is_err());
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
