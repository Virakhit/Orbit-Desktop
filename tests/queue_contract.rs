//! Offline queue, cancellation, shutdown-admission, and replay contract checks.
//!
//! `REQUIREMENTS.md` describes a one-at-a-time job queue, cancellation of
//! queued work, shutdown behavior, and an empty queue with no automatic resume
//! after restart. The current public `Runtime` API exposes FIFO `submit` /
//! `start_next`, queued `stop`, `shutdown`, and in-memory job snapshots. It has
//! no queue reordering, close-confirmation UI, persistence, recovery loader,
//! background scheduler, or crash/restart observation API.
//!
//! These tests are deliberately limited to behavior accessible through the
//! public in-process API. Every adapter is a deterministic in-memory mock with
//! no OS, device, screen, provider, filesystem, or network access. In
//! particular, constructing a fresh `Runtime` is only an in-process mock
//! characterization; it is not evidence of crash recovery, Windows behavior,
//! or durable queue storage.

use std::cell::RefCell;
use std::convert::Infallible;
use std::fmt;
use std::rc::Rc;

use orbit_desktop::audio::{
    AudioClip, MicrophoneCapture, SpeechState, SpeechTranscriber, Transcription,
};
use orbit_desktop::authorization::{
    ActionReview, ActionTargetScope, AuthorizationError, PermissionLedger, PermissionPolicy,
    PolicyDecision, ScreenShareRequest,
};
use orbit_desktop::input::{
    ActionProposal, HeldInput, InputAction, InputController, InputError, InputHaltReason,
    InputState, KeyName, MouseButton,
};
use orbit_desktop::job::{CommandSource, JobId, JobStatus, UserRequest};
use orbit_desktop::overlay::{Annotation, Overlay, OverlayCue, OverlayId};
use orbit_desktop::runtime::{
    ActionCheckpoint, ActionError, ActionEvidence, ActionGuard, ActionObservation, ActionOutcome,
    ActionTarget, AssistantPorts, CleanupErrors, EndJobPermissions, FocusObservation, Runtime,
    RuntimeError,
};
use orbit_desktop::screen::{DisplayId, Point, WindowId};

fn test_scope() -> ActionTargetScope {
    ActionTargetScope {
        window: WindowId(7),
        display: DisplayId(3),
        topology_revision: 1,
        target_revision: 1,
    }
}

/// Ordered observations recorded by the mock adapters and policy wrapper.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    GuardObserve {
        checkpoint: ActionCheckpoint,
        job_id: JobId,
    },
    ReviewAction {
        job_id: JobId,
        action: ActionProposal,
        decision: PolicyDecision,
    },
    ReviewScreenShare {
        job_id: JobId,
        decision: PolicyDecision,
    },
    EndJob(JobId),
    Execute(InputAction),
    ReleaseAll {
        held_before: Vec<HeldInput>,
        succeeded: bool,
    },
    MicrophoneStart,
    MicrophoneStop,
    MicrophoneCancel,
    OverlayShow,
    OverlayRemove,
    OverlayClear,
    Transcribe,
}

type CallLog = Rc<RefCell<Vec<Call>>>;

fn record(log: &CallLog, call: Call) {
    log.borrow_mut().push(call);
}

/// Scripted failure used only by these in-memory mocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MockError {
    InputRelease,
}

impl fmt::Display for MockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("scripted input release failure")
    }
}

impl std::error::Error for MockError {}

struct RecordingInput {
    log: CallLog,
    held: Vec<HeldInput>,
    executed: Vec<InputAction>,
    release_failures_remaining: usize,
}

impl RecordingInput {
    fn new(log: CallLog) -> Self {
        Self {
            log,
            held: Vec::new(),
            executed: Vec::new(),
            release_failures_remaining: 0,
        }
    }

    fn with_held(mut self, held: &[HeldInput]) -> Self {
        self.held = held.to_vec();
        self
    }

    fn failing_release(mut self, failures: usize) -> Self {
        self.release_failures_remaining = failures;
        self
    }
}

impl InputController for RecordingInput {
    type Error = MockError;

    fn execute(&mut self, action: &InputAction) -> Result<(), Self::Error> {
        self.executed.push(action.clone());
        record(&self.log, Call::Execute(action.clone()));
        Ok(())
    }

