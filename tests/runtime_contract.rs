//! Integration regression tests for Orbit's runtime control plane.
//!
//! These tests compose the real in-process `Runtime`, `Job` transitions,
//! `PermissionLedger`, `InputCoordinator`, and `SpeechController` with recording
//! in-memory adapters. The adapters never access OS input, a microphone, a
//! screen, a provider, or the network.
//!
//! `Runtime` does not expose its policy or overlay for inspection (and its
//! provider/screen ports are unused placeholders). The recording policy and
//! overlay therefore keep shared `Rc<RefCell<_>>` handles so the test can drive
//! explicit user decisions and inspect adapter calls and state from outside the
//! runtime. These are contract checks against mocks, not Windows behavior.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::convert::Infallible;
use std::fmt;
use std::rc::Rc;

use orbit_desktop::audio::{
    AudioClip, MicrophoneCapture, MockAudioError, MockCaptureCall, MockMicrophone, MockTranscriber,
    SpeechState,
};
use orbit_desktop::authorization::{
    ActionReview, ActionTargetScope, AuthorizationError, PermissionLedger, PermissionPolicy,
    PolicyDecision, ScreenShareRequest,
};
use orbit_desktop::input::{
    ActionProposal, HeldInput, InputAction, InputController, InputError, InputHaltReason,
    InputState, InputValidationError, KeyName, Modifier, MouseButton,
};
use orbit_desktop::job::{
    CommandSource, JobId, JobStatus, TransitionError, TransitionErrorKind, UserRequest,
};
use orbit_desktop::overlay::{
    Annotation, MockOverlay, MockOverlayError, Overlay, OverlayCue, OverlayId,
};
use orbit_desktop::runtime::{
    ActionBlock, ActionCheckpoint, ActionError, ActionEvidence, ActionGuard, ActionObservation,
    ActionOutcome, ActionReviewOutcome, ActionTarget, AssistantPorts, CleanupErrors,
    EndJobPermissions, FocusObservation, GuardError, ReviewedAction, Runtime, RuntimeError,
    VoiceError,
};
use orbit_desktop::screen::{DisplayId, Point, WindowId};

/// One ordered record shared by the mock adapters and the permission wrapper.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    GuardObserve {
        checkpoint: ActionCheckpoint,
        job_id: JobId,
    },
    ReviewAction {
        job_id: JobId,
        action: InputAction,
        target: Option<ActionTargetScope>,
        decision: PolicyDecision,
    },
    EndJob(JobId),
    Execute {
        action: InputAction,
        succeeded: bool,
    },
    ReleaseAll {
        held_before: Vec<HeldInput>,
        succeeded: bool,
    },
    MicrophoneStart {
        succeeded: bool,
    },
    MicrophoneStop {
        succeeded: bool,
    },
    MicrophoneCancel {
        succeeded: bool,
    },
    OverlayClear {
        succeeded: bool,
        remaining_after: usize,
    },
}

impl Call {
    fn is_policy_end(&self) -> bool {
        matches!(self, &Self::EndJob(_))
    }
}

type CallLog = Rc<RefCell<Vec<Call>>>;

fn log_snapshot(log: &CallLog) -> Vec<Call> {
    log.borrow().clone()
}

fn record(log: &CallLog, call: Call) {
    log.borrow_mut().push(call);
}

/// The ordered log without the policy's job-ending bookkeeping. This keeps
/// retry assertions focused on resource calls and permission reviews rather
/// than on how many times an idempotent `end_job_permissions` was repeated.
fn resource_effects(log: &CallLog) -> Vec<Call> {
    log.borrow()
        .iter()
        .filter(|call| !call.is_policy_end())
        .cloned()
        .collect()
}

fn review_call_in_scope(
    job_id: JobId,
    proposal: &ActionProposal,
    target: Option<ActionTargetScope>,
    decision: PolicyDecision,
) -> Call {
    Call::ReviewAction {
        job_id,
        action: proposal.0.clone(),
        target,
        decision,
    }
}

fn review_call(job_id: JobId, proposal: &ActionProposal, decision: PolicyDecision) -> Call {
    review_call_in_scope(job_id, proposal, Some(scope(target(7, 3))), decision)
}

fn guard_call(checkpoint: ActionCheckpoint, job_id: JobId) -> Call {
    Call::GuardObserve { checkpoint, job_id }
}

fn execute_call(proposal: &ActionProposal) -> Call {
    Call::Execute {
        action: proposal.0.clone(),
        succeeded: true,
    }
}

fn release_call(held_before: &[HeldInput], succeeded: bool) -> Call {
    Call::ReleaseAll {
        held_before: held_before.to_vec(),
        succeeded,
    }
}

fn mic_start_call() -> Call {
    Call::MicrophoneStart { succeeded: true }
}

fn mic_cancel_call(succeeded: bool) -> Call {
    Call::MicrophoneCancel { succeeded }
}

fn overlay_clear_call(succeeded: bool, remaining_after: usize) -> Call {
    Call::OverlayClear {
        succeeded,
        remaining_after,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputFault {
    Execute,
    Release,
}

impl fmt::Display for InputFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Execute => "scripted input execution failure",
            Self::Release => "scripted input release failure",
        })
    }
}

impl std::error::Error for InputFault {}

fn input_cleanup_errors() -> CleanupErrors<InputFault, MockAudioError, MockOverlayError> {
    CleanupErrors {
        input: Some(InputError::Release(InputFault::Release)),
        speech: None,
        overlay: None,
    }
}

/// In-memory input backend that records every execute and release attempt.
/// A failed release leaves its private held inputs in place, like a backend
/// whose physical button or key is still down.
struct RecordingInput {
    log: CallLog,
    executed: Vec<InputAction>,
    held: Vec<HeldInput>,
    execute_failures_remaining: usize,
    held_on_failure: Vec<HeldInput>,
    release_failures_remaining: usize,
}

impl RecordingInput {
    fn new(log: CallLog) -> Self {
        Self {
            log,
            executed: Vec::new(),
            held: Vec::new(),
            execute_failures_remaining: 0,
            held_on_failure: Vec::new(),
            release_failures_remaining: 0,
        }
    }

    fn holding(log: CallLog, held: &[HeldInput]) -> Self {
        let mut input = Self::new(log);
        input.held = held.to_vec();
        input
    }

    fn failing_release(mut self, failures: usize) -> Self {
        self.release_failures_remaining = failures;
        self
    }

    fn failing_execute(mut self, failures: usize, held_on_failure: &[HeldInput]) -> Self {
        self.execute_failures_remaining = failures;
        self.held_on_failure = held_on_failure.to_vec();
        self
    }
}

impl InputController for RecordingInput {
    type Error = InputFault;

