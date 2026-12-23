use super::*;
use crate::authorization::ScreenSharePurpose;
use crate::provider::{ModelId, ModelInfo, ProviderId, ProviderSelection};
use crate::screen::CaptureTarget;

fn ledger_runtime() -> LedgerRuntime {
    Runtime::new(AssistantPorts {
        provider: (),
        screen: (),
        input: ScriptedInput::new(),
        audio: MockMicrophone::new(clip()),
        transcriber: MockTranscriber::new(""),
        overlay: CountingOverlay::new(),
        policy: PermissionLedger::new(),
        guard: AllowGuard::new(),
    })
}

#[test]
fn approval_is_bound_single_use_and_revocable() {
    let mut rt = ledger_runtime();
    let j = rt.submit(request("key")).unwrap();
    rt.start_next().unwrap();
    let ActionReviewOutcome::NeedsConfirmation(a) = rt.review_action(j, press_key()).unwrap()
    else {
        panic!()
    };
    assert_eq!(a.job_id, j);
    assert_eq!(a.target, allow_guard_scope());
    for i in 0..4 {
        let mut bad = a.clone();
        match i {
            0 => bad.job_id = JobId(123),
            1 => bad.target.target_revision += 1,
            2 => bad.revision += 1,
            _ => bad.proposal = ActionProposal(InputAction::TypeText { text: "no".into() }),
        }
        assert!(rt.decide(&bad, true).is_err());
    }
    rt.decide(&a, true).unwrap();
    assert!(rt.decide(&a, true).is_err());
    rt.resume_job(j).unwrap();
    let ActionReviewOutcome::Reviewed(ticket) = rt.review_action(j, press_key()).unwrap() else {
        panic!()
    };
    rt.revoke(&a).unwrap();
    assert_eq!(
        rt.execute_reviewed_action(ticket),
        Ok(ActionOutcome::Denied)
    );
    assert!(rt.input().controller().executed.is_empty());
}

#[test]
fn denied_dialog_does_not_dispatch_or_reopen() {
    let mut rt = ledger_runtime();
    let j = rt.submit(request("key")).unwrap();
    rt.start_next().unwrap();
    rt.perform_action(j, press_key()).unwrap();
    let a = rt.pending_approval().unwrap().clone();
    rt.decide(&a, false).unwrap();
    assert!(rt.decide(&a, true).is_err());
    rt.resume_job(j).unwrap();
    assert_eq!(rt.perform_action(j, press_key()), Ok(ActionOutcome::Denied));
    assert!(rt.input().controller().executed.is_empty());
}

#[test]
fn stop_from_ui_closes_an_issued_ticket_and_cannot_poison_next_run() {
    let token = StopToken::default();
    let mut rt = ledger_runtime();
    let j = rt.submit(request("key")).unwrap();
    rt.start_cancellable(token.clone()).unwrap();
    rt.policy
        .grant_action(j, press_key(), allow_guard_scope())
        .unwrap();
    let ActionReviewOutcome::Reviewed(ticket) = rt.review_action(j, press_key()).unwrap() else {
        panic!()
    };
    token.request_stop();
    assert!(rt.execute_reviewed_action(ticket).is_err());
    assert!(rt.input().controller().executed.is_empty());
    rt.stop(j).unwrap();
    let j2 = rt.submit(request("new")).unwrap();
    rt.start_next().unwrap();
    token.request_stop();
    assert_eq!(
        rt.perform_action(j2, press_key()),
        Ok(ActionOutcome::NeedsConfirmation)
    );
}

#[test]
fn stop_in_blocking_provider_waits_for_return_and_rejects_late_reply() {
    use std::sync::mpsc::*;
    struct Block(Sender<()>, Receiver<()>);
    impl Provider for Block {
        type Error = &'static str;
        fn models(&self) -> Result<Vec<ModelInfo>, Self::Error> {
            Ok(vec![])
        }
        fn complete(&mut self, _: ModelRequest) -> Result<ModelReply, Self::Error> {
            self.0.send(()).unwrap();
            self.1.recv().unwrap();
            Ok(ModelReply {
                text: None,
                proposed_actions: vec![press_key()],
            })
        }
    }
    let (started, wait) = channel();
    let (release, blocked) = channel();
    let token = StopToken::default();
    let stop = token.clone();
    let task = std::thread::spawn(move || {
        let mut rt = Runtime::new(AssistantPorts {
            provider: Block(started, blocked),
            screen: (),
            input: ScriptedInput::new().failing_release(1),
            audio: MockMicrophone::new(clip()),
            transcriber: MockTranscriber::new(""),
            overlay: CountingOverlay::new(),
            policy: PermissionLedger::new(),
            guard: AllowGuard::new(),
        });
        let j = rt.submit(request("test")).unwrap();
        rt.start_cancellable(stop).unwrap();
        let scope = ScreenShareConsentRequest {
            job_id: j,
            target: CaptureTarget::Window(WindowId(1)),
            purpose: ScreenSharePurpose("probe".into()),
            destination: ProviderSelection {
                provider: ProviderId("test".into()),
                model: ModelId("probe".into()),
            },
        };
        let req = ModelRequest {
            job_id: j,
            selection: scope.destination.clone(),
            prompt: "test".into(),
            images: vec![],
        };
        assert!(rt.propose(&scope, req.clone()).is_err());
        rt.consent(&scope, true).unwrap();
        assert!(rt.propose(&scope, req).is_err());
        assert!(rt.shutdown().is_err());
        assert_eq!(rt.job(j).unwrap().status(), JobStatus::Stopping);
        rt.shutdown().unwrap();
        assert_eq!(rt.job(j).unwrap().status(), JobStatus::Stopped);
        assert!(rt.input().controller().executed.is_empty());
    });
    wait.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    token.request_stop();
    assert!(!task.is_finished());
    release.send(()).unwrap();
    task.join().unwrap();
}

#[test]
fn stop_while_waiting_invalidates_the_dialog_and_blocks_resume() {
    let mut rt = ledger_runtime();
    let token = StopToken::default();
    let j = rt.submit(request("key")).unwrap();
    rt.start_cancellable(token.clone()).unwrap();
    rt.perform_action(j, press_key()).unwrap();
    let approval = rt.pending_approval().unwrap().clone();
    token.request_stop();
    assert!(rt.pending_approval().is_none());
    assert!(rt.decide(&approval, true).is_err());
    assert!(rt.resume_job(j).is_err());
    rt.shutdown().unwrap();
    assert!(rt.input().controller().executed.is_empty());
    assert_eq!(rt.job(j).unwrap().status(), JobStatus::Stopped);
}