    fn release_all(&mut self) -> Result<(), Self::Error> {
        let held_before = self.held.clone();
        if self.release_failures_remaining > 0 {
            self.release_failures_remaining -= 1;
            record(
                &self.log,
                Call::ReleaseAll {
                    held_before,
                    succeeded: false,
                },
            );
            Err(MockError::InputRelease)
        } else {
            self.held.clear();
            record(
                &self.log,
                Call::ReleaseAll {
                    held_before,
                    succeeded: true,
                },
            );
            Ok(())
        }
    }
}

struct RecordingMicrophone {
    log: CallLog,
    capturing: bool,
}

impl RecordingMicrophone {
    fn new(log: CallLog) -> Self {
        Self {
            log,
            capturing: false,
        }
    }
}

impl MicrophoneCapture for RecordingMicrophone {
    type Error = MockError;

    fn start(&mut self) -> Result<(), Self::Error> {
        self.capturing = true;
        record(&self.log, Call::MicrophoneStart);
        Ok(())
    }

    fn stop(&mut self) -> Result<AudioClip, Self::Error> {
        self.capturing = false;
        record(&self.log, Call::MicrophoneStop);
        Ok(sample_clip())
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        self.capturing = false;
        record(&self.log, Call::MicrophoneCancel);
        Ok(())
    }
}

fn sample_clip() -> AudioClip {
    AudioClip {
        sample_rate_hz: 16_000,
        channels: 1,
        samples: vec![0.25, -0.25],
    }
}

struct RecordingTranscriber {
    log: CallLog,
}

impl RecordingTranscriber {
    fn new(log: CallLog) -> Self {
        Self { log }
    }
}

impl SpeechTranscriber for RecordingTranscriber {
    type Error = MockError;

    fn transcribe(&mut self, _clip: &AudioClip) -> Result<Transcription, Self::Error> {
        record(&self.log, Call::Transcribe);
        Ok(Transcription {
            text: "unused mock transcription".to_owned(),
        })
    }
}

#[derive(Clone)]
struct RecordingOverlay {
    log: CallLog,
    cues: Rc<RefCell<Vec<OverlayCue>>>,
}