    fn execute(&mut self, action: &InputAction) -> Result<(), Self::Error> {
        self.executed.push(action.clone());
        if self.execute_failures_remaining > 0 {
            self.execute_failures_remaining -= 1;
            for held in &self.held_on_failure {
                if !self.held.contains(held) {
                    self.held.push(held.clone());
                }
            }
            record(
                &self.log,
                Call::Execute {
                    action: action.clone(),
                    succeeded: false,
                },
            );
            return Err(InputFault::Execute);
        }
        record(
            &self.log,
            Call::Execute {
                action: action.clone(),
                succeeded: true,
            },
        );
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
            Err(InputFault::Release)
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

/// Wraps the crate's in-memory microphone mock only to put its calls into the
/// same ordered log as input, policy, and overlay events.
struct RecordingMicrophone {
    inner: MockMicrophone,
    log: CallLog,
}

impl RecordingMicrophone {
    fn new(clip: AudioClip, log: CallLog) -> Self {
        Self {
            inner: MockMicrophone::new(clip),
            log,
        }
    }

    fn calls(&self) -> &[MockCaptureCall] {
        self.inner.calls()
    }

    fn is_capturing(&self) -> bool {
        self.inner.is_capturing()
    }
}

impl MicrophoneCapture for RecordingMicrophone {
    type Error = MockAudioError;

    fn start(&mut self) -> Result<(), Self::Error> {
        let result = MicrophoneCapture::start(&mut self.inner);
        record(
            &self.log,
            Call::MicrophoneStart {
                succeeded: result.is_ok(),
            },
        );
        result
    }

    fn stop(&mut self) -> Result<AudioClip, Self::Error> {
        let result = MicrophoneCapture::stop(&mut self.inner);
        record(
            &self.log,
            Call::MicrophoneStop {
                succeeded: result.is_ok(),
            },
        );
        result
    }

    fn cancel(&mut self) -> Result<(), Self::Error> {
        let result = MicrophoneCapture::cancel(&mut self.inner);
        record(
            &self.log,
            Call::MicrophoneCancel {
                succeeded: result.is_ok(),
            },
        );
        result
    }
}

/// Overlay wrapper with an externally held handle because `Runtime` has no
/// overlay accessor. Only `clear` is called by the runtime control plane.
#[derive(Clone)]
struct SharedOverlay {
    state: Rc<RefCell<MockOverlay>>,
    log: CallLog,
}

impl SharedOverlay {
    fn new(log: CallLog) -> Self {
        Self {
            state: Rc::new(RefCell::new(MockOverlay::new())),
            log,
        }
    }

    fn seed(&self, cue: &OverlayCue) {
        let mut state = self.state.borrow_mut();
        Overlay::show(&mut *state, cue).expect("fixture overlay cue should be valid");
    }

    fn len(&self) -> usize {
        self.state.borrow().len()
    }

    fn is_empty(&self) -> bool {
        self.state.borrow().is_empty()
    }

    fn fail_next_clear(&self) {
        self.state.borrow_mut().fail_next_clear();
    }
}

impl Overlay for SharedOverlay {
    type Error = MockOverlayError;

    fn show(&mut self, cue: &OverlayCue) -> Result<(), Self::Error> {
        let mut state = self.state.borrow_mut();
        Overlay::show(&mut *state, cue)
    }

    fn remove(&mut self, id: OverlayId) -> Result<(), Self::Error> {
        let mut state = self.state.borrow_mut();
        Overlay::remove(&mut *state, id)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        let (result, remaining_after) = {
            let mut state = self.state.borrow_mut();
            let result = Overlay::clear(&mut *state);
            (result, state.len())
        };
        record(
            &self.log,
            Call::OverlayClear {
                succeeded: result.is_ok(),
                remaining_after,
            },
        );
        result
    }
}

/// Wraps the real, in-memory `PermissionLedger` so reviews and job endings are
/// ordered in the call log while the test retains a handle to grant, deny, and
/// revoke explicit user decisions.
struct SharedLedgerPolicy {
    ledger: Rc<RefCell<PermissionLedger>>,
    log: CallLog,
}

impl SharedLedgerPolicy {
    fn new(log: CallLog) -> (Self, Rc<RefCell<PermissionLedger>>) {
        let ledger = Rc::new(RefCell::new(PermissionLedger::new()));
        (
            Self {
                ledger: Rc::clone(&ledger),
                log,
            },
            ledger,
        )
    }
}

impl PermissionPolicy for SharedLedgerPolicy {
    type Error = Infallible;

    fn review_action(&mut self, review: &ActionReview) -> Result<PolicyDecision, Self::Error> {
        let decision = {
            let mut ledger = self.ledger.borrow_mut();
            ledger
                .review_action(review)
                .expect("PermissionLedger::review_action is infallible")
        };
        record(
            &self.log,
            Call::ReviewAction {
                job_id: review.job_id,
                action: review.proposal.0.clone(),
                target: review.target,
                decision,
            },
        );
        Ok(decision)
    }

    fn review_screen_share(
        &mut self,
        request: &ScreenShareRequest,
    ) -> Result<PolicyDecision, Self::Error> {
        let mut ledger = self.ledger.borrow_mut();
        Ok(ledger
            .review_screen_share(request)
            .expect("PermissionLedger::review_screen_share is infallible"))
    }
}

impl EndJobPermissions for SharedLedgerPolicy {
    fn end_job_permissions(&mut self, job_id: JobId) {
        record(&self.log, Call::EndJob(job_id));
        self.ledger.borrow_mut().end_job(job_id);
    }
}

/// Scripted adapter failure from the mock action guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GuardFault {
    Observe,
}

impl fmt::Display for GuardFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("scripted guard observation failure")
    }
}

impl std::error::Error for GuardFault {}

/// What the mock guard should report on its next observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GuardResponse {
    Fresh,
    Unavailable,
    Fail,
    Stale,
    FocusLost,
    FocusUnknown,
    ChangedTarget,
    ChangedTopology,
    ChangedTargetState,
    WrongJob,
    WrongProposal,
}

/// One mock-guard observation, retained so tests can verify the two-check
/// sequence and the evidence revision linkage. This is fixture state only and
/// says nothing about real focus, topology, or timing.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GuardObservationRecord {
    checkpoint: ActionCheckpoint,
    job_id: JobId,
    previous_revision: Option<u64>,
    returned_revision: Option<u64>,
    target: Option<ActionTarget>,
    response: GuardResponse,
}

struct GuardState {
    next_revision: u64,
    responses: VecDeque<GuardResponse>,
    observations: Vec<GuardObservationRecord>,
    on_before_execution: Option<Box<dyn FnOnce()>>,
    target: ActionTarget,
}

impl Default for GuardState {
    fn default() -> Self {
        Self {
            next_revision: 0,
            responses: VecDeque::new(),
            observations: Vec::new(),
            on_before_execution: None,
            target: ActionTarget {
                window: WindowId(7),
                display: DisplayId(3),
            },
        }
    }
}

/// In-process action guard double. Its "evidence" is scripted fixture data with
/// deterministic revisions; it never queries Windows or any real display.
struct RecordingGuard {
    state: Rc<RefCell<GuardState>>,
    log: CallLog,
}

impl RecordingGuard {
    fn new(log: CallLog) -> (Self, Rc<RefCell<GuardState>>) {
        let state = Rc::new(RefCell::new(GuardState::default()));
        (
            Self {
                state: Rc::clone(&state),
                log,
            },
            state,
        )
    }
}

impl ActionGuard for RecordingGuard {
    type Error = GuardFault;

    fn observe_action(
        &mut self,
        job_id: JobId,
        proposal: &ActionProposal,
        checkpoint: ActionCheckpoint,
        previous: Option<&ActionEvidence>,
    ) -> Result<ActionObservation, Self::Error> {
        record(&self.log, Call::GuardObserve { checkpoint, job_id });
        let response = self
            .state
            .borrow_mut()
            .responses
            .pop_front()
            .unwrap_or(GuardResponse::Fresh);
        let observation = {
            let mut state = self.state.borrow_mut();
            state.next_revision = state
                .next_revision
                .checked_add(1)
                .expect("mock guard revision counter should not overflow");
            let revision = match response {
                GuardResponse::Stale => previous.map_or(0, |evidence| evidence.revision),
                _ => state.next_revision,
            };
            let mut evidence = previous.cloned().unwrap_or_else(|| ActionEvidence {
                job_id,
                proposal: proposal.clone(),
                revision,
                target: state.target,
                topology_revision: 1,
                target_revision: 1,
                focus: FocusObservation::Focused,
            });
            evidence.job_id = job_id;
            evidence.proposal = proposal.clone();
            evidence.revision = revision;
            let observation: Result<ActionObservation, GuardFault> = match response {
                GuardResponse::Fresh | GuardResponse::Stale => {
                    Ok(ActionObservation::Evidence(evidence))
                }
                GuardResponse::Unavailable => Ok(ActionObservation::Unavailable),
                GuardResponse::Fail => Err(GuardFault::Observe),
                GuardResponse::FocusLost => {
                    evidence.focus = FocusObservation::NotFocused;
                    Ok(ActionObservation::Evidence(evidence))
                }
                GuardResponse::FocusUnknown => {
                    evidence.focus = FocusObservation::Unknown;
                    Ok(ActionObservation::Evidence(evidence))
                }
                GuardResponse::ChangedTarget => {
                    evidence.target.window = WindowId(evidence.target.window.0 + 100);
                    Ok(ActionObservation::Evidence(evidence))
                }
                GuardResponse::ChangedTopology => {
                    evidence.topology_revision += 1;
                    Ok(ActionObservation::Evidence(evidence))
                }
                GuardResponse::ChangedTargetState => {
                    evidence.target_revision += 1;
                    Ok(ActionObservation::Evidence(evidence))
                }
                GuardResponse::WrongJob => {
                    evidence.job_id = JobId(job_id.0 + 100);
                    Ok(ActionObservation::Evidence(evidence))
                }
                GuardResponse::WrongProposal => {
                    evidence.proposal = ActionProposal(InputAction::MovePointer {
                        to: Point::new(1, 2),
                    });
                    Ok(ActionObservation::Evidence(evidence))
                }
            };
            let returned_revision = match &observation {
                Ok(ActionObservation::Evidence(evidence)) => Some(evidence.revision),
                _ => None,
            };
            let target = match &observation {
                Ok(ActionObservation::Evidence(evidence)) => Some(evidence.target),
                _ => None,
            };
            state.observations.push(GuardObservationRecord {
                checkpoint,
                job_id,
                previous_revision: previous.map(|evidence| evidence.revision),
                returned_revision,
                target,
                response,
            });
            observation
        };
        if checkpoint == ActionCheckpoint::BeforeExecution {
            if let Some(hook) = self.state.borrow_mut().on_before_execution.take() {
                hook();
            }
        }
        observation
    }
}

type TestRuntime = Runtime<
    (),
    (),
    RecordingInput,
    RecordingMicrophone,
    MockTranscriber,
    SharedOverlay,
    SharedLedgerPolicy,
    RecordingGuard,
>;

struct Fixture {
    runtime: TestRuntime,
    log: CallLog,
    ledger: Rc<RefCell<PermissionLedger>>,
    overlay: SharedOverlay,
    guard: Rc<RefCell<GuardState>>,
}

impl Fixture {
    fn new(input: RecordingInput) -> Self {
        let log = Rc::clone(&input.log);
        let overlay = SharedOverlay::new(Rc::clone(&log));
        let (policy, ledger) = SharedLedgerPolicy::new(Rc::clone(&log));
        let (guard, guard_state) = RecordingGuard::new(Rc::clone(&log));
        let runtime = Runtime::new(AssistantPorts {
            provider: (),
            screen: (),
            input,
            audio: RecordingMicrophone::new(sample_clip(), Rc::clone(&log)),
            transcriber: MockTranscriber::new("unused transcription"),
            overlay: overlay.clone(),
            policy,
            guard,
        });
        Self {
            runtime,
            log,
            ledger,
            overlay,
            guard: guard_state,
        }
    }

    fn calls(&self) -> Vec<Call> {
        log_snapshot(&self.log)
    }

    fn effects(&self) -> Vec<Call> {
        resource_effects(&self.log)
    }

    fn review_count(&self) -> usize {
        self.calls()
            .iter()
            .filter(|call| matches!(call, Call::ReviewAction { .. }))
            .count()
    }

    fn execute_count(&self) -> usize {
        self.calls()
            .iter()
            .filter(|call| matches!(call, Call::Execute { .. }))
            .count()
    }

    fn guard_observations(&self) -> Vec<GuardObservationRecord> {
        self.guard.borrow().observations.clone()
    }

    fn script_guard(&self, responses: impl IntoIterator<Item = GuardResponse>) {
        self.guard.borrow_mut().responses.extend(responses);
    }

    fn set_guard_target(&self, target: ActionTarget) {
        self.guard.borrow_mut().target = target;
    }

    fn current_scope(&self) -> ActionTargetScope {
        scope(self.guard.borrow().target)
    }

    fn revoke_on_recheck(&self, job_id: JobId, proposal: &ActionProposal) {
        let ledger = Rc::clone(&self.ledger);
        let proposal = proposal.clone();
        let target = self.current_scope();
        self.guard.borrow_mut().on_before_execution = Some(Box::new(move || {
            ledger
                .borrow_mut()
                .revoke_action(job_id, proposal.clone(), target)
                .expect("revoking an open job's explicit approval should succeed");
        }));
    }

    fn start(&mut self, text: &str) -> JobId {
        let job = self
            .runtime
            .submit(request(text))
            .expect("open runtime should accept a request");
        assert_eq!(self.runtime.start_next(), Ok(Some(job)));
        job
    }

    fn grant(&self, job_id: JobId, proposal: &ActionProposal) {
        self.ledger
            .borrow_mut()
            .grant_action(job_id, proposal.clone(), self.current_scope())
            .expect("granting an open job's explicit approval should succeed");
    }

    fn deny(&self, job_id: JobId, proposal: &ActionProposal) {
        self.ledger
            .borrow_mut()
            .deny_action(job_id, proposal.clone(), self.current_scope())
            .expect("denying an open job's concrete action should succeed");
    }

    fn revoke(&self, job_id: JobId, proposal: &ActionProposal) {
        self.ledger
            .borrow_mut()
            .revoke_action(job_id, proposal.clone(), self.current_scope())
            .expect("revoking an open job's approval should succeed");
    }

    fn decision(&self, job_id: JobId, proposal: &ActionProposal) -> PolicyDecision {
        let review = ActionReview {
            job_id,
            proposal: proposal.clone(),
            target: Some(self.current_scope()),
        };
        self.ledger
            .borrow_mut()
            .review_action(&review)
            .expect("PermissionLedger::review_action is infallible")
    }
}

fn sample_clip() -> AudioClip {
    AudioClip {
        sample_rate_hz: 16_000,
        channels: 1,
        samples: vec![0.25, -0.25],
    }
}

fn request(text: &str) -> UserRequest {
    UserRequest {
        text: text.to_owned(),
        source: CommandSource::Text,
    }
}

fn click() -> ActionProposal {
    ActionProposal(InputAction::Click {
        at: Point::new(100, 200),
        button: MouseButton::Left,
    })
}

fn target(window: u64, display: u64) -> ActionTarget {
    ActionTarget {
        window: WindowId(window),
        display: DisplayId(display),
    }
}

fn scope(target: ActionTarget) -> ActionTargetScope {
    ActionTargetScope {
        window: target.window,
        display: target.display,
        topology_revision: 1,
        target_revision: 1,
    }
}

fn cue() -> OverlayCue {
    OverlayCue {
        id: OverlayId(1),
        annotation: Annotation::Text {
            at: Point::new(10, 20),
            text: "Display".to_owned(),
        },
    }
}

fn leftover_holds() -> Vec<HeldInput> {
    vec![
        HeldInput::Modifier(Modifier::Control),
        HeldInput::Key(KeyName("Space".to_owned())),
    ]
}

#[test]
fn unapproved_action_requires_confirmation_and_never_executes() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = vec![HeldInput::Key(KeyName("Space".to_owned()))];
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("click Settings");
    let proposal = click();

    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert!(fixture.runtime.input().is_active());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Listening);
    assert_eq!(fixture.overlay.len(), 1);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::NeedsConfirmation)
    );
    assert_eq!(
        fixture.calls(),
        vec![
            mic_start_call(),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call(job, &proposal, PolicyDecision::NeedsConfirmation),
            release_call(&backend_held, true),
            mic_cancel_call(true),
            overlay_clear_call(true, 0),
        ]
    );

    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert!(!fixture.runtime.speech().capture().is_capturing());
    assert_eq!(
        fixture.runtime.speech().capture().calls(),
        &[MockCaptureCall::Start, MockCaptureCall::Cancel]
    );
    assert_eq!(fixture.runtime.speech().transcriber().calls(), 0);
    assert!(fixture.overlay.is_empty());

    let before_rejected_action = fixture.calls();
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::WaitingForUser,
        })
    );
    assert_eq!(fixture.calls(), before_rejected_action);
    assert!(fixture.runtime.input().controller().executed.is_empty());
}

#[test]
fn explicit_denial_survives_resume_and_never_executes() {
    let mut fixture = Fixture::new(RecordingInput::new(Rc::new(RefCell::new(Vec::new()))));
    fixture.overlay.seed(&cue());
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.deny(job, &proposal);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Denied)
    );
    let denied_cleanup = vec![
        guard_call(ActionCheckpoint::BeforeReview, job),
        review_call(job, &proposal, PolicyDecision::Deny),
        release_call(&[], true),
        overlay_clear_call(true, 0),
    ];
    assert_eq!(fixture.calls(), denied_cleanup);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert!(fixture.overlay.is_empty());

    assert_eq!(fixture.runtime.resume_job(job), Ok(()));
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert!(fixture.runtime.input().is_active());
    assert_eq!(
        fixture.calls(),
        denied_cleanup,
        "resuming a waiting job must not bypass the recorded denial"
    );

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Denied)
    );
    let mut expected = denied_cleanup.clone();
    expected.extend([
        guard_call(ActionCheckpoint::BeforeReview, job),
        review_call(job, &proposal, PolicyDecision::Deny),
        release_call(&[], true),
        overlay_clear_call(true, 0),
    ]);
    assert_eq!(fixture.calls(), expected);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);
    assert!(fixture.runtime.input().controller().executed.is_empty());
}

#[test]
fn revocation_is_rechecked_before_every_action_and_regrant_is_required() {
    let mut fixture = Fixture::new(RecordingInput::new(Rc::new(RefCell::new(Vec::new()))));
    fixture.overlay.seed(&cue());
    let job = fixture.start("click Settings once");
    let proposal = click();
    fixture.grant(job, &proposal);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    let mut expected = vec![
        guard_call(ActionCheckpoint::BeforeReview, job),
        review_call(job, &proposal, PolicyDecision::Allow),
        guard_call(ActionCheckpoint::BeforeExecution, job),
        review_call(job, &proposal, PolicyDecision::Allow),
        execute_call(&proposal),
    ];
    assert_eq!(fixture.calls(), expected);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
    assert!(fixture.runtime.input().is_active());
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert_eq!(fixture.overlay.len(), 1);

    fixture.revoke(job, &proposal);
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Denied)
    );
    let denied_cleanup = vec![
        guard_call(ActionCheckpoint::BeforeReview, job),
        review_call(job, &proposal, PolicyDecision::Deny),
        release_call(&[], true),
        overlay_clear_call(true, 0),
    ];
    expected.extend(denied_cleanup.clone());
    assert_eq!(fixture.calls(), expected);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()],
        "the revoked action must not execute again"
    );
    assert!(fixture.overlay.is_empty());

    assert_eq!(fixture.runtime.resume_job(job), Ok(()));
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(
        fixture.calls(),
        expected,
        "explicit resume must not execute or erase the revocation"
    );
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Denied)
    );
    expected.extend(denied_cleanup);
    assert_eq!(fixture.calls(), expected);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);

    fixture.grant(job, &proposal);
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Allow);
    assert_eq!(fixture.runtime.resume_job(job), Ok(()));
    assert_eq!(
        fixture.calls(),
        expected,
        "resume alone must not execute or synthesize permission"
    );
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    expected.extend([
        guard_call(ActionCheckpoint::BeforeReview, job),
        review_call(job, &proposal, PolicyDecision::Allow),
        guard_call(ActionCheckpoint::BeforeExecution, job),
        review_call(job, &proposal, PolicyDecision::Allow),
        execute_call(&proposal),
    ]);
    assert_eq!(fixture.calls(), expected);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone(), proposal.0.clone()]
    );
}