impl RecordingOverlay {
    fn new(log: CallLog) -> Self {
        Self {
            log,
            cues: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn seed(&self, cue: &OverlayCue) {
        self.cues.borrow_mut().push(cue.clone());
    }

    fn len(&self) -> usize {
        self.cues.borrow().len()
    }

    fn is_empty(&self) -> bool {
        self.cues.borrow().is_empty()
    }
}

impl Overlay for RecordingOverlay {
    type Error = MockError;

    fn show(&mut self, cue: &OverlayCue) -> Result<(), Self::Error> {
        let mut cues = self.cues.borrow_mut();
        if let Some(index) = cues.iter().position(|existing| existing.id == cue.id) {
            cues[index] = cue.clone();
        } else {
            cues.push(cue.clone());
        }
        record(&self.log, Call::OverlayShow);
        Ok(())
    }

    fn remove(&mut self, id: OverlayId) -> Result<(), Self::Error> {
        self.cues.borrow_mut().retain(|cue| cue.id != id);
        record(&self.log, Call::OverlayRemove);
        Ok(())
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.cues.borrow_mut().clear();
        record(&self.log, Call::OverlayClear);
        Ok(())
    }
}

struct RecordingPolicy {
    ledger: Rc<RefCell<PermissionLedger>>,
    log: CallLog,
}

impl PermissionPolicy for RecordingPolicy {
    type Error = Infallible;

    fn review_action(
        &mut self,
        review: &ActionReview,
    ) -> Result<PolicyDecision, Self::Error> {
        let decision = self
            .ledger
            .borrow_mut()
            .review_action(review)
            .expect("PermissionLedger::review_action is infallible");
        record(
            &self.log,
            Call::ReviewAction {
                job_id: review.job_id,
                action: review.proposal.clone(),
                decision,
            },
        );
        Ok(decision)
    }

    fn review_screen_share(
        &mut self,
        request: &ScreenShareRequest,
    ) -> Result<PolicyDecision, Self::Error> {
        let decision = self
            .ledger
            .borrow_mut()
            .review_screen_share(request)
            .expect("PermissionLedger::review_screen_share is infallible");
        record(
            &self.log,
            Call::ReviewScreenShare {
                job_id: request.job_id,
                decision,
            },
        );
        Ok(decision)
    }
}

impl EndJobPermissions for RecordingPolicy {
    fn end_job_permissions(&mut self, job_id: JobId) {
        record(&self.log, Call::EndJob(job_id));
        self.ledger.borrow_mut().end_job(job_id);
    }
}

/// Deterministic guard double: its two observations report increasing
/// fixture revisions with a stable mock target and focused state. It never
/// queries Windows, focus, displays, DPI, or topology.
struct RecordingGuard {
    log: CallLog,
    next_revision: u64,
}

impl RecordingGuard {
    fn new(log: CallLog) -> Self {
        Self {
            log,
            next_revision: 1,
        }
    }
}

impl ActionGuard for RecordingGuard {
    type Error = MockError;

    fn observe_action(
        &mut self,
        job_id: JobId,
        proposal: &ActionProposal,
        checkpoint: ActionCheckpoint,
        _previous: Option<&ActionEvidence>,
    ) -> Result<ActionObservation, Self::Error> {
        record(
            &self.log,
            Call::GuardObserve {
                checkpoint,
                job_id,
            },
        );
        let revision = self.next_revision;
        self.next_revision = self
            .next_revision
            .checked_add(1)
            .expect("mock guard revision counter should not overflow");
        Ok(ActionObservation::Evidence(ActionEvidence {
            job_id,
            proposal: proposal.clone(),
            revision,
            target: ActionTarget {
                window: WindowId(7),
                display: DisplayId(3),
            },
            topology_revision: 1,
            target_revision: 1,
            focus: FocusObservation::Focused,
        }))
    }
}

type TestRuntime = Runtime<
    (),
    (),
    RecordingInput,
    RecordingMicrophone,
    RecordingTranscriber,
    RecordingOverlay,
    RecordingPolicy,
    RecordingGuard,
>;

struct Harness {
    runtime: TestRuntime,
    log: CallLog,
    ledger: Rc<RefCell<PermissionLedger>>,
    overlay: RecordingOverlay,
}

impl Harness {
    fn new() -> Self {
        let log: CallLog = Rc::new(RefCell::new(Vec::new()));
        Self::assemble(
            Rc::clone(&log),
            RecordingInput::new(Rc::clone(&log)),
            RecordingOverlay::new(Rc::clone(&log)),
            Rc::new(RefCell::new(PermissionLedger::new())),
        )
    }

    fn with_held_input(held: &[HeldInput], release_failures: usize) -> Self {
        let log: CallLog = Rc::new(RefCell::new(Vec::new()));
        let input = RecordingInput::new(Rc::clone(&log))
            .with_held(held)
            .failing_release(release_failures);
        Self::assemble(
            Rc::clone(&log),
            input,
            RecordingOverlay::new(Rc::clone(&log)),
            Rc::new(RefCell::new(PermissionLedger::new())),
        )
    }

    fn assemble(
        log: CallLog,
        input: RecordingInput,
        overlay: RecordingOverlay,
        ledger: Rc<RefCell<PermissionLedger>>,
    ) -> Self {
        let policy = RecordingPolicy {
            ledger: Rc::clone(&ledger),
            log: Rc::clone(&log),
        };
        let runtime = Runtime::new(AssistantPorts {
            provider: (),
            screen: (),
            input,
            audio: RecordingMicrophone::new(Rc::clone(&log)),
            transcriber: RecordingTranscriber::new(Rc::clone(&log)),
            overlay: overlay.clone(),
            policy,
            guard: RecordingGuard::new(Rc::clone(&log)),
        });
        Self {
            runtime,
            log,
            ledger,
            overlay,
        }
    }

    fn submit(&mut self, text: &str) -> JobId {
        self.runtime
            .submit(request(text))
            .expect("an open runtime should accept a request")
    }

    fn statuses(&self) -> Vec<JobStatus> {
        self.runtime
            .jobs()
            .iter()
            .map(|job| job.status())
            .collect()
    }

    fn calls(&self) -> Vec<Call> {
        self.log.borrow().clone()
    }

    /// Observations of resource adapters, excluding permission-bookkeeping
    /// calls that are explicitly allowed to repeat harmlessly.
    fn resource_calls(&self) -> Vec<Call> {
        self.log
            .borrow()
            .iter()
            .filter(|call| !matches!(call, Call::EndJob(_)))
            .cloned()
            .collect()
    }

    fn grant(&self, job_id: JobId, proposal: &ActionProposal) {
        self.ledger
            .borrow_mut()
            .grant_action(job_id, proposal.clone(), test_scope())
            .expect("granting an open job's explicit approval should succeed");
    }

    fn decision(&self, job_id: JobId, proposal: &ActionProposal) -> PolicyDecision {
        self.ledger
            .borrow_mut()
            .review_action(&ActionReview {
                job_id,
                proposal: proposal.clone(),
                target: Some(test_scope()),
            })
            .expect("PermissionLedger::review_action is infallible")
    }
}

fn request(text: &str) -> UserRequest {
    UserRequest {
        text: text.to_owned(),
        source: CommandSource::Text,
    }
}

fn click_proposal() -> ActionProposal {
    ActionProposal(InputAction::Click {
        at: Point::new(100, 200),
        button: MouseButton::Left,
    })
}

fn held_space() -> Vec<HeldInput> {
    vec![HeldInput::Key(KeyName("Space".to_owned()))]
}

fn text_cue() -> OverlayCue {
    OverlayCue {
        id: OverlayId(1),
        annotation: Annotation::Text {
            at: Point::new(10, 20),
            text: "mock annotation".to_owned(),
        },
    }
}

#[test]
fn fifo_starts_one_job_at_a_time_in_submission_order() {
    let mut harness = Harness::new();

    assert!(harness.runtime.is_accepting());
    assert!(!harness.runtime.is_closed());
    assert_eq!(harness.runtime.active_job(), None);
    assert!(harness.runtime.jobs().is_empty());
    assert_eq!(harness.calls(), Vec::new());

    let first = harness.submit("first");
    let second = harness.submit("second");
    let third = harness.submit("third");
    assert_ne!(first, second);
    assert_ne!(second, third);
    assert_ne!(first, third);

    let queued = harness.runtime.jobs();
    assert_eq!(
        queued
            .iter()
            .map(|job| (job.id, job.request.text.as_str()))
            .collect::<Vec<_>>(),
        vec![(first, "first"), (second, "second"), (third, "third")]
    );
    assert_eq!(
        harness.statuses(),
        vec![JobStatus::Queued, JobStatus::Queued, JobStatus::Queued]
    );
    assert_eq!(harness.runtime.active_job(), None);
    assert_eq!(
        harness.calls(),
        Vec::new(),
        "submission must queue work without calling any adapter"
    );

    assert_eq!(harness.runtime.start_next(), Ok(Some(first)));
    assert_eq!(harness.runtime.active_job(), Some(first));
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Running,
            JobStatus::Queued,
            JobStatus::Queued
        ]
    );
    assert_eq!(
        harness.calls(),
        Vec::new(),
        "starting a job must not execute work or touch adapters by itself"
    );