#[test]
fn confirmation_cleanup_failure_keeps_stopping_instead_of_acknowledging_wait_or_resume() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture =
        Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held).failing_release(1));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("click Settings");
    let proposal = click();

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::Cleanup {
            policy: None,
            errors: input_cleanup_errors(),
        })
    );
    assert_eq!(
        fixture.calls(),
        vec![
            mic_start_call(),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call(job, &proposal, PolicyDecision::NeedsConfirmation),
            release_call(&backend_held, false),
            mic_cancel_call(true),
            overlay_clear_call(true, 0),
            Call::EndJob(job),
        ]
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopping
    );
    assert_ne!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert!(!fixture.runtime.speech().capture().is_capturing());
    assert!(fixture.overlay.is_empty());
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);
    assert_eq!(
        fixture
            .ledger
            .borrow_mut()
            .grant_action(job, proposal.clone(), fixture.current_scope()),
        Err(AuthorizationError::JobEnded)
    );

    let while_stopping = fixture.calls();
    assert_eq!(
        fixture.runtime.resume_job(job),
        Err(RuntimeError::Transition(TransitionError {
            from: JobStatus::Stopping,
            to: JobStatus::Running,
            kind: TransitionErrorKind::InvalidTransition,
        }))
    );
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::Stopping,
        })
    );
    assert_eq!(fixture.calls(), while_stopping);
    assert!(fixture.runtime.input().release_pending());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert!(fixture.runtime.input().controller().executed.is_empty());

    assert_eq!(fixture.runtime.stop(job), Ok(()));
    assert_eq!(
        fixture.effects(),
        vec![
            mic_start_call(),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call(job, &proposal, PolicyDecision::NeedsConfirmation),
            release_call(&backend_held, false),
            mic_cancel_call(true),
            overlay_clear_call(true, 0),
            release_call(&backend_held, true),
        ],
        "retry must release input and must not repeat confirmed microphone or overlay cleanup"
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(fixture.runtime.active_job(), None);
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert_eq!(
        fixture.runtime.speech().capture().calls(),
        &[MockCaptureCall::Start, MockCaptureCall::Cancel]
    );
    assert!(fixture.overlay.is_empty());
}

#[test]
fn stop_release_failures_keep_stopping_and_block_resume_actions_and_queued_start() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture =
        Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held).failing_release(2));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("click Settings");
    let queued = fixture
        .runtime
        .submit(request("queued work"))
        .expect("queueing while a job is running should succeed");
    let next = fixture
        .runtime
        .submit(request("later work"))
        .expect("queueing a second job should succeed");
    let proposal = click();
    fixture.grant(job, &proposal);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(
        fixture.runtime.job(queued).unwrap().status(),
        JobStatus::Queued
    );
    assert_eq!(
        fixture.runtime.job(next).unwrap().status(),
        JobStatus::Queued
    );
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );

    assert_eq!(
        fixture.runtime.stop(job),
        Err(RuntimeError::CleanupFailed {
            job_id: Some(job),
            errors: input_cleanup_errors(),
        })
    );
    let first_effects = vec![
        mic_start_call(),
        guard_call(ActionCheckpoint::BeforeReview, job),
        review_call(job, &proposal, PolicyDecision::Allow),
        guard_call(ActionCheckpoint::BeforeExecution, job),
        review_call(job, &proposal, PolicyDecision::Allow),
        execute_call(&proposal),
        release_call(&backend_held, false),
        mic_cancel_call(true),
        overlay_clear_call(true, 0),
    ];
    assert_eq!(fixture.effects(), first_effects);
    let after_first_failure = fixture.calls();
    let end_position = after_first_failure
        .iter()
        .position(|call| call == &Call::EndJob(job))
        .expect("entering Stopping must end job permissions");
    let release_position = after_first_failure
        .iter()
        .position(|call| matches!(call, &Call::ReleaseAll { .. }))
        .expect("stop must attempt to release input");
    assert!(
        end_position < release_position,
        "permissions must be closed before the uncertain cleanup attempt"
    );

    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopping
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert_eq!(
        fixture.runtime.job(queued).unwrap().status(),
        JobStatus::Queued
    );
    assert_eq!(
        fixture.runtime.job(next).unwrap().status(),
        JobStatus::Queued
    );
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert_eq!(
        fixture.runtime.speech().capture().calls(),
        &[MockCaptureCall::Start, MockCaptureCall::Cancel]
    );
    assert!(fixture.overlay.is_empty());
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);
    assert_eq!(
        fixture
            .ledger
            .borrow_mut()
            .grant_action(job, proposal.clone(), fixture.current_scope()),
        Err(AuthorizationError::JobEnded)
    );

    let while_stopping = fixture.calls();
    assert_eq!(
        fixture.runtime.resume_job(job),
        Err(RuntimeError::Transition(TransitionError {
            from: JobStatus::Stopping,
            to: JobStatus::Running,
            kind: TransitionErrorKind::InvalidTransition,
        }))
    );
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::Stopping,
        })
    );
    assert_eq!(
        fixture.runtime.start_next(),
        Err(RuntimeError::ActiveJob(job))
    );
    assert_eq!(fixture.calls(), while_stopping);
    assert!(fixture.runtime.input().release_pending());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );

    // Cancellation of queued work must not release the active job's input,
    // clear its pending release, or resume it.
    assert_eq!(fixture.runtime.stop(queued), Ok(()));
    let after_queued_cancel = fixture.calls();
    assert_eq!(after_queued_cancel.last(), Some(&Call::EndJob(queued)));
    assert_eq!(
        fixture.runtime.job(queued).unwrap().status(),
        JobStatus::Cancelled
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopping
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert_eq!(fixture.effects(), first_effects);
    assert!(fixture.runtime.input().release_pending());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert_eq!(fixture.decision(queued, &proposal), PolicyDecision::Deny);

    assert_eq!(
        fixture.runtime.stop(job),
        Err(RuntimeError::CleanupFailed {
            job_id: Some(job),
            errors: input_cleanup_errors(),
        })
    );
    let mut two_failures = first_effects.clone();
    two_failures.push(release_call(&backend_held, false));
    assert_eq!(
        fixture.effects(),
        two_failures,
        "a second failed stop must retry input only, not confirmed stages"
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopping
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert_eq!(
        fixture.runtime.job(next).unwrap().status(),
        JobStatus::Queued
    );
    assert!(fixture.runtime.input().release_pending());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert!(fixture.overlay.is_empty());

    assert_eq!(fixture.runtime.stop(job), Ok(()));
    let mut stopped_effects = two_failures.clone();
    stopped_effects.push(release_call(&backend_held, true));
    assert_eq!(
        fixture.effects(),
        stopped_effects,
        "only a successful release may complete stop and clear backend holds"
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(fixture.runtime.active_job(), None);
    assert_eq!(
        fixture.runtime.job(queued).unwrap().status(),
        JobStatus::Cancelled
    );
    assert_eq!(
        fixture.runtime.job(next).unwrap().status(),
        JobStatus::Queued
    );
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );

    let stopped_log = fixture.calls();
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::Stopped,
        })
    );
    assert_eq!(
        fixture.runtime.resume_job(job),
        Err(RuntimeError::JobEnded(job))
    );
    assert_eq!(fixture.calls(), stopped_log);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(fixture.runtime.active_job(), None);
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );

    assert_eq!(fixture.runtime.start_next(), Ok(Some(next)));
    assert_eq!(fixture.runtime.active_job(), Some(next));
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(
        fixture.runtime.job(next).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(fixture.runtime.input().state(), InputState::Active);
    assert_eq!(fixture.calls(), stopped_log);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::Stopped,
        })
    );
    assert_eq!(fixture.calls(), stopped_log);
    assert_eq!(
        fixture.decision(next, &proposal),
        PolicyDecision::NeedsConfirmation
    );

    assert_eq!(
        fixture.runtime.perform_action(next, proposal.clone()),
        Ok(ActionOutcome::NeedsConfirmation)
    );
    let mut after_next_confirmation = stopped_effects.clone();
    after_next_confirmation.extend([
        guard_call(ActionCheckpoint::BeforeReview, next),
        review_call(next, &proposal, PolicyDecision::NeedsConfirmation),
        release_call(&[], true),
        overlay_clear_call(true, 0),
    ]);
    assert_eq!(fixture.effects(), after_next_confirmation);
    assert_eq!(
        fixture.runtime.job(next).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()],
        "the stopped job's approval must not leak into a fresh job"
    );
}

#[test]
fn shutdown_with_failed_release_closes_admission_and_never_resumes_or_acknowledges_stop_early() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture =
        Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held).failing_release(1));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let active = fixture.start("click Settings");
    let cancelled = fixture
        .runtime
        .submit(request("queued work"))
        .expect("queueing while a job is running should succeed");
    let cancelled_next = fixture
        .runtime
        .submit(request("more queued work"))
        .expect("queueing a second job should succeed");
    let proposal = click();
    fixture.grant(active, &proposal);

    assert_eq!(
        fixture.runtime.shutdown(),
        Err(RuntimeError::CleanupFailed {
            job_id: Some(active),
            errors: input_cleanup_errors(),
        })
    );
    let first_effects = vec![
        mic_start_call(),
        release_call(&backend_held, false),
        mic_cancel_call(true),
        overlay_clear_call(true, 0),
    ];
    assert_eq!(fixture.effects(), first_effects);

    let after_failed_shutdown = fixture.calls();
    let end_position = after_failed_shutdown
        .iter()
        .position(|call| call == &Call::EndJob(active))
        .expect("shutdown must end active job permissions");
    let release_position = after_failed_shutdown
        .iter()
        .position(|call| matches!(call, &Call::ReleaseAll { .. }))
        .expect("shutdown must attempt to release input");
    assert!(end_position < release_position);
    for job_id in [active, cancelled, cancelled_next] {
        assert!(
            after_failed_shutdown
                .iter()
                .any(|call| call == &Call::EndJob(job_id)),
            "shutdown must end permissions for job {}",
            job_id.0
        );
        assert_eq!(fixture.decision(job_id, &proposal), PolicyDecision::Deny);
        assert_eq!(
            fixture.ledger.borrow_mut().grant_action(
                job_id,
                proposal.clone(),
                fixture.current_scope()
            ),
            Err(AuthorizationError::JobEnded)
        );
    }

    assert!(fixture.runtime.is_closed());
    assert!(!fixture.runtime.is_accepting());
    assert_eq!(fixture.runtime.active_job(), Some(active));
    assert_eq!(
        fixture.runtime.job(active).unwrap().status(),
        JobStatus::Stopping
    );
    assert_ne!(
        fixture.runtime.job(active).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(
        fixture.runtime.job(cancelled).unwrap().status(),
        JobStatus::Cancelled
    );
    assert_eq!(
        fixture.runtime.job(cancelled_next).unwrap().status(),
        JobStatus::Cancelled
    );
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert!(!fixture.runtime.speech().capture().is_capturing());
    assert_eq!(
        fixture.runtime.speech().capture().calls(),
        &[MockCaptureCall::Start, MockCaptureCall::Cancel]
    );
    assert!(fixture.overlay.is_empty());

    let frozen = fixture.calls();
    assert_eq!(
        fixture.runtime.submit(request("late request")),
        Err(RuntimeError::Closed)
    );
    assert_eq!(fixture.runtime.start_next(), Err(RuntimeError::Closed));
    assert_eq!(
        fixture.runtime.resume_job(active),
        Err(RuntimeError::Closed)
    );
    assert_eq!(
        fixture.runtime.perform_action(active, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: active,
            status: JobStatus::Stopping,
        })
    );
    assert_eq!(
        fixture.runtime.perform_action(cancelled, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: cancelled,
            status: JobStatus::Cancelled,
        })
    );
    assert_eq!(
        fixture.runtime.start_listening(),
        Err(VoiceError::Unavailable)
    );
    assert_eq!(
        fixture.runtime.finish_listening(),
        Err(VoiceError::Unavailable)
    );
    assert_eq!(fixture.runtime.jobs().len(), 3);
    assert_eq!(fixture.calls(), frozen);
    assert!(fixture.runtime.input().release_pending());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);

    assert_eq!(fixture.runtime.shutdown(), Ok(()));
    let mut completed_effects = first_effects.clone();
    completed_effects.push(release_call(&backend_held, true));
    assert_eq!(
        fixture.effects(),
        completed_effects,
        "shutdown retry must release input without repeating confirmed cleanup"
    );
    assert!(fixture.runtime.is_closed());
    assert!(!fixture.runtime.is_accepting());
    assert_eq!(fixture.runtime.active_job(), None);
    assert_eq!(
        fixture.runtime.job(active).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(
        fixture.runtime.job(cancelled).unwrap().status(),
        JobStatus::Cancelled
    );
    assert_eq!(
        fixture.runtime.job(cancelled_next).unwrap().status(),
        JobStatus::Cancelled
    );
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert_eq!(
        fixture.runtime.speech().capture().calls(),
        &[MockCaptureCall::Start, MockCaptureCall::Cancel]
    );
    assert!(fixture.overlay.is_empty());

    let settled = fixture.calls();
    let settled_effects = fixture.effects();
    assert_eq!(
        fixture.runtime.perform_action(active, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: active,
            status: JobStatus::Stopped,
        })
    );
    assert_eq!(
        fixture.runtime.perform_action(cancelled, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: cancelled,
            status: JobStatus::Cancelled,
        })
    );
    assert_eq!(
        fixture.runtime.resume_job(active),
        Err(RuntimeError::Closed)
    );
    assert_eq!(fixture.runtime.start_next(), Err(RuntimeError::Closed));
    assert_eq!(
        fixture.runtime.submit(request("late request")),
        Err(RuntimeError::Closed)
    );
    assert_eq!(
        fixture.runtime.start_listening(),
        Err(VoiceError::Unavailable)
    );
    assert_eq!(
        fixture.runtime.finish_listening(),
        Err(VoiceError::Unavailable)
    );
    assert_eq!(fixture.runtime.stop(active), Ok(()));
    assert_eq!(fixture.runtime.stop(cancelled), Ok(()));
    assert_eq!(fixture.calls(), settled);
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert!(fixture.runtime.input().controller().executed.is_empty());

    assert_eq!(fixture.runtime.shutdown(), Ok(()));
    assert_eq!(
        fixture.effects(),
        settled_effects,
        "repeated successful shutdown must not touch input, microphone, or overlay again"
    );
    assert!(fixture.runtime.is_closed());
    assert!(!fixture.runtime.is_accepting());
    assert_eq!(
        fixture.runtime.job(active).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(
        fixture.runtime.job(cancelled).unwrap().status(),
        JobStatus::Cancelled
    );
}

#[test]
fn malformed_proposals_fail_validation_before_permission_review_or_cleanup() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("malformed action");
    let after_start = fixture.calls();
    assert_eq!(after_start, vec![mic_start_call()]);

    let malformed = [
        (
            ActionProposal(InputAction::PressKey {
                key: KeyName(String::new()),
                modifiers: Vec::new(),
            }),
            InputValidationError::EmptyKeyName,
        ),
        (
            ActionProposal(InputAction::PressKey {
                key: KeyName("Enter".to_owned()),
                modifiers: vec![Modifier::Control, Modifier::Control],
            }),
            InputValidationError::DuplicateModifier(Modifier::Control),
        ),
        (
            ActionProposal(InputAction::TypeText {
                text: String::new(),
            }),
            InputValidationError::EmptyText,
        ),
    ];

    for (proposal, expected_error) in malformed {
        assert_eq!(
            fixture.runtime.perform_action(job, proposal.clone()),
            Err(ActionError::Input(InputError::Invalid(expected_error))),
            "malformed input must fail validation"
        );
        assert_eq!(
            fixture.calls(),
            after_start,
            "validation failure must not review policy or clean up resources"
        );
        assert_eq!(
            fixture.runtime.job(job).unwrap().status(),
            JobStatus::Running
        );
        assert_eq!(fixture.runtime.active_job(), Some(job));
        assert_eq!(fixture.runtime.input().state(), InputState::Active);
        assert!(fixture.runtime.input().is_active());
        assert!(!fixture.runtime.input().release_pending());
        assert!(fixture.runtime.input().held_inputs().is_empty());
        assert_eq!(fixture.runtime.input().controller().held, backend_held);
        assert!(fixture.runtime.input().controller().executed.is_empty());
        assert_eq!(fixture.runtime.speech_state(), SpeechState::Listening);
        assert!(fixture.runtime.speech().capture().is_capturing());
        assert_eq!(
            fixture.runtime.speech().capture().calls(),
            &[MockCaptureCall::Start]
        );
        assert_eq!(fixture.overlay.len(), 1);
        assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);
        assert_eq!(
            fixture
                .ledger
                .borrow_mut()
                .grant_action(job, proposal, fixture.current_scope()),
            Err(AuthorizationError::IncompleteAction)
        );
        assert_eq!(fixture.calls(), after_start);
    }

    // Rejecting malformed input must not bypass permission checks for valid
    // proposals afterward.
    let valid = click();
    assert_eq!(
        fixture.runtime.perform_action(job, valid.clone()),
        Ok(ActionOutcome::NeedsConfirmation)
    );
    let mut expected = after_start;
    expected.extend([
        guard_call(ActionCheckpoint::BeforeReview, job),
        review_call(job, &valid, PolicyDecision::NeedsConfirmation),
        release_call(&backend_held, true),
        mic_cancel_call(true),
        overlay_clear_call(true, 0),
    ]);
    assert_eq!(fixture.calls(), expected);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert!(fixture.overlay.is_empty());
}