    assert_eq!(
        harness.runtime.start_next(),
        Err(RuntimeError::ActiveJob(first))
    );
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Running,
            JobStatus::Queued,
            JobStatus::Queued
        ]
    );
    assert_eq!(harness.runtime.active_job(), Some(first));
    assert_eq!(harness.calls(), Vec::new());

    let fourth = harness.submit("fourth");
    assert!(![first, second, third].contains(&fourth));
    assert_eq!(
        harness
            .runtime
            .jobs()
            .iter()
            .map(|job| job.request.text.as_str())
            .collect::<Vec<_>>(),
        vec!["first", "second", "third", "fourth"]
    );
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Running,
            JobStatus::Queued,
            JobStatus::Queued,
            JobStatus::Queued
        ]
    );
    assert_eq!(
        harness.runtime.complete_job(second),
        Err(RuntimeError::JobNotActive(second)),
        "finishing a queued job must be rejected while another job is active"
    );
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Running,
            JobStatus::Queued,
            JobStatus::Queued,
            JobStatus::Queued
        ]
    );
    assert_eq!(harness.calls(), Vec::new());

    assert_eq!(harness.runtime.complete_job(first), Ok(()));
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Completed,
            JobStatus::Queued,
            JobStatus::Queued,
            JobStatus::Queued
        ]
    );
    assert_eq!(harness.runtime.active_job(), None);

    let after_first_completion = harness.calls();
    assert_eq!(harness.runtime.start_next(), Ok(Some(second)));
    assert_eq!(harness.runtime.active_job(), Some(second));
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Completed,
            JobStatus::Running,
            JobStatus::Queued,
            JobStatus::Queued
        ]
    );
    assert_eq!(
        harness.calls(),
        after_first_completion,
        "advancing FIFO work must not replay completed work or call adapters"
    );

    assert_eq!(harness.runtime.complete_job(second), Ok(()));
    let after_second_completion = harness.calls();
    assert_eq!(harness.runtime.start_next(), Ok(Some(third)));
    assert_eq!(
        harness.calls(),
        after_second_completion,
        "starting the third job must not execute it implicitly"
    );
    assert_eq!(harness.runtime.complete_job(third), Ok(()));

    let after_third_completion = harness.calls();
    assert_eq!(harness.runtime.start_next(), Ok(Some(fourth)));
    assert_eq!(harness.calls(), after_third_completion);
    assert_eq!(harness.runtime.complete_job(fourth), Ok(()));

    assert_eq!(harness.runtime.active_job(), None);
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Completed,
            JobStatus::Completed,
            JobStatus::Completed,
            JobStatus::Completed
        ]
    );
    assert_eq!(
        harness
            .runtime
            .jobs()
            .iter()
            .map(|job| job.request.text.as_str())
            .collect::<Vec<_>>(),
        vec!["first", "second", "third", "fourth"]
    );

    assert_eq!(harness.runtime.start_next(), Ok(None));
    let exhausted = harness.calls();
    assert_eq!(harness.runtime.start_next(), Ok(None));
    assert_eq!(harness.calls(), exhausted);
}