#[test]
fn input_failure_preserves_pending_cleanup_errors_and_retries_only_pending_stages() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(
        RecordingInput::holding(Rc::clone(&log), &backend_held)
            .failing_execute(1, &[])
            .failing_release(2),
    );
    fixture.overlay.seed(&cue());
    fixture.overlay.fail_next_clear();
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.grant(job, &proposal);

    let expected_cleanup: CleanupErrors<InputFault, MockAudioError, MockOverlayError> =
        CleanupErrors {
            input: Some(InputError::Release(InputFault::Release)),
            speech: None,
            overlay: Some(MockOverlayError::Unavailable),
        };
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::CleanupAfterInput {
            input: InputError::ControllerRelease {
                execute: InputFault::Execute,
                release: InputFault::Release,
            },
            errors: expected_cleanup,
        }),
        "cleanup failures after an input error must not be discarded"
    );
    assert_eq!(
        fixture.calls(),
        vec![
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call(job, &proposal, PolicyDecision::Allow),
            guard_call(ActionCheckpoint::BeforeExecution, job),
            review_call(job, &proposal, PolicyDecision::Allow),
            Call::Execute {
                action: proposal.0.clone(),
                succeeded: false,
            },
            release_call(&backend_held, false),
            Call::EndJob(job),
            release_call(&backend_held, false),
            overlay_clear_call(false, 1),
        ]
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopping
    );
    assert_ne!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(fixture.runtime.input().release_pending());
    assert_eq!(
        fixture.runtime.input().held_inputs(),
        &[HeldInput::MouseButton(MouseButton::Left)]
    );
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert_eq!(fixture.overlay.len(), 1);
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);
    assert_eq!(
        fixture
            .ledger
            .borrow_mut()
            .grant_action(job, proposal.clone(), fixture.current_scope()),
        Err(AuthorizationError::JobEnded)
    );

    let before_retry = fixture.effects();
    let before_retry_calls = fixture.calls();
    assert_eq!(
        fixture.runtime.resume_job(job),
        Err(RuntimeError::Transition(TransitionError {
            from: JobStatus::Stopping,
            to: JobStatus::Running,
            kind: TransitionErrorKind::InvalidTransition,
        }))
    );
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::Stopping,
        })
    );
    assert_eq!(fixture.calls(), before_retry_calls);
    assert_eq!(fixture.effects(), before_retry);

    assert_eq!(fixture.runtime.stop(job), Ok(()));
    let mut expected_effects = before_retry;
    expected_effects.extend([
        release_call(&backend_held, true),
        overlay_clear_call(true, 0),
    ]);
    assert_eq!(
        fixture.effects(),
        expected_effects,
        "retry must release pending input and clear pending overlay without repeating confirmed stages"
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(fixture.runtime.active_job(), None);
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()],
        "the failed action must never be retried automatically"
    );
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert!(fixture.overlay.is_empty());

    let settled = fixture.calls();
    assert_eq!(fixture.runtime.stop(job), Ok(()));
    assert_eq!(fixture.calls(), settled);
}

/// A guard/policy block must leave the job waiting only after input, speech,
/// and overlay cleanup were all confirmed, with no input executed.
fn assert_blocked_waiting_clean(fixture: &Fixture, job: JobId) {
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert_eq!(
        fixture.runtime.input().state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().held_inputs().is_empty());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert!(!fixture.runtime.speech().capture().is_capturing());
    assert!(fixture.overlay.is_empty());
}

#[test]
fn fresh_matching_evidence_allows_one_execution_after_review_recheck_and_rereview() {
    let mut fixture = Fixture::new(RecordingInput::new(Rc::new(RefCell::new(Vec::new()))));
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.grant(job, &proposal);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    assert_eq!(
        fixture.calls(),
        vec![
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call(job, &proposal, PolicyDecision::Allow),
            guard_call(ActionCheckpoint::BeforeExecution, job),
            review_call(job, &proposal, PolicyDecision::Allow),
            execute_call(&proposal),
        ],
        "fresh evidence and a second permission review must sit between the first review and execution"
    );
    let observations = fixture.guard_observations();
    assert_eq!(observations.len(), 2);
    assert_eq!(observations[0].checkpoint, ActionCheckpoint::BeforeReview);
    assert_eq!(observations[0].job_id, job);
    assert_eq!(observations[0].previous_revision, None);
    assert_eq!(observations[0].returned_revision, Some(1));
    assert_eq!(observations[0].response, GuardResponse::Fresh);
    assert_eq!(
        observations[1].checkpoint,
        ActionCheckpoint::BeforeExecution
    );
    assert_eq!(observations[1].job_id, job);
    assert_eq!(observations[1].previous_revision, Some(1));
    assert_eq!(observations[1].returned_revision, Some(2));
    assert_eq!(observations[1].response, GuardResponse::Fresh);

    assert_eq!(fixture.review_count(), 2);
    assert_eq!(fixture.execute_count(), 1);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert!(fixture
        .calls()
        .iter()
        .all(|call| !matches!(call, Call::ReleaseAll { .. })));
}

#[test]
fn missing_or_failed_guard_evidence_blocks_without_review_or_execution() {
    let cases: [(Vec<GuardResponse>, GuardError<GuardFault>, usize, usize); 3] = [
        (
            vec![GuardResponse::Unavailable],
            GuardError::Evidence(ActionBlock::MissingEvidence),
            0,
            1,
        ),
        (
            vec![GuardResponse::Fresh, GuardResponse::Unavailable],
            GuardError::Evidence(ActionBlock::MissingEvidence),
            1,
            2,
        ),
        (
            vec![GuardResponse::Fail],
            GuardError::Adapter(GuardFault::Observe),
            0,
            1,
        ),
    ];

    for (script, expected_error, expected_reviews, expected_observations) in cases {
        let log: CallLog = Rc::new(RefCell::new(Vec::new()));
        let backend_held = leftover_holds();
        let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
        fixture.overlay.seed(&cue());
        assert_eq!(fixture.runtime.start_listening(), Ok(()));
        let job = fixture.start("click Settings");
        let proposal = click();
        fixture.grant(job, &proposal);
        fixture.script_guard(script);

        assert_eq!(
            fixture.runtime.perform_action(job, proposal.clone()),
            Err(ActionError::Guard(expected_error))
        );
        assert_eq!(fixture.guard_observations().len(), expected_observations);
        assert_eq!(fixture.review_count(), expected_reviews);
        assert_eq!(fixture.execute_count(), 0);
        assert_blocked_waiting_clean(&fixture, job);
    }
}

#[test]
fn stale_evidence_at_either_checkpoint_blocks_execution() {
    for (script, expected_observations, expected_reviews) in [
        (vec![GuardResponse::Stale], 1usize, 0usize),
        (vec![GuardResponse::Fresh, GuardResponse::Stale], 2, 1),
    ] {
        let log: CallLog = Rc::new(RefCell::new(Vec::new()));
        let backend_held = leftover_holds();
        let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
        fixture.overlay.seed(&cue());
        assert_eq!(fixture.runtime.start_listening(), Ok(()));
        let job = fixture.start("click Settings");
        let proposal = click();
        fixture.grant(job, &proposal);
        fixture.script_guard(script);

        assert_eq!(
            fixture.runtime.perform_action(job, proposal.clone()),
            Err(ActionError::Guard(GuardError::Evidence(
                ActionBlock::StaleEvidence
            )))
        );
        let observations = fixture.guard_observations();
        assert_eq!(observations.len(), expected_observations);
        assert_eq!(fixture.review_count(), expected_reviews);
        assert_eq!(fixture.execute_count(), 0);
        if expected_observations == 1 {
            // A zero revision is not fresh even on the first observation.
            assert_eq!(observations[0].returned_revision, Some(0));
        } else {
            // The recheck replayed the reviewed revision instead of advancing.
            assert_eq!(observations[0].returned_revision, Some(1));
            assert_eq!(observations[1].previous_revision, Some(1));
            assert_eq!(observations[1].returned_revision, Some(1));
        }
        assert_blocked_waiting_clean(&fixture, job);
    }
}

#[test]
fn changed_evidence_after_review_blocks_execution() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.grant(job, &proposal);
    fixture.script_guard([GuardResponse::Fresh, GuardResponse::ChangedTargetState]);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::Guard(GuardError::Evidence(
            ActionBlock::TargetStateChanged
        )))
    );
    assert_eq!(fixture.review_count(), 1);
    assert_eq!(fixture.execute_count(), 0);
    let observations = fixture.guard_observations();
    assert_eq!(observations.len(), 2);
    assert_eq!(
        observations[1].checkpoint,
        ActionCheckpoint::BeforeExecution
    );
    assert_eq!(observations[1].previous_revision, Some(1));
    assert_eq!(observations[1].returned_revision, Some(2));
    assert_blocked_waiting_clean(&fixture, job);
}

#[test]
fn focus_loss_or_unknown_focus_at_either_checkpoint_blocks_execution() {
    let cases = [
        (vec![GuardResponse::FocusLost], ActionBlock::FocusLost),
        (vec![GuardResponse::FocusUnknown], ActionBlock::FocusUnknown),
        (
            vec![GuardResponse::Fresh, GuardResponse::FocusLost],
            ActionBlock::FocusLost,
        ),
        (
            vec![GuardResponse::Fresh, GuardResponse::FocusUnknown],
            ActionBlock::FocusUnknown,
        ),
    ];

    for (script, expected_block) in cases {
        let expected_reviews = if script.len() == 2 { 1 } else { 0 };
        let log: CallLog = Rc::new(RefCell::new(Vec::new()));
        let backend_held = leftover_holds();
        let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
        fixture.overlay.seed(&cue());
        assert_eq!(fixture.runtime.start_listening(), Ok(()));
        let job = fixture.start("click Settings");
        let proposal = click();
        fixture.grant(job, &proposal);
        fixture.script_guard(script);

        assert_eq!(
            fixture.runtime.perform_action(job, proposal.clone()),
            Err(ActionError::Guard(GuardError::Evidence(expected_block)))
        );
        assert_eq!(fixture.review_count(), expected_reviews);
        assert_eq!(fixture.execute_count(), 0);
        assert_blocked_waiting_clean(&fixture, job);
    }
}

#[test]
fn changed_target_or_topology_after_review_blocks_execution() {
    for (response, expected_block) in [
        (GuardResponse::ChangedTarget, ActionBlock::TargetChanged),
        (GuardResponse::ChangedTopology, ActionBlock::TopologyChanged),
    ] {
        let log: CallLog = Rc::new(RefCell::new(Vec::new()));
        let backend_held = leftover_holds();
        let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
        fixture.overlay.seed(&cue());
        assert_eq!(fixture.runtime.start_listening(), Ok(()));
        let job = fixture.start("click Settings");
        let proposal = click();
        fixture.grant(job, &proposal);
        fixture.script_guard([GuardResponse::Fresh, response]);

        assert_eq!(
            fixture.runtime.perform_action(job, proposal.clone()),
            Err(ActionError::Guard(GuardError::Evidence(expected_block)))
        );
        assert_eq!(fixture.review_count(), 1);
        assert_eq!(fixture.execute_count(), 0);
        assert_blocked_waiting_clean(&fixture, job);
    }
}

#[test]
fn evidence_for_another_job_or_proposal_is_rejected_before_policy_review() {
    let wrong_job_block = ActionBlock::EvidenceForAnotherJob {
        expected: JobId(1),
        observed: JobId(101),
    };
    for (response, expected_block) in [
        (GuardResponse::WrongJob, wrong_job_block),
        (
            GuardResponse::WrongProposal,
            ActionBlock::EvidenceForAnotherAction,
        ),
    ] {
        let log: CallLog = Rc::new(RefCell::new(Vec::new()));
        let backend_held = leftover_holds();
        let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
        fixture.overlay.seed(&cue());
        assert_eq!(fixture.runtime.start_listening(), Ok(()));
        let job = fixture.start("click Settings");
        let proposal = click();
        fixture.grant(job, &proposal);
        fixture.script_guard([response]);

        assert_eq!(
            fixture.runtime.perform_action(job, proposal.clone()),
            Err(ActionError::Guard(GuardError::Evidence(expected_block)))
        );
        assert_eq!(fixture.review_count(), 0);
        assert_eq!(fixture.execute_count(), 0);
        assert_blocked_waiting_clean(&fixture, job);
    }
}

#[test]
fn permission_revoked_between_review_and_execution_blocks_execution() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.grant(job, &proposal);
    fixture.revoke_on_recheck(job, &proposal);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Denied)
    );
    assert_eq!(
        fixture.calls(),
        vec![
            mic_start_call(),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call(job, &proposal, PolicyDecision::Allow),
            guard_call(ActionCheckpoint::BeforeExecution, job),
            review_call(job, &proposal, PolicyDecision::Deny),
            release_call(&backend_held, true),
            mic_cancel_call(true),
            overlay_clear_call(true, 0),
        ],
        "a withdrawal during the fresh-evidence recheck must be caught by the second review"
    );
    assert_eq!(fixture.guard_observations().len(), 2);
    assert_eq!(fixture.review_count(), 2);
    assert_eq!(fixture.execute_count(), 0);
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);
    assert_blocked_waiting_clean(&fixture, job);
}

#[test]
fn untrusted_review_claim_without_a_pending_runtime_review_never_executes() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("click Settings");
    let proposal = click();
    let forged = ReviewedAction {
        job_id: job,
        proposal: proposal.clone(),
        evidence: ActionEvidence {
            job_id: job,
            proposal: proposal.clone(),
            revision: 1,
            target: ActionTarget {
                window: WindowId(7),
                display: DisplayId(3),
            },
            topology_revision: 1,
            target_revision: 1,
            focus: FocusObservation::Focused,
        },
    };

    assert_eq!(
        fixture.runtime.execute_reviewed_action(forged),
        Err(ActionError::Guard(GuardError::Evidence(
            ActionBlock::UntrustedReview
        )))
    );
    assert_eq!(
        fixture.calls(),
        vec![
            mic_start_call(),
            release_call(&backend_held, true),
            mic_cancel_call(true),
            overlay_clear_call(true, 0),
        ],
        "an untrusted ticket must not cause a guard observation, policy review, or execution"
    );
    assert_eq!(fixture.review_count(), 0);
    assert_eq!(fixture.execute_count(), 0);
    assert_blocked_waiting_clean(&fixture, job);
}

#[test]
fn mismatched_and_replayed_review_tickets_never_execute() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.grant(job, &proposal);

    let reviewed = match fixture.runtime.review_action(job, proposal.clone()) {
        Ok(ActionReviewOutcome::Reviewed(reviewed)) => reviewed,
        other => panic!("expected a runtime-issued review ticket, got {:?}", other),
    };
    assert_eq!(
        fixture.calls(),
        vec![
            mic_start_call(),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call(job, &proposal, PolicyDecision::Allow),
        ]
    );
    assert_eq!(fixture.execute_count(), 0);

    let mut mismatched = reviewed.clone();
    mismatched.proposal = ActionProposal(InputAction::TypeText {
        text: "different action".to_owned(),
    });
    assert_eq!(
        fixture.runtime.execute_reviewed_action(mismatched),
        Err(ActionError::Guard(GuardError::Evidence(
            ActionBlock::ReviewMismatch
        )))
    );
    assert_eq!(fixture.execute_count(), 0);
    assert_blocked_waiting_clean(&fixture, job);
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::WaitingForUser,
        }),
        "a rejected claim must not leave an executable review behind"
    );

    // A genuine ticket is single-use even after a successful execution.
    let mut replay = Fixture::new(RecordingInput::new(Rc::new(RefCell::new(Vec::new()))));
    let replay_job = replay.start("click Settings again");
    let replay_proposal = click();
    replay.grant(replay_job, &replay_proposal);
    let reviewed = match replay
        .runtime
        .review_action(replay_job, replay_proposal.clone())
    {
        Ok(ActionReviewOutcome::Reviewed(reviewed)) => reviewed,
        other => panic!("expected a runtime-issued review ticket, got {:?}", other),
    };
    assert_eq!(
        replay.runtime.execute_reviewed_action(reviewed.clone()),
        Ok(ActionOutcome::Executed)
    );
    assert_eq!(
        replay.runtime.execute_reviewed_action(reviewed),
        Err(ActionError::Guard(GuardError::Evidence(
            ActionBlock::UntrustedReview
        )))
    );
    assert_eq!(replay.execute_count(), 1);
    assert_eq!(
        replay.runtime.input().controller().executed,
        vec![replay_proposal.0.clone()]
    );
    assert_eq!(
        replay.runtime.job(replay_job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert!(!replay.runtime.input().is_active());
    assert_eq!(replay.runtime.speech_state(), SpeechState::Idle);
    assert!(replay.overlay.is_empty());
}

#[test]
fn guard_block_with_failed_cleanup_keeps_stopping_and_retries_only_pending_release() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture =
        Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held).failing_release(1));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.grant(job, &proposal);
    fixture.script_guard([GuardResponse::Fresh, GuardResponse::FocusLost]);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::CleanupAfterGuard {
            guard: GuardError::Evidence(ActionBlock::FocusLost),
            errors: input_cleanup_errors(),
        })
    );
    assert_eq!(
        fixture.calls(),
        vec![
            mic_start_call(),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call(job, &proposal, PolicyDecision::Allow),
            guard_call(ActionCheckpoint::BeforeExecution, job),
            release_call(&backend_held, false),
            mic_cancel_call(true),
            overlay_clear_call(true, 0),
            Call::EndJob(job),
        ]
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopping
    );
    assert_eq!(fixture.runtime.active_job(), Some(job));
    assert!(fixture.runtime.input().release_pending());
    assert!(!fixture.runtime.input().is_active());
    assert_eq!(fixture.runtime.input().controller().held, backend_held);
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.decision(job, &proposal), PolicyDecision::Deny);
    assert_eq!(
        fixture
            .ledger
            .borrow_mut()
            .grant_action(job, proposal.clone(), fixture.current_scope()),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Err(ActionError::JobNotReady {
            job_id: job,
            status: JobStatus::Stopping,
        })
    );
    assert_eq!(fixture.execute_count(), 0);

    assert_eq!(fixture.runtime.stop(job), Ok(()));
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Stopped
    );
    assert_eq!(fixture.runtime.active_job(), None);
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert_eq!(
        fixture
            .effects()
            .iter()
            .filter(|call| matches!(call, Call::ReleaseAll { .. }))
            .count(),
        2,
        "the failed release must be retried once and no confirmed stage repeated"
    );
    assert_eq!(
        fixture
            .effects()
            .iter()
            .filter(|call| matches!(call, Call::OverlayClear { .. }))
            .count(),
        1
    );
    assert_eq!(
        fixture
            .effects()
            .iter()
            .filter(|call| matches!(call, Call::MicrophoneCancel { .. }))
            .count(),
        1
    );
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.execute_count(), 0);
}