#[test]
fn queued_stop_cancels_only_target_job_without_touching_active_resources() {
    let held = held_space();
    let mut harness = Harness::with_held_input(&held, 0);
    harness.overlay.seed(&text_cue());
    assert_eq!(harness.runtime.start_listening(), Ok(()));

    let first = harness.submit("first");
    let cancelled = harness.submit("cancelled");
    let third = harness.submit("third");
    assert_eq!(harness.runtime.start_next(), Ok(Some(first)));
    let proposal = click_proposal();
    harness.grant(first, &proposal);

    assert_eq!(harness.runtime.speech_state(), SpeechState::Listening);
    assert!(harness.runtime.speech().capture().capturing);
    assert_eq!(harness.overlay.len(), 1);
    assert_eq!(harness.runtime.input().state(), InputState::Active);
    assert_eq!(harness.runtime.input().controller().held, held);
    assert_eq!(harness.calls(), vec![Call::MicrophoneStart]);

    assert_eq!(harness.runtime.stop(cancelled), Ok(()));
    assert_eq!(
        harness.runtime.job(cancelled).unwrap().status(),
        JobStatus::Cancelled
    );
    assert_eq!(
        harness.runtime.job(first).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(
        harness.runtime.job(third).unwrap().status(),
        JobStatus::Queued
    );
    assert_eq!(harness.runtime.active_job(), Some(first));
    assert_eq!(
        harness.calls(),
        vec![Call::MicrophoneStart, Call::EndJob(cancelled)],
        "cancelling queued work must end only that job's permissions and leave active resources alone"
    );
    assert_eq!(harness.runtime.speech_state(), SpeechState::Listening);
    assert!(harness.runtime.speech().capture().capturing);
    assert_eq!(harness.overlay.len(), 1);
    assert_eq!(harness.runtime.input().state(), InputState::Active);
    assert!(harness.runtime.input().is_active());
    assert!(!harness.runtime.input().release_pending());
    assert_eq!(harness.runtime.input().controller().held, held);
    assert!(harness.runtime.input().controller().executed.is_empty());
    assert_eq!(harness.decision(cancelled, &proposal), PolicyDecision::Deny);
    assert_eq!(
        harness
            .ledger
            .borrow_mut()
            .grant_action(cancelled, proposal.clone(), test_scope()),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        harness.decision(first, &proposal),
        PolicyDecision::Allow,
        "cancelling one queued job must not end the active job's permission"
    );

    assert_eq!(harness.runtime.stop(cancelled), Ok(()));
    assert_eq!(
        harness.calls(),
        vec![Call::MicrophoneStart, Call::EndJob(cancelled)],
        "repeated cancellation of a cancelled job must be a harmless no-op"
    );

    assert_eq!(harness.runtime.stop(first), Ok(()));
    assert_eq!(
        harness.runtime.job(first).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(harness.runtime.active_job(), None);
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Stopped,
            JobStatus::Cancelled,
            JobStatus::Queued
        ]
    );
    assert_eq!(
        harness.resource_calls(),
        vec![
            Call::MicrophoneStart,
            Call::ReleaseAll {
                held_before: held.clone(),
                succeeded: true
            },
            Call::MicrophoneCancel,
            Call::OverlayClear
        ]
    );
    assert_eq!(harness.decision(first, &proposal), PolicyDecision::Deny);
    assert_eq!(harness.runtime.speech_state(), SpeechState::Idle);
    assert!(!harness.runtime.speech().capture().capturing);
    assert!(harness.overlay.is_empty());
    assert!(harness.runtime.input().controller().held.is_empty());
    assert_eq!(
        harness.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );

    let settled = harness.calls();
    assert_eq!(harness.runtime.start_next(), Ok(Some(third)));
    assert_eq!(harness.runtime.active_job(), Some(third));
    assert_eq!(
        harness.runtime.job(third).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(
        harness.runtime.job(cancelled).unwrap().status(),
        JobStatus::Cancelled
    );
    assert_eq!(
        harness.runtime.job(first).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(
        harness.calls(),
        settled,
        "starting the next job must skip cancelled work and not replay stopped work"
    );
    assert!(harness.runtime.input().controller().executed.is_empty());
    assert_eq!(
        harness.runtime.perform_action(cancelled, proposal),
        Err(ActionError::JobNotReady {
            job_id: cancelled,
            status: JobStatus::Cancelled
        })
    );
    assert_eq!(harness.calls(), settled);
}

#[test]
fn shutdown_closes_admission_before_failed_cleanup_and_retries_only_pending_work() {
    let held = held_space();
    let mut harness = Harness::with_held_input(&held, 1);
    harness.overlay.seed(&text_cue());
    assert_eq!(harness.runtime.start_listening(), Ok(()));

    let active = harness.submit("active");
    let queued_one = harness.submit("queued one");
    let queued_two = harness.submit("queued two");
    assert_eq!(harness.runtime.start_next(), Ok(Some(active)));
    let proposal = click_proposal();
    harness.grant(active, &proposal);
    harness.grant(queued_one, &proposal);

    assert_eq!(
        harness.runtime.shutdown(),
        Err(RuntimeError::CleanupFailed {
            job_id: Some(active),
            errors: CleanupErrors {
                input: Some(InputError::Release(MockError::InputRelease)),
                speech: None,
                overlay: None,
            }
        })
    );

    let first_shutdown_calls = harness.calls();
    let first_release = first_shutdown_calls
        .iter()
        .position(|call| matches!(call, Call::ReleaseAll { .. }))
        .expect("shutdown must attempt to release input");
    for job_id in [active, queued_one, queued_two] {
        assert!(
            first_shutdown_calls[..first_release].contains(&Call::EndJob(job_id)),
            "shutdown must end job {} permissions before fallible cleanup",
            job_id.0
        );
        assert_eq!(harness.decision(job_id, &proposal), PolicyDecision::Deny);
        assert_eq!(
            harness
                .ledger
                .borrow_mut()
                .grant_action(job_id, proposal.clone(), test_scope()),
            Err(AuthorizationError::JobEnded)
        );
    }
    assert_eq!(
        harness.resource_calls(),
        vec![
            Call::MicrophoneStart,
            Call::ReleaseAll {
                held_before: held.clone(),
                succeeded: false
            },
            Call::MicrophoneCancel,
            Call::OverlayClear
        ]
    );

    assert!(harness.runtime.is_closed());
    assert!(!harness.runtime.is_accepting());
    assert_eq!(harness.runtime.active_job(), Some(active));
    assert_eq!(
        harness.runtime.job(active).unwrap().status(),
        JobStatus::Stopping
    );
    assert_ne!(
        harness.runtime.job(active).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Stopping,
            JobStatus::Cancelled,
            JobStatus::Cancelled
        ]
    );
    assert_eq!(
        harness.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!harness.runtime.input().is_active());
    assert!(harness.runtime.input().release_pending());
    assert!(harness.runtime.input().held_inputs().is_empty());
    assert_eq!(harness.runtime.input().controller().held, held);
    assert!(harness.runtime.input().controller().executed.is_empty());
    assert_eq!(harness.runtime.speech_state(), SpeechState::Idle);
    assert!(!harness.runtime.speech().capture().capturing);
    assert!(harness.overlay.is_empty());

    let frozen_calls = harness.calls();
    let frozen_statuses = harness.statuses();
    assert_eq!(
        harness.runtime.submit(request("late request")),
        Err(RuntimeError::Closed)
    );
    assert_eq!(harness.runtime.start_next(), Err(RuntimeError::Closed));
    assert_eq!(
        harness.runtime.resume_job(active),
        Err(RuntimeError::Closed)
    );
    assert_eq!(
        harness.runtime.resume_job(queued_one),
        Err(RuntimeError::Closed)
    );
    assert_eq!(
        harness.runtime.complete_job(active),
        Err(RuntimeError::Closed)
    );
    assert_eq!(harness.runtime.fail_job(active), Err(RuntimeError::Closed));
    assert_eq!(harness.runtime.jobs().len(), 3);
    assert_eq!(harness.statuses(), frozen_statuses);
    assert_eq!(harness.calls(), frozen_calls);

    assert_eq!(harness.runtime.shutdown(), Ok(()));
    assert!(harness.runtime.is_closed());
    assert_eq!(harness.runtime.active_job(), None);
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Stopped,
            JobStatus::Cancelled,
            JobStatus::Cancelled
        ]
    );
    assert_eq!(
        harness.resource_calls(),
        vec![
            Call::MicrophoneStart,
            Call::ReleaseAll {
                held_before: held.clone(),
                succeeded: false
            },
            Call::MicrophoneCancel,
            Call::OverlayClear,
            Call::ReleaseAll {
                held_before: held.clone(),
                succeeded: true
            }
        ],
        "shutdown retry must retry only the pending input release"
    );
    assert_eq!(
        harness.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!harness.runtime.input().release_pending());
    assert!(harness.runtime.input().held_inputs().is_empty());
    assert!(harness.runtime.input().controller().held.is_empty());
    assert_eq!(harness.runtime.speech_state(), SpeechState::Idle);
    assert!(harness.overlay.is_empty());

    let settled_resource_calls = harness.resource_calls();
    assert_eq!(harness.runtime.shutdown(), Ok(()));
    assert_eq!(harness.resource_calls(), settled_resource_calls);
    assert_eq!(
        harness.statuses(),
        vec![
            JobStatus::Stopped,
            JobStatus::Cancelled,
            JobStatus::Cancelled
        ]
    );

    let settled_calls = harness.calls();
    assert_eq!(
        harness.runtime.submit(request("late after shutdown")),
        Err(RuntimeError::Closed)
    );
    assert_eq!(harness.runtime.start_next(), Err(RuntimeError::Closed));
    assert_eq!(
        harness.runtime.resume_job(active),
        Err(RuntimeError::Closed)
    );
    assert_eq!(harness.calls(), settled_calls);
}