/// P0 regression: the user authorizes while target A is current, then the
/// target becomes B before the review. The grant is bound to scope A, so even
/// though the guard reports B consistently at every checkpoint, the review
/// presented to policy names B and must not execute under A's grant.
#[test]
fn grant_while_target_a_is_current_does_not_authorize_stable_target_b() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.overlay.seed(&cue());
    fixture.set_guard_target(target(11, 3));
    let job = fixture.start("click Settings");
    let proposal = click();
    // The user grants the exact action while A is the current target scope.
    fixture.grant(job, &proposal);

    // B is current before this attempt starts and is reported consistently
    // at every checkpoint the runtime reaches.
    fixture.set_guard_target(target(22, 3));
    let result = fixture.runtime.perform_action(job, proposal.clone());

    let observations = fixture.guard_observations();
    assert!(!observations.is_empty());
    assert_eq!(observations[0].checkpoint, ActionCheckpoint::BeforeReview);
    for observation in &observations {
        assert_eq!(
            observation.target,
            Some(target(22, 3)),
            "the mock guard reports stable target B at every checkpoint"
        );
    }
    assert_eq!(
        result,
        Ok(ActionOutcome::NeedsConfirmation),
        "the scope-A grant must not execute the same proposal on target B; policy must ask"
    );
    let reviews: Vec<_> = fixture
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::ReviewAction {
                target, decision, ..
            } => Some((target, decision)),
            _ => None,
        })
        .collect();
    assert_eq!(
        reviews,
        vec![(
            Some(scope(target(22, 3))),
            PolicyDecision::NeedsConfirmation
        )],
        "policy must receive the observed B scope, not the stale A grant"
    );
    assert!(
        fixture.runtime.input().controller().executed.is_empty(),
        "no input may be sent to target B under A's authorization"
    );
    assert_eq!(fixture.execute_count(), 0);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert!(fixture.overlay.is_empty());
}

/// P0 regression with an observed authorization flow: the runtime has already
/// seen A and asked for permission, the user grants scope A, then B is current
/// before the next review. The grant for A must not authorize B.
#[test]
fn grant_for_observed_target_a_does_not_authorize_target_b_before_next_review() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.set_guard_target(target(11, 3));
    let job = fixture.start("click Settings");
    let proposal = click();

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::NeedsConfirmation)
    );
    let first_review = fixture.guard_observations();
    assert_eq!(first_review.len(), 1);
    assert_eq!(first_review[0].target, Some(target(11, 3)));
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );

    // The user authorizes the action that was reviewed under A.
    fixture.grant(job, &proposal);
    assert_eq!(fixture.runtime.resume_job(job), Ok(()));

    // Before the next review, the target changes to B.
    fixture.set_guard_target(target(22, 3));
    let result = fixture.runtime.perform_action(job, proposal.clone());

    let observations = fixture.guard_observations();
    assert_eq!(observations[0].target, Some(target(11, 3)));
    for observation in &observations[1..] {
        assert_eq!(
            observation.target,
            Some(target(22, 3)),
            "every post-change checkpoint reports target B"
        );
    }
    assert_eq!(
        result,
        Ok(ActionOutcome::NeedsConfirmation),
        "the scope-A grant must not execute on B; the changed scope requires confirmation"
    );
    let reviews: Vec<_> = fixture
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::ReviewAction {
                target, decision, ..
            } => Some((target, decision)),
            _ => None,
        })
        .collect();
    assert_eq!(
        reviews,
        vec![
            (
                Some(scope(target(11, 3))),
                PolicyDecision::NeedsConfirmation
            ),
            (
                Some(scope(target(22, 3))),
                PolicyDecision::NeedsConfirmation
            ),
        ],
        "each review must carry the scope observed at that review"
    );
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(fixture.execute_count(), 0);
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
}

#[test]
fn matching_target_still_executes_once_with_grant_and_checkpoints_aligned() {
    let mut fixture = Fixture::new(RecordingInput::new(Rc::new(RefCell::new(Vec::new()))));
    fixture.set_guard_target(target(11, 3));
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.grant(job, &proposal);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    assert_eq!(
        fixture.calls(),
        vec![
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call_in_scope(
                job,
                &proposal,
                Some(scope(target(11, 3))),
                PolicyDecision::Allow
            ),
            guard_call(ActionCheckpoint::BeforeExecution, job),
            review_call_in_scope(
                job,
                &proposal,
                Some(scope(target(11, 3))),
                PolicyDecision::Allow
            ),
            execute_call(&proposal),
        ],
        "both reviews must carry the matching observed scope and execute exactly once"
    );
    let observations = fixture.guard_observations();
    assert_eq!(observations.len(), 2);
    assert_eq!(observations[0].checkpoint, ActionCheckpoint::BeforeReview);
    assert_eq!(
        observations[1].checkpoint,
        ActionCheckpoint::BeforeExecution
    );
    assert_eq!(observations[0].target, Some(target(11, 3)));
    assert_eq!(observations[1].target, Some(target(11, 3)));
    assert_eq!(fixture.review_count(), 2);
    assert_eq!(fixture.execute_count(), 1);
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
}

#[test]
fn missing_target_scoped_grant_never_executes_and_retry_executes_once_after_grant() {
    let log: CallLog = Rc::new(RefCell::new(Vec::new()));
    let backend_held = leftover_holds();
    let mut fixture = Fixture::new(RecordingInput::holding(Rc::clone(&log), &backend_held));
    fixture.overlay.seed(&cue());
    assert_eq!(fixture.runtime.start_listening(), Ok(()));
    fixture.set_guard_target(target(11, 3));
    let job = fixture.start("click Settings");
    let proposal = click();

    // No grant exists for this observed target scope.
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::NeedsConfirmation)
    );
    assert_eq!(fixture.execute_count(), 0);
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(
        fixture.calls(),
        vec![
            mic_start_call(),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call_in_scope(
                job,
                &proposal,
                Some(scope(target(11, 3))),
                PolicyDecision::NeedsConfirmation
            ),
            release_call(&backend_held, true),
            mic_cancel_call(true),
            overlay_clear_call(true, 0),
        ]
    );
    assert!(!fixture.runtime.input().is_active());
    assert!(!fixture.runtime.input().release_pending());
    assert!(fixture.runtime.input().controller().held.is_empty());
    assert_eq!(fixture.runtime.speech_state(), SpeechState::Idle);
    assert!(fixture.overlay.is_empty());

    // An explicit grant for the observed scope plus an explicit resume lets a
    // retry execute exactly once.
    fixture.grant(job, &proposal);
    assert_eq!(fixture.runtime.resume_job(job), Ok(()));
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    assert_eq!(fixture.execute_count(), 1);
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::Running
    );
    assert_eq!(
        fixture.calls(),
        vec![
            mic_start_call(),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call_in_scope(
                job,
                &proposal,
                Some(scope(target(11, 3))),
                PolicyDecision::NeedsConfirmation
            ),
            release_call(&backend_held, true),
            mic_cancel_call(true),
            overlay_clear_call(true, 0),
            guard_call(ActionCheckpoint::BeforeReview, job),
            review_call_in_scope(
                job,
                &proposal,
                Some(scope(target(11, 3))),
                PolicyDecision::Allow
            ),
            guard_call(ActionCheckpoint::BeforeExecution, job),
            review_call_in_scope(
                job,
                &proposal,
                Some(scope(target(11, 3))),
                PolicyDecision::Allow
            ),
            execute_call(&proposal),
        ],
        "one denial, one matching grant, then exactly one execution"
    );
}

#[test]
fn target_scoped_revocation_and_retry_require_a_matching_regrant() {
    let mut fixture = Fixture::new(RecordingInput::new(Rc::new(RefCell::new(Vec::new()))));
    fixture.set_guard_target(target(11, 3));
    let job = fixture.start("click Settings");
    let proposal = click();
    fixture.grant(job, &proposal);
    fixture.revoke(job, &proposal);

    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Denied)
    );
    assert_eq!(fixture.execute_count(), 0);
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(fixture.runtime.resume_job(job), Ok(()));

    fixture.set_guard_target(target(22, 3));
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::NeedsConfirmation),
        "the revoked A scope does not authorize B, and B needs its own confirmation"
    );
    assert_eq!(fixture.execute_count(), 0);
    assert!(fixture.runtime.input().controller().executed.is_empty());
    assert_eq!(
        fixture.runtime.job(job).unwrap().status(),
        JobStatus::WaitingForUser
    );
    assert_eq!(fixture.runtime.resume_job(job), Ok(()));

    // Explicit regrant for the target that is current now; the matching
    // target retry executes once.
    fixture.grant(job, &proposal);
    assert_eq!(
        fixture.runtime.perform_action(job, proposal.clone()),
        Ok(ActionOutcome::Executed)
    );
    assert_eq!(fixture.execute_count(), 1);
    assert_eq!(
        fixture.runtime.input().controller().executed,
        vec![proposal.0.clone()]
    );
    let reviews: Vec<_> = fixture
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::ReviewAction {
                target, decision, ..
            } => Some((target, decision)),
            _ => None,
        })
        .collect();
    assert_eq!(
        reviews,
        vec![
            (Some(scope(target(11, 3))), PolicyDecision::Deny),
            (
                Some(scope(target(22, 3))),
                PolicyDecision::NeedsConfirmation
            ),
            (Some(scope(target(22, 3))), PolicyDecision::Allow),
            (Some(scope(target(22, 3))), PolicyDecision::Allow),
        ],
        "revocation stays bound to A; B requires confirmation and a matching regrant"
    );
    let observations = fixture.guard_observations();
    assert_eq!(observations.len(), 4);
    assert_eq!(observations[0].target, Some(target(11, 3)));
    assert_eq!(observations[1].target, Some(target(22, 3)));
    assert_eq!(observations[2].checkpoint, ActionCheckpoint::BeforeReview);
    assert_eq!(observations[2].target, Some(target(22, 3)));
    assert_eq!(
        observations[3].checkpoint,
        ActionCheckpoint::BeforeExecution
    );
    assert_eq!(observations[3].target, Some(target(22, 3)));
}