#[test]
fn shutdown_before_any_start_cancels_queued_jobs_and_never_admits_late_work() {
    let mut harness = Harness::new();
    let first = harness.submit("first");
    let second = harness.submit("second");
    assert_eq!(harness.calls(), Vec::new());

    assert_eq!(harness.runtime.shutdown(), Ok(()));
    assert!(harness.runtime.is_closed());
    assert!(!harness.runtime.is_accepting());
    assert_eq!(harness.runtime.active_job(), None);
    assert_eq!(
        harness.statuses(),
        vec![JobStatus::Cancelled, JobStatus::Cancelled]
    );
    assert_eq!(
        harness.resource_calls(),
        vec![
            Call::ReleaseAll {
                held_before: Vec::new(),
                succeeded: true
            },
            Call::OverlayClear
        ]
    );

    let proposal = click_proposal();
    for job_id in [first, second] {
        assert_eq!(harness.decision(job_id, &proposal), PolicyDecision::Deny);
        assert_eq!(
            harness
                .ledger
                .borrow_mut()
                .grant_action(job_id, proposal.clone(), test_scope()),
            Err(AuthorizationError::JobEnded)
        );
    }

    let frozen_calls = harness.calls();
    assert_eq!(
        harness.runtime.submit(request("late request")),
        Err(RuntimeError::Closed)
    );
    assert_eq!(harness.runtime.start_next(), Err(RuntimeError::Closed));
    assert_eq!(harness.runtime.resume_job(first), Err(RuntimeError::Closed));
    assert_eq!(harness.runtime.jobs().len(), 2);
    assert_eq!(
        harness.statuses(),
        vec![JobStatus::Cancelled, JobStatus::Cancelled]
    );
    assert_eq!(harness.calls(), frozen_calls);

    let settled_resource_calls = harness.resource_calls();
    assert_eq!(harness.runtime.shutdown(), Ok(()));
    assert_eq!(harness.resource_calls(), settled_resource_calls);
}

#[test]
fn stopped_job_is_not_replayed_or_resumed_in_place() {
    let mut harness = Harness::new();
    let job = harness.submit("do once");
    assert_eq!(harness.runtime.start_next(), Ok(Some(job)));
    let proposal = click_proposal();
    harness.grant(job, &proposal);

    assert_eq!(
        harness.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    assert_eq!(
        harness.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert_eq!(harness.runtime.stop(job), Ok(()));
    assert_eq!(
        harness.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(harness.runtime.active_job(), None);
    assert_eq!(harness.runtime.input().controller().executed.len(), 1);

    let settled = harness.calls();
    assert_eq!(harness.runtime.start_next(), Ok(None));
    assert_eq!(harness.runtime.jobs().len(), 1);
    assert_eq!(harness.calls(), settled);

    assert_eq!(
        harness.runtime.resume_job(job),
        Err(RuntimeError::JobEnded(job))
    );
    assert_eq!(
        harness.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::Stopped
        })
    );
    assert_eq!(harness.runtime.stop(job), Ok(()));
    assert_eq!(
        harness.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(harness.calls(), settled);
    assert_eq!(
        harness.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );

    let fresh = harness.submit("do next");
    assert_ne!(fresh, job);
    assert_eq!(
        harness.runtime.job(fresh).unwrap().status(),
        JobStatus::Queued
    );
    assert_eq!(harness.runtime.active_job(), None);
    assert_eq!(harness.calls(), settled);

    assert_eq!(harness.runtime.start_next(), Ok(Some(fresh)));
    assert_eq!(
        harness.runtime.job(fresh).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(
        harness.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(harness.runtime.active_job(), Some(fresh));
    assert_eq!(
        harness.calls(),
        settled,
        "starting fresh work must not replay the stopped job or execute automatically"
    );
    assert_eq!(
        harness.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
}

#[test]
fn fresh_in_memory_runtime_starts_empty_and_does_not_replay_abandoned_jobs() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let mut old = Harness::assemble(
        Rc::clone(&log),
        RecordingInput::new(Rc::clone(&log)),
        RecordingOverlay::new(Rc::clone(&log)),
        Rc::new(RefCell::new(PermissionLedger::new())),
    );
    let old_active = old.submit("old active");
    let old_queued = old.submit("old queued");
    assert_eq!(old.runtime.start_next(), Ok(Some(old_active)));
    let proposal = click_proposal();
    old.grant(old_active, &proposal);
    assert_eq!(
        old.runtime.perform_action(old_active, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    assert_eq!(
        old.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert_eq!(
        old.statuses(),
        vec![JobStatus::Running, JobStatus::Queued]
    );
    assert_eq!(old.runtime.active_job(), Some(old_active));

    // Mock-only in-process boundary: abandon the first Runtime without
    // shutdown, then build a fresh Runtime from new mock adapters and a fresh
    // policy ledger that share only the observation log. This does not model
    // process crash, OS state, durable storage, or recovery.
    drop(old);
    let after_drop: Vec<Call> = log.borrow().clone();
    let mut fresh = Harness::assemble(
        Rc::clone(&log),
        RecordingInput::new(Rc::clone(&log)),
        RecordingOverlay::new(Rc::clone(&log)),
        Rc::new(RefCell::new(PermissionLedger::new())),
    );
    assert_eq!(
        fresh.calls(),
        after_drop,
        "constructing a fresh runtime must not call adapters or replay old work"
    );
    assert!(fresh.runtime.is_accepting());
    assert!(!fresh.runtime.is_closed());
    assert!(fresh.runtime.jobs().is_empty());
    assert_eq!(fresh.runtime.active_job(), None);
    assert_eq!(fresh.runtime.job(old_active), None);
    assert_eq!(fresh.runtime.job(old_queued), None);
    assert_eq!(fresh.runtime.start_next(), Ok(None));
    assert_eq!(
        fresh.runtime.resume_job(old_active),
        Err(RuntimeError::UnknownJob(old_active))
    );
    assert!(fresh.runtime.jobs().is_empty());
    assert_eq!(fresh.calls(), after_drop);
    assert_eq!(
        fresh
            .calls()
            .iter()
            .filter(|call| matches!(call, Call::Execute(_)))
            .count(),
        1,
        "only the explicitly executed action from the abandoned runtime may appear"
    );

    let new_job = fresh.submit("new command");
    assert_eq!(
        fresh.runtime.job(new_job).unwrap().status(),
        JobStatus::Queued
    );
    let jobs = fresh.runtime.jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].request.text, "new command");
    assert_eq!(fresh.calls(), after_drop);

    assert_eq!(fresh.runtime.start_next(), Ok(Some(new_job)));
    let jobs = fresh.runtime.jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].request.text, "new command");
    assert_eq!(
        fresh.runtime.job(new_job).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(fresh.runtime.active_job(), Some(new_job));
    assert_eq!(
        fresh.calls(),
        after_drop,
        "new work must wait for an explicit action and must not replay abandoned work"
    );
    assert!(fresh.runtime.input().controller().executed.is_empty());
    assert_eq!(
        fresh
            .calls()
            .iter()
            .filter(|call| matches!(call, Call::Execute(_)))
            .count(),
        1
    );
}
