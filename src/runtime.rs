//! Synchronous orchestration, stop, and cleanup contracts for Orbit Desktop.
//!
//! [`Runtime`] owns the queue and coordinates the non-model adapters. It accepts
//! jobs only while open, starts at most one job at a time, routes proposed
//! actions through [`PermissionPolicy`] and [`InputCoordinator`], and requires
//! confirmed cleanup before acknowledging cleanup to [`Job`] and reporting a
//! waiting, stopped, completed, or failed state.
//!
//! # Safety boundary
//!
//! All adapter calls in this scaffold are synchronous. A call already inside
//! `InputController::execute`, `SpeechTranscriber::transcribe`,
//! `Provider::complete`, or `ScreenObserver::observe` cannot be preempted by
//! this runtime. In particular, `SpeechController::stop_listening` blocks while
//! transcription runs; `SpeechController::cancel_listening` rejects a cancel in
//! that state. Because [`Runtime`] takes `&mut self`, a stop call cannot even
//! enter this state machine until an in-progress adapter call has returned.
//! Stop is therefore cooperative: it reaches [`JobStatus::Stopped`] only after
//! the runtime regains control and cleanup succeeds. It is not an immediate or
//! asynchronous cancellation mechanism.
//!
//! No implementation here enumerates a screen, checks focus, obtains user
//! consent, persists data, or performs real I/O. Callers must still check
//! target focus and state before invoking [`Runtime::perform_action`], and must
//! obtain the user decisions represented by [`PermissionPolicy`]. The provider
//! and screen ports are retained for a future planning loop but are not called
//! by this control-plane implementation.

use std::fmt;

use crate::audio::{
    MicrophoneCapture, SpeechController, SpeechError, SpeechState, SpeechTranscriber,
    Transcription,
};
use crate::authorization::{ActionReview, PermissionLedger, PermissionPolicy, PolicyDecision};
use crate::input::{
    validate_proposal, ActionProposal, InputController, InputCoordinator, InputError, InputState,
};
use crate::job::{
    Job, JobId, JobStatus, TransitionError, TransitionErrorKind, UserRequest,
};
use crate::overlay::Overlay;

/// Front door for a future assistant runtime used by UI and input adapters.
pub trait Assistant {
    /// Runtime-specific failure type.
    type Error;

    /// Accepts a typed or already-transcribed request and returns its job id.
    fn submit(&mut self, request: UserRequest) -> Result<JobId, Self::Error>;

    /// Requests a safe stop for `job_id`.
    ///
    /// Returning `Ok(())` would only mean the request was accepted. The job's
    /// reported status is where safe completion of stopping would be observed.
    fn stop(&mut self, job_id: JobId) -> Result<(), Self::Error>;

    /// Returns the current job snapshots for presentation.
    ///
    /// This does not imply persistent history.
    fn jobs(&self) -> Vec<Job>;
}

/// Groups the adapters a future runtime would coordinate.
///
/// Constructing this value does not run, check, or enforce anything by itself.
/// [`Runtime::new`] wraps the input, speech, and overlay adapters in their
/// coordinating guards; no concrete hardware or network adapter ships here.
pub struct AssistantPorts<P, S, I, A, T, O, Y> {
    /// Provider/model adapter.
    pub provider: P,
    /// Screen observation adapter.
    pub screen: S,
    /// Mouse and keyboard controller.
    pub input: I,
    /// Microphone capture adapter.
    pub audio: A,
    /// Speech transcription adapter.
    pub transcriber: T,
    /// Display-only annotation adapter.
    pub overlay: O,
    /// Permission review policy.
    pub policy: Y,
}

/// Job-scoped permission cleanup required by [`Runtime`].
///
/// [`PermissionPolicy`] only exposes review methods. This extension closes the
/// gap for the in-memory [`PermissionLedger`], whose `end_job` method releases
/// grants and blocks and rejects later decisions. A custom policy must
/// implement this trait so a runtime can revoke its job-scoped permissions
/// when stopping or finalizing a job. The contract is intentionally
/// infallible: the scaffold has no fallible permission-close error channel.
/// After ending a job, an implementation should deny later reviews for that
/// job and reject attempts to grant or restore permissions for it.
///
/// The runtime does not resume a stopped job in place. Waiting and paused jobs
/// have not been ended and may resume after an explicit user decision.
pub trait EndJobPermissions {
    /// Ends all permission state owned by `job_id`. Calling this more than once
    /// for the same job must be harmless.
    fn end_job_permissions(&mut self, job_id: JobId);
}

impl EndJobPermissions for PermissionLedger {
    fn end_job_permissions(&mut self, job_id: JobId) {
        self.end_job(job_id);
    }
}

/// Why microphone cleanup has not been confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechCleanupError<CaptureError> {
    /// The capture adapter rejected its cleanup `cancel`.
    Capture(CaptureError),
    /// The controller did not reach [`SpeechState::Idle`]. In particular, a
    /// synchronous transcription already in progress cannot be cancelled.
    Unconfirmed(SpeechState),
}

impl<CaptureError: fmt::Display> fmt::Display for SpeechCleanupError<CaptureError> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capture(cause) => write!(formatter, "microphone cancel failed: {}", cause),
            Self::Unconfirmed(state) => write!(
                formatter,
                "microphone cleanup was not confirmed while speech state was {:?}",
                state
            ),
        }
    }
}

impl<CaptureError> std::error::Error for SpeechCleanupError<CaptureError> where
    CaptureError: fmt::Debug + fmt::Display
{
}

/// Independent cleanup failures from one cleanup attempt.
///
/// Each field describes a stage that is still unconfirmed. A successful stage
/// remains marked complete in the runtime and is not called again on retry.
/// An empty value means every tracked cleanup stage is confirmed.
#[derive(Debug, PartialEq, Eq)]
pub struct CleanupErrors<IE, AE, OE> {
    /// Failure returned by the input coordinator's `stop` cleanup.
    pub input: Option<InputError<IE>>,
    /// Failure while cancelling or confirming microphone release.
    pub speech: Option<SpeechCleanupError<AE>>,
    /// Failure returned by clearing the overlay.
    pub overlay: Option<OE>,
}

impl<IE, AE, OE> CleanupErrors<IE, AE, OE> {
    /// Creates an empty set of cleanup failures.
    pub const fn new() -> Self {
        Self {
            input: None,
            speech: None,
            overlay: None,
        }
    }

    /// Returns whether every tracked cleanup stage is confirmed.
    pub const fn is_empty(&self) -> bool {
        self.input.is_none() && self.speech.is_none() && self.overlay.is_none()
    }
}

impl<IE, AE, OE> Default for CleanupErrors<IE, AE, OE> {
    fn default() -> Self {
        Self::new()
    }
}

impl<IE, AE, OE> fmt::Display for CleanupErrors<IE, AE, OE>
where
    IE: fmt::Display,
    AE: fmt::Display,
    OE: fmt::Display,
{
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        if let Some(error) = &self.input {
            write!(formatter, "input release failed: {}", error)?;
            first = false;
        }
        if let Some(error) = &self.speech {
            if !first {
                formatter.write_str("; ")?;
            }
            write!(formatter, "{}", error)?;
            first = false;
        }
        if let Some(error) = &self.overlay {
            if !first {
                formatter.write_str("; ")?;
            }
            write!(formatter, "overlay clear failed: {}", error)?;
            first = false;
        }
        if first {
            formatter.write_str("no cleanup failures")?;
        }
        Ok(())
    }
}

impl<IE, AE, OE> std::error::Error for CleanupErrors<IE, AE, OE>
where
    IE: fmt::Debug + fmt::Display,
    AE: fmt::Debug + fmt::Display,
    OE: fmt::Debug + fmt::Display,
{
}

/// Failure from a runtime lifecycle operation.
#[derive(Debug, PartialEq, Eq)]
pub enum RuntimeError<IE, AE, OE> {
    /// The runtime has been shut down and no longer accepts work.
    Closed,
    /// The supplied job id is not owned by this runtime.
    UnknownJob(JobId),
    /// Another job is still the active job.
    ActiveJob(JobId),
    /// The operation requires `job_id` to be the active job.
    JobNotActive(JobId),
    /// The job was stopped, which ended its permissions; it cannot be resumed
    /// in place and requires a fresh submission instead.
    JobEnded(JobId),
    /// No unused job identifier remains.
    IdExhausted,
    /// The job state machine rejected the transition.
    Transition(TransitionError),
    /// Input could not be resumed from its coordinator.
    Input(InputError<IE>),
    /// Stopping or finalization is incomplete after cleanup was attempted.
    CleanupFailed {
        /// Job whose cleanup remains pending, or `None` for runtime-wide
        /// shutdown cleanup without an active job.
        job_id: Option<JobId>,
        /// Stages that failed during this attempt. All are still pending.
        errors: CleanupErrors<IE, AE, OE>,
    },
}

impl<IE, AE, OE> fmt::Display for RuntimeError<IE, AE, OE>
where
    IE: fmt::Display,
    AE: fmt::Display,
    OE: fmt::Display,
{
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => formatter.write_str("runtime is closed and no longer accepts work"),
            Self::UnknownJob(job_id) => write!(formatter, "unknown job {}", job_id.0),
            Self::ActiveJob(job_id) => write!(formatter, "job {} is still active", job_id.0),
            Self::JobNotActive(job_id) => write!(formatter, "job {} is not the active job", job_id.0),
            Self::JobEnded(job_id) => write!(
                formatter,
                "job {} was stopped and its permissions were ended; submit a new request",
                job_id.0
            ),
            Self::IdExhausted => formatter.write_str("job identifier space is exhausted"),
            Self::Transition(error) => write!(formatter, "job transition rejected: {}", error),
            Self::Input(error) => write!(formatter, "input coordinator operation failed: {}", error),
            Self::CleanupFailed {
                job_id: Some(job_id),
                errors,
            } => write!(
                formatter,
                "cleanup is still pending for job {}: {}",
                job_id.0, errors
            ),
            Self::CleanupFailed {
                job_id: None,
                errors,
            } => write!(formatter, "runtime cleanup is still pending: {}", errors),
        }
    }
}

impl<IE, AE, OE> std::error::Error for RuntimeError<IE, AE, OE>
where
    IE: fmt::Debug + fmt::Display,
    AE: fmt::Debug + fmt::Display,
    OE: fmt::Debug + fmt::Display,
{
}

/// What happened to a proposal submitted through [`Runtime::perform_action`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionOutcome {
    /// The policy allowed the action and the input coordinator executed it.
    Executed,
    /// The policy requires the user to confirm before this action may run.
    NeedsConfirmation,
    /// The policy refused this action.
    Denied,
}

/// Why a proposal was not executed by [`Runtime::perform_action`].
#[derive(Debug, PartialEq, Eq)]
pub enum ActionError<IE, AE, OE, YE> {
    /// The supplied job id is unknown.
    UnknownJob(JobId),
    /// The job is not the active, running job; no policy or input call was made.
    JobNotReady {
        /// Job that was asked to act.
        job_id: JobId,
        /// Status observed before any adapter call.
        status: JobStatus,
    },
    /// Policy review failed and cleanup succeeded, so the job was moved to
    /// [`JobStatus::WaitingForUser`].
    Policy(YE),
    /// Input validation, execution, or its coordinator reported a failure.
    Input(InputError<IE>),
    /// An input failure halted input, but cleanup attempted afterward left
    /// stages unconfirmed. The job is [`JobStatus::Stopping`]; call
    /// [`Runtime::stop`] to retry only pending cleanup.
    CleanupAfterInput {
        /// Original input failure returned by the coordinator.
        input: InputError<IE>,
        /// Stages that are still unconfirmed and can be retried with `stop`.
        errors: CleanupErrors<IE, AE, OE>,
    },
    /// Preparing a waiting state failed during cleanup. Input is halted, the
    /// job was moved to [`JobStatus::Stopping`], and `policy` carries the
    /// original policy error when cleanup followed a failed review.
    Cleanup {
        /// Error returned by the policy review before cleanup failed, if any.
        policy: Option<YE>,
        /// Stages that are still unconfirmed and can be retried with `stop`.
        errors: CleanupErrors<IE, AE, OE>,
    },
}

impl<IE, AE, OE, YE> fmt::Display for ActionError<IE, AE, OE, YE>
where
    IE: fmt::Display,
    AE: fmt::Display,
    OE: fmt::Display,
    YE: fmt::Display,
{
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownJob(job_id) => write!(formatter, "unknown job {}", job_id.0),
            Self::JobNotReady { job_id, status } => write!(
                formatter,
                "job {} is not ready to act while {:?}",
                job_id.0, status
            ),
            Self::Policy(error) => write!(formatter, "policy review failed: {}", error),
            Self::Input(error) => write!(formatter, "input action was not completed: {}", error),
            Self::CleanupAfterInput { input, errors } => write!(
                formatter,
                "input action was not completed ({}), and cleanup remains pending: {}",
                input, errors
            ),
            Self::Cleanup { policy, errors } => match policy {
                Some(error) => write!(
                    formatter,
                    "policy review failed ({}), and cleanup remains pending: {}",
                    error, errors
                ),
                None => write!(formatter, "cleanup remains pending: {}", errors),
            },
        }
    }
}

impl<IE, AE, OE, YE> std::error::Error for ActionError<IE, AE, OE, YE>
where
    IE: fmt::Debug + fmt::Display,
    AE: fmt::Debug + fmt::Display,
    OE: fmt::Debug + fmt::Display,
    YE: fmt::Debug + fmt::Display,
{
}

/// Why microphone capture cannot be started or finished now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceError<AE, TE> {
    /// The runtime is closed or has a job whose cleanup is unconfirmed.
    Unavailable,
    /// The speech controller rejected or failed the operation.
    Speech(SpeechError<AE, TE>),
}

impl<AE: fmt::Display, TE: fmt::Display> fmt::Display for VoiceError<AE, TE> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => {
                formatter.write_str("speech input is unavailable while runtime cleanup is pending or closed")
            }
            Self::Speech(error) => write!(formatter, "{}", error),
        }
    }
}

impl<AE, TE> std::error::Error for VoiceError<AE, TE>
where
    AE: fmt::Debug + fmt::Display,
    TE: fmt::Debug + fmt::Display,
{
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct CleanupProgress {
    input: bool,
    speech: bool,
    overlay: bool,
}

/// One-job-at-a-time synchronous control plane for Orbit.
///
/// New requests enter a FIFO job list in [`JobStatus::Queued`].
/// [`Runtime::start_next`] moves the first queued job to [`JobStatus::Running`]
/// only when no job is active. [`Runtime::stop`] halts and releases input,
/// cancels listening and confirms its release, clears overlay cues, and ends
/// job permissions. A job is reported [`JobStatus::Stopped`] only after every
/// cleanup stage has succeeded and [`Job::mark_cleanup_complete`] has recorded
/// that acknowledgement. A failed stage leaves the job
/// [`JobStatus::Stopping`] (or stops a finalization attempt) and is retried on
/// a later `stop` or `shutdown`.
///
/// [`Runtime::shutdown`] closes admission before calling any adapter, cancels
/// queued jobs, stops the active job if one is running, and reports success
/// only after runtime cleanup is confirmed. A closed runtime stays closed even
/// when cleanup fails; calling `shutdown` again retries only pending stages.
///
/// The runtime is not `Clone` and has no internal concurrency, shared
/// cancellation flag, or background scheduler. It makes no claim of
/// preemption. A stopped job is not resumed in place because stopping ended
/// its permissions; submit a new request for further work.
pub struct Runtime<P, S, I, A, T, O, Y>
where
    I: InputController,
    A: MicrophoneCapture,
    T: SpeechTranscriber,
{
    _provider: P,
    _screen: S,
    input: InputCoordinator<I>,
    speech: SpeechController<A, T>,
    overlay: O,
    policy: Y,
    jobs: Vec<Job>,
    next_job_id: u64,
    active_job: Option<JobId>,
    cleanup: CleanupProgress,
    closed: bool,
}

impl<P, S, I, A, T, O, Y> Runtime<P, S, I, A, T, O, Y>
where
    I: InputController,
    A: MicrophoneCapture,
    T: SpeechTranscriber,
    O: Overlay,
    Y: PermissionPolicy + EndJobPermissions,
{
    /// Creates an open runtime with an empty queue and no active job.
    ///
    /// This does not call any adapter. The input coordinator starts active;
    /// speech starts idle. Successfully stopping a job leaves input halted
    /// until an explicit [`Runtime::resume_job`] call.
    pub fn new(ports: AssistantPorts<P, S, I, A, T, O, Y>) -> Self {
        let AssistantPorts {
            provider,
            screen,
            input,
            audio,
            transcriber,
            overlay,
            policy,
        } = ports;
        Self {
            _provider: provider,
            _screen: screen,
            input: InputCoordinator::new(input),
            speech: SpeechController::new(audio, transcriber),
            overlay,
            policy,
            jobs: Vec::new(),
            next_job_id: 1,
            active_job: None,
            cleanup: CleanupProgress::default(),
            closed: false,
        }
    }

    /// Returns whether the runtime is open and accepting new submissions.
    pub fn is_accepting(&self) -> bool {
        !self.closed
    }

    /// Returns whether shutdown has closed admission.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Returns the active job id, if any.
    pub fn active_job(&self) -> Option<JobId> {
        self.active_job
    }

    /// Returns the current speech presentation state.
    pub fn speech_state(&self) -> SpeechState {
        self.speech.state()
    }

    /// Returns a snapshot of one job, if it is owned by this runtime.
    pub fn job(&self, job_id: JobId) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == job_id)
    }

    /// Borrows the speech controller for read-only inspection.
    pub fn speech(&self) -> &SpeechController<A, T> {
        &self.speech
    }

    /// Borrows the input coordinator for read-only inspection.
    pub fn input(&self) -> &InputCoordinator<I> {
        &self.input
    }

    /// Accepts a request into the FIFO queue without starting it.
    ///
    /// A closed runtime rejects submissions without calling any adapter.
    pub fn submit(&mut self, request: UserRequest) -> Result<JobId, RuntimeError<I::Error, A::Error, O::Error>> {
        if self.closed {
            return Err(RuntimeError::Closed);
        }
        let next_job_id = self
            .next_job_id
            .checked_add(1)
            .ok_or(RuntimeError::IdExhausted)?;
        let job_id = JobId(self.next_job_id);
        self.next_job_id = next_job_id;
        self.jobs.push(Job::new(job_id, request));
        Ok(job_id)
    }

    /// Returns snapshots of every known job in submission order.
    pub fn jobs(&self) -> Vec<Job> {
        self.jobs.clone()
    }

    /// Starts the first queued job when no other job is active.
    ///
    /// Returns `Ok(None)` when the queue has no runnable job. A closed runtime
    /// returns [`RuntimeError::Closed`] without changing the queue. The input
    /// coordinator is resumed through its guard before the job starts, so a
    /// new job can act after an earlier stop's cleanup was confirmed. The
    /// caller must still observe the screen and target before acting.
    pub fn start_next(
        &mut self,
    ) -> Result<Option<JobId>, RuntimeError<I::Error, A::Error, O::Error>> {
        if self.closed {
            return Err(RuntimeError::Closed);
        }
        if let Some(job_id) = self.active_job {
            return Err(RuntimeError::ActiveJob(job_id));
        }

        let index = match self
            .jobs
            .iter()
            .position(|job| job.status() == JobStatus::Queued)
        {
            Some(index) => index,
            None => return Ok(None),
        };
        if let Err(error) = self.input.resume() {
            self.cleanup.input = false;
            return Err(RuntimeError::Input(error));
        }
        self.jobs[index]
            .start()
            .map_err(RuntimeError::Transition)?;
        let job_id = self.jobs[index].id;
        self.active_job = Some(job_id);
        self.cleanup = CleanupProgress::default();
        Ok(Some(job_id))
    }

    /// Reviews and, only when allowed, executes one proposed action for a job.
    ///
    /// Only the active job in [`JobStatus::Running`] with an active input
    /// coordinator may act. [`PolicyDecision::NeedsConfirmation`],
    /// [`PolicyDecision::Deny`], and policy errors first attempt cleanup of
    /// input, speech, and overlay. The input adapter's `release_all` may run,
    /// but no proposed action is executed. Only after every cleanup stage is
    /// confirmed does the runtime call [`Job::mark_cleanup_complete`] and move
    /// the job to [`JobStatus::WaitingForUser`]. If that cleanup fails, the
    /// job becomes [`JobStatus::Stopping`] instead and the returned
    /// [`ActionError::Cleanup`] carries the failed stages plus any policy
    /// error. Calling `stop` retries only unconfirmed stages.
    ///
    /// Proposals are structurally validated before permission review. An
    /// invalid proposal is rejected with [`ActionError::Input`] containing
    /// [`InputError::Invalid`] without consulting policy, halting input,
    /// cleaning up resources, or leaving [`JobStatus::Running`]. Any other
    /// input error means the coordinator is halted (or detecting that it
    /// already was): the runtime records `Stopping`, ends permissions, and
    /// immediately attempts cleanup. If that cleanup is confirmed, the input
    /// error is returned and the job has reached `Stopped`; if any stage
    /// remains unconfirmed, [`ActionError::CleanupAfterInput`] preserves both
    /// the input error and the cleanup errors. Call [`Runtime::stop`] to retry
    /// only the pending cleanup stages.
    ///
    /// This method does not check target-window focus, action scope, or
    /// coordinate bounds beyond the policy and input contracts. A caller must
    /// perform those checks before each call.
    pub fn perform_action(
        &mut self,
        job_id: JobId,
        proposal: ActionProposal,
    ) -> Result<
        ActionOutcome,
        ActionError<I::Error, A::Error, O::Error, Y::Error>,
    > {
        let index = self
            .jobs
            .iter()
            .position(|job| job.id == job_id)
            .ok_or(ActionError::UnknownJob(job_id))?;
        let status = self.jobs[index].status();
        if self.closed
            || self.active_job != Some(job_id)
            || status != JobStatus::Running
        {
            return Err(ActionError::JobNotReady { job_id, status });
        }

        if !self.input.is_active() {
            let reason = match self.input.state() {
                InputState::Halted(reason) => reason,
                InputState::Active => unreachable!("input state checked above"),
            };
            return Err(self.handle_input_failure(job_id, InputError::Halted(reason)));
        }

        // Structural validation is side-effect free. Reject malformed
        // proposals before policy review so invalid input can neither trigger
        // cleanup nor turn into a denial or confirmation wait.
        if let Err(error) = validate_proposal(&proposal) {
            return Err(ActionError::Input(InputError::Invalid(error)));
        }

        let review = ActionReview {
            job_id,
            proposal: proposal.clone(),
        };
        match self.policy.review_action(&review) {
            Ok(PolicyDecision::Allow) => {}
            Ok(decision) => {
                if let Err(errors) = self.prepare_wait_after_cleanup(index) {
                    let _ = self.enter_stopping(job_id);
                    return Err(ActionError::Cleanup {
                        policy: None,
                        errors,
                    });
                }
                let outcome = match decision {
                    PolicyDecision::NeedsConfirmation => ActionOutcome::NeedsConfirmation,
                    PolicyDecision::Deny => ActionOutcome::Denied,
                    PolicyDecision::Allow => unreachable!("allow handled above"),
                };
                return Ok(outcome);
            }
            Err(error) => {
                if let Err(errors) = self.prepare_wait_after_cleanup(index) {
                    let _ = self.enter_stopping(job_id);
                    return Err(ActionError::Cleanup {
                        policy: Some(error),
                        errors,
                    });
                }
                return Err(ActionError::Policy(error));
            }
        }

        match self.input.execute_proposal(&proposal) {
            Ok(()) => Ok(ActionOutcome::Executed),
            Err(error) => Err(self.handle_input_failure(job_id, error)),
        }
    }

    /// Resumes a job waiting for a user decision after an explicit choice and
    /// fresh observation.
    ///
    /// The caller must have observed the current screen, target, and focus
    /// again and obtained the user's decision to continue; this method cannot
    /// verify those conditions. It first resumes the input coordinator (which
    /// may retry a pending release and fail), then transitions a waiting or
    /// paused job back to running. A closed runtime rejects the request without
    /// touching input. A [`JobStatus::Stopped`] job is deliberately not resumed
    /// in place: stopping ended its permissions through
    /// [`EndJobPermissions`], and [`PermissionLedger`] cannot reopen an ended
    /// job. Continued work after a stop requires a fresh submission and a new
    /// user decision for that job.
    pub fn resume_job(
        &mut self,
        job_id: JobId,
    ) -> Result<(), RuntimeError<I::Error, A::Error, O::Error>> {
        if self.closed {
            return Err(RuntimeError::Closed);
        }
        let index = self.job_index(job_id)?;
        if let Some(active) = self.active_job {
            if active != job_id {
                return Err(RuntimeError::ActiveJob(active));
            }
        }
        let status = self.jobs[index].status();
        if status == JobStatus::Stopped {
            return Err(RuntimeError::JobEnded(job_id));
        }
        if !matches!(status, JobStatus::WaitingForUser | JobStatus::Paused) {
            return Err(Self::invalid_transition(status, JobStatus::Running));
        }

        if let Err(error) = self.input.resume() {
            self.cleanup.input = false;
            return Err(RuntimeError::Input(error));
        }
        self.jobs[index]
            .resume()
            .map_err(RuntimeError::Transition)?;
        self.active_job = Some(job_id);
        self.cleanup = CleanupProgress::default();
        Ok(())
    }

    /// Marks the active running job completed after confirming cleanup.
    ///
    /// Cleanup is attempted first. If it fails, the job is moved to
    /// [`JobStatus::Stopping`] instead of `Completed`, permissions are ended,
    /// and the cleanup errors are returned. If cleanup succeeds, completion
    /// and permission cleanup happen before `Ok(())` is returned.
    pub fn complete_job(
        &mut self,
        job_id: JobId,
    ) -> Result<(), RuntimeError<I::Error, A::Error, O::Error>> {
        self.finish_active(job_id, JobStatus::Completed)
    }

    /// Marks the active running job failed after confirming cleanup.
    ///
    /// This follows the same cleanup-before-report rule as
    /// [`Runtime::complete_job`]. A cleanup failure leaves the job `Stopping`,
    /// never `Failed`, and must be retried through [`Runtime::stop`].
    pub fn fail_job(
        &mut self,
        job_id: JobId,
    ) -> Result<(), RuntimeError<I::Error, A::Error, O::Error>> {
        self.finish_active(job_id, JobStatus::Failed)
    }

    /// Requests and confirms a safe stop when a caller supplies the job id.
    ///
    /// Queued jobs are dropped with [`JobStatus::Cancelled`] without touching
    /// runtime resources. For the active job, this records `Stopping` and
    /// ends permissions before attempting cleanup. Cleanup failures leave the
    /// job `Stopping`, return their errors, and are retried by calling `stop`
    /// again. Once every stage is confirmed, the job becomes `Stopped`.
    /// Repeated stops for stopped or terminal jobs are harmless no-ops.
    pub fn stop(
        &mut self,
        job_id: JobId,
    ) -> Result<(), RuntimeError<I::Error, A::Error, O::Error>> {
        let index = self.job_index(job_id)?;
        match self.jobs[index].status() {
            JobStatus::Queued => {
                self.jobs[index]
                    .cancel()
                    .map_err(RuntimeError::Transition)?;
                self.policy.end_job_permissions(job_id);
                Ok(())
            }
            JobStatus::Running | JobStatus::WaitingForUser | JobStatus::Paused => {
                if self.active_job != Some(job_id) {
                    return Err(RuntimeError::JobNotActive(job_id));
                }
                self.enter_stopping(job_id)?;
                self.confirm_stopping(job_id)
            }
            JobStatus::Stopping => {
                if self.active_job != Some(job_id) {
                    return Err(RuntimeError::JobNotActive(job_id));
                }
                self.policy.end_job_permissions(job_id);
                self.confirm_stopping(job_id)
            }
            JobStatus::Stopped | JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled => {
                Ok(())
            }
        }
    }

    /// Starts a user-initiated microphone capture when runtime state permits.
    ///
    /// The caller must already have the user's explicit listening action and
    /// any required microphone permission. This method refuses to start when
    /// the runtime is closed or any job is waiting for cleanup.
    pub fn start_listening(&mut self) -> Result<(), VoiceError<A::Error, T::Error>> {
        if !self.voice_available() {
            return Err(VoiceError::Unavailable);
        }
        // A capture may exist even if a prior cleanup was confirmed, so a
        // later stop must cancel and confirm release again.
        self.cleanup.speech = false;
        self.speech
            .start_listening()
            .map_err(VoiceError::Speech)
    }

    /// Ends capture, validates the clip, and transcribes it synchronously.
    ///
    /// This call blocks until transcription returns; it cannot be preempted.
    /// A successful result is **not** submitted automatically. The caller may
    /// submit it as a voice request only after the call returns, at which point
    /// admission and current runtime state are checked again. Runtime cleanup
    /// remains unavailable until this synchronous call returns.
    pub fn finish_listening(
        &mut self,
    ) -> Result<Transcription, VoiceError<A::Error, T::Error>> {
        if !self.voice_available() {
            return Err(VoiceError::Unavailable);
        }
        self.speech
            .stop_listening()
            .map_err(VoiceError::Speech)
    }

    /// Closes admission permanently, cancels queued jobs, and stops active work.
    ///
    /// Admission closes before any fallible adapter call and stays closed even
    /// if cleanup fails. Queued or waiting jobs that are not active are
    /// cancelled; the active job is stopped at a safe point and remains
    /// `Stopping` until cleanup succeeds. Input is halted, speech is cancelled
    /// and confirmed, overlay cues are cleared, and every job's permission
    /// state is ended. If a cleanup stage fails, this returns
    /// [`RuntimeError::CleanupFailed`] and a subsequent `shutdown` retries only
    /// unconfirmed stages. Success is idempotent and does not recancel an
    /// already stopped active job.
    pub fn shutdown(
        &mut self,
    ) -> Result<(), RuntimeError<I::Error, A::Error, O::Error>> {
        self.closed = true;
        let active = self.active_job;

        if let Some(job_id) = active {
            let index = self.job_index(job_id)?;
            match self.jobs[index].status() {
                JobStatus::Running | JobStatus::WaitingForUser | JobStatus::Paused => {
                    self.enter_stopping(job_id)?;
                }
                JobStatus::Stopping => {}
                JobStatus::Queued
                | JobStatus::Stopped
                | JobStatus::Completed
                | JobStatus::Failed
                | JobStatus::Cancelled => {
                    self.active_job = None;
                }
            }
        }

        let active = self.active_job;
        for job in &mut self.jobs {
            if Some(job.id) == active {
                continue;
            }
            if matches!(
                job.status(),
                JobStatus::Queued | JobStatus::WaitingForUser | JobStatus::Paused
            ) {
                job.cancel().map_err(RuntimeError::Transition)?;
            }
        }

        let job_ids: Vec<JobId> = self.jobs.iter().map(|job| job.id).collect();
        for job_id in job_ids {
            self.policy.end_job_permissions(job_id);
        }

        let errors = self.attempt_cleanup();
        if !errors.is_empty() {
            return Err(RuntimeError::CleanupFailed {
                job_id: self.active_job,
                errors,
            });
        }

        if let Some(job_id) = self.active_job {
            let index = self.job_index(job_id)?;
            if self.jobs[index].status() == JobStatus::Stopping {
                // Cleanup was confirmed above; acknowledge it before Stopped.
                self.jobs[index].mark_cleanup_complete();
                self.jobs[index]
                    .finish_stop()
                    .map_err(RuntimeError::Transition)?;
            }
            self.active_job = None;
        }
        // Keep `cleanup` confirmed so a repeated shutdown performs no adapter calls.
        Ok(())
    }

    fn job_index(
        &self,
        job_id: JobId,
    ) -> Result<usize, RuntimeError<I::Error, A::Error, O::Error>> {
        self.jobs
            .iter()
            .position(|job| job.id == job_id)
            .ok_or(RuntimeError::UnknownJob(job_id))
    }

    fn prepare_wait_after_cleanup(
        &mut self,
        index: usize,
    ) -> Result<(), CleanupErrors<I::Error, A::Error, O::Error>> {
        let errors = self.attempt_cleanup();
        if !errors.is_empty() {
            return Err(errors);
        }
        // The job may leave Running only after every cleanup stage above has
        // actually succeeded. `wait_for_user` requires this acknowledgement.
        self.jobs[index].mark_cleanup_complete();
        self.jobs[index]
            .wait_for_user()
            .expect("active job was checked as running before cleanup");
        Ok(())
    }

    fn enter_stopping(
        &mut self,
        job_id: JobId,
    ) -> Result<(), RuntimeError<I::Error, A::Error, O::Error>> {
        let index = self.job_index(job_id)?;
        self.jobs[index]
            .request_stop()
            .map_err(RuntimeError::Transition)?;
        self.policy.end_job_permissions(job_id);
        Ok(())
    }

    fn handle_input_failure(
        &mut self,
        job_id: JobId,
        input: InputError<I::Error>,
    ) -> ActionError<I::Error, A::Error, O::Error, Y::Error> {
        if matches!(&input, InputError::Invalid(_)) || self.enter_stopping(job_id).is_err() {
            return ActionError::Input(input);
        }
        match self.confirm_stopping(job_id) {
            Ok(()) => ActionError::Input(input),
            Err(RuntimeError::CleanupFailed { errors, .. }) => {
                ActionError::CleanupAfterInput { input, errors }
            }
            Err(_) => ActionError::Input(input),
        }
    }

    fn confirm_stopping(
        &mut self,
        job_id: JobId,
    ) -> Result<(), RuntimeError<I::Error, A::Error, O::Error>> {
        let errors = self.attempt_cleanup();
        if !errors.is_empty() {
            return Err(RuntimeError::CleanupFailed {
                job_id: Some(job_id),
                errors,
            });
        }
        let index = self.job_index(job_id)?;
        // The job may report Stopped only after cleanup was confirmed above.
        self.jobs[index].mark_cleanup_complete();
        self.jobs[index]
            .finish_stop()
            .map_err(RuntimeError::Transition)?;
        if self.active_job == Some(job_id) {
            self.active_job = None;
        }
        self.cleanup = CleanupProgress::default();
        Ok(())
    }

    fn attempt_cleanup(&mut self) -> CleanupErrors<I::Error, A::Error, O::Error> {
        let mut errors = CleanupErrors::new();

        if !self.cleanup.input {
            match self.input.stop() {
                Ok(()) => self.cleanup.input = true,
                Err(error) => errors.input = Some(error),
            }
        }

        if !self.cleanup.speech {
            let state_before = self.speech.state();
            match self.speech.cancel_listening() {
                Ok(()) => self.cleanup.speech = true,
                Err(SpeechError::CaptureCancel(cause)) => {
                    errors.speech = Some(SpeechCleanupError::Capture(cause));
                }
                Err(SpeechError::InvalidTransition { state, .. }) => {
                    errors.speech = Some(SpeechCleanupError::Unconfirmed(state));
                }
                Err(_) => {
                    errors.speech = Some(SpeechCleanupError::Unconfirmed(state_before));
                }
            }
        }

        if !self.cleanup.overlay {
            match self.overlay.clear() {
                Ok(()) => self.cleanup.overlay = true,
                Err(error) => errors.overlay = Some(error),
            }
        }

        errors
    }

    fn finish_active(
        &mut self,
        job_id: JobId,
        target: JobStatus,
    ) -> Result<(), RuntimeError<I::Error, A::Error, O::Error>> {
        if self.closed {
            return Err(RuntimeError::Closed);
        }
        let index = self.job_index(job_id)?;
        if self.active_job != Some(job_id) {
            return Err(RuntimeError::JobNotActive(job_id));
        }
        let status = self.jobs[index].status();
        if status != JobStatus::Running {
            return Err(Self::invalid_transition(status, target));
        }

        let errors = self.attempt_cleanup();
        if !errors.is_empty() {
            let _ = self.enter_stopping(job_id);
            return Err(RuntimeError::CleanupFailed {
                job_id: Some(job_id),
                errors,
            });
        }

        // Completion and failure both require acknowledged cleanup.
        self.jobs[index].mark_cleanup_complete();
        match target {
            JobStatus::Completed => self.jobs[index]
                .complete()
                .map_err(RuntimeError::Transition)?,
            JobStatus::Failed => self.jobs[index]
                .fail()
                .map_err(RuntimeError::Transition)?,
            _ => unreachable!("finish_active is only used for completed or failed"),
        }
        self.policy.end_job_permissions(job_id);
        self.active_job = None;
        self.cleanup = CleanupProgress::default();
        Ok(())
    }

    fn voice_available(&self) -> bool {
        !self.closed
            && !self
                .jobs
                .iter()
                .any(|job| job.status() == JobStatus::Stopping)
    }

    fn invalid_transition(
        from: JobStatus,
        to: JobStatus,
    ) -> RuntimeError<I::Error, A::Error, O::Error> {
        RuntimeError::Transition(TransitionError {
            from,
            to,
            kind: TransitionErrorKind::InvalidTransition,
        })
    }
}

impl<P, S, I, A, T, O, Y> Assistant for Runtime<P, S, I, A, T, O, Y>
where
    I: InputController,
    A: MicrophoneCapture,
    T: SpeechTranscriber,
    O: Overlay,
    Y: PermissionPolicy + EndJobPermissions,
{
    type Error = RuntimeError<I::Error, A::Error, O::Error>;

    fn submit(&mut self, request: UserRequest) -> Result<JobId, Self::Error> {
        Runtime::submit(self, request)
    }

    fn stop(&mut self, job_id: JobId) -> Result<(), Self::Error> {
        Runtime::stop(self, job_id)
    }

    fn jobs(&self) -> Vec<Job> {
        Runtime::jobs(self)
    }
}

#[cfg(test)]
mod tests {
    use std::fmt;

    use super::*;
    use crate::audio::{
        AudioClip, MockAudioError, MockCaptureCall, MockMicrophone, MockTranscriber, SpeechAction,
    };
    use crate::authorization::{AuthorizationError, ScreenShareRequest};
    use crate::input::{
        HeldInput, InputAction, InputValidationError, KeyName, Modifier, MouseButton,
    };
    use crate::job::{CommandSource, UserRequest};
    use crate::overlay::{Annotation, MockOverlay, MockOverlayError, OverlayCue, OverlayId};
    use crate::screen::Point;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum TestInputError {
        Execute,
        Release,
    }

    impl fmt::Display for TestInputError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(match self {
                Self::Execute => "scripted execute failure",
                Self::Release => "scripted release failure",
            })
        }
    }

    impl std::error::Error for TestInputError {}

    /// In-memory input controller double. It records calls and simulates held
    /// inputs without touching Windows or injecting any real event.
    struct ScriptedInput {
        executed: Vec<InputAction>,
        release_attempts: usize,
        execute_failures_remaining: usize,
        release_failures_remaining: usize,
        held: Vec<HeldInput>,
        held_on_failure: Vec<HeldInput>,
    }

    impl ScriptedInput {
        fn new() -> Self {
            Self {
                executed: Vec::new(),
                release_attempts: 0,
                execute_failures_remaining: 0,
                release_failures_remaining: 0,
                held: Vec::new(),
                held_on_failure: Vec::new(),
            }
        }

        fn with_held(mut self, held: Vec<HeldInput>) -> Self {
            self.held = held;
            self
        }

        fn failing_execute(mut self, failures: usize, held_on_failure: Vec<HeldInput>) -> Self {
            self.execute_failures_remaining = failures;
            self.held_on_failure = held_on_failure;
            self
        }

        fn failing_release(mut self, failures: usize) -> Self {
            self.release_failures_remaining = failures;
            self
        }
    }

    impl InputController for ScriptedInput {
        type Error = TestInputError;

        fn execute(&mut self, action: &InputAction) -> Result<(), Self::Error> {
            self.executed.push(action.clone());
            if self.execute_failures_remaining > 0 {
                self.execute_failures_remaining -= 1;
                for held in &self.held_on_failure {
                    if !self.held.contains(held) {
                        self.held.push(held.clone());
                    }
                }
                return Err(TestInputError::Execute);
            }
            Ok(())
        }

        fn release_all(&mut self) -> Result<(), Self::Error> {
            self.release_attempts += 1;
            if self.release_failures_remaining > 0 {
                self.release_failures_remaining -= 1;
                return Err(TestInputError::Release);
            }
            self.held.clear();
            Ok(())
        }
    }

    /// In-memory permission policy double that records reviews and job endings.
    struct ScriptedPolicy {
        decision: PolicyDecision,
        reviews: usize,
        ended_jobs: Vec<JobId>,
        fail_next_review: bool,
    }

    impl ScriptedPolicy {
        fn allow() -> Self {
            Self::with_decision(PolicyDecision::Allow)
        }

        fn deny() -> Self {
            Self::with_decision(PolicyDecision::Deny)
        }

        fn needs_confirmation() -> Self {
            Self::with_decision(PolicyDecision::NeedsConfirmation)
        }

        fn with_decision(decision: PolicyDecision) -> Self {
            Self {
                decision,
                reviews: 0,
                ended_jobs: Vec::new(),
                fail_next_review: false,
            }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct TestPolicyError;

    impl fmt::Display for TestPolicyError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("scripted policy review failure")
        }
    }

    impl std::error::Error for TestPolicyError {}

    impl PermissionPolicy for ScriptedPolicy {
        type Error = TestPolicyError;

        fn review_action(
            &mut self,
            review: &ActionReview,
        ) -> Result<PolicyDecision, Self::Error> {
            self.reviews += 1;
            if self.ended_jobs.contains(&review.job_id) {
                return Ok(PolicyDecision::Deny);
            }
            if self.fail_next_review {
                self.fail_next_review = false;
                return Err(TestPolicyError);
            }
            Ok(self.decision)
        }

        fn review_screen_share(
            &mut self,
            _request: &ScreenShareRequest,
        ) -> Result<PolicyDecision, Self::Error> {
            Ok(PolicyDecision::Deny)
        }
    }

    impl EndJobPermissions for ScriptedPolicy {
        fn end_job_permissions(&mut self, job_id: JobId) {
            if !self.ended_jobs.contains(&job_id) {
                self.ended_jobs.push(job_id);
            }
        }
    }

    /// In-memory overlay wrapper that delegates to the module's mock and also
    /// counts clear attempts so retry behavior can be observed without I/O.
    struct CountingOverlay {
        state: MockOverlay,
        clear_attempts: usize,
    }

    impl CountingOverlay {
        fn new() -> Self {
            Self {
                state: MockOverlay::new(),
                clear_attempts: 0,
            }
        }

        fn show_cue(&mut self, cue: &OverlayCue) {
            Overlay::show(&mut self.state, cue).expect("fixture overlay cue should be valid");
        }

        fn fail_next_clear(&mut self) {
            self.state.fail_next_clear();
        }

        fn is_empty(&self) -> bool {
            self.state.is_empty()
        }

        fn len(&self) -> usize {
            self.state.len()
        }
    }

    impl Overlay for CountingOverlay {
        type Error = MockOverlayError;

        fn show(&mut self, cue: &OverlayCue) -> Result<(), Self::Error> {
            Overlay::show(&mut self.state, cue)
        }

        fn remove(&mut self, id: OverlayId) -> Result<(), Self::Error> {
            Overlay::remove(&mut self.state, id)
        }

        fn clear(&mut self) -> Result<(), Self::Error> {
            self.clear_attempts += 1;
            Overlay::clear(&mut self.state)
        }
    }

    type RuntimeErrorForTests =
        RuntimeError<TestInputError, MockAudioError, MockOverlayError>;
    type TestRuntime =
        Runtime<(), (), ScriptedInput, MockMicrophone, MockTranscriber, CountingOverlay, ScriptedPolicy>;
    type LedgerRuntime = Runtime<
        (),
        (),
        ScriptedInput,
        MockMicrophone,
        MockTranscriber,
        CountingOverlay,
        PermissionLedger,
    >;

    fn clip() -> AudioClip {
        AudioClip {
            sample_rate_hz: 16_000,
            channels: 1,
            samples: vec![0.25, -0.25],
        }
    }

    fn test_runtime(policy: ScriptedPolicy) -> TestRuntime {
        make_runtime(
            ScriptedInput::new(),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused transcription"),
            CountingOverlay::new(),
            policy,
        )
    }

    fn make_runtime(
        input: ScriptedInput,
        audio: MockMicrophone,
        transcriber: MockTranscriber,
        overlay: CountingOverlay,
        policy: ScriptedPolicy,
    ) -> TestRuntime {
        Runtime::new(AssistantPorts {
            provider: (),
            screen: (),
            input,
            audio,
            transcriber,
            overlay,
            policy,
        })
    }

    fn request(text: &str) -> UserRequest {
        UserRequest {
            text: text.to_owned(),
            source: CommandSource::Text,
        }
    }

    fn overlay_cue() -> OverlayCue {
        OverlayCue {
            id: OverlayId(1),
            annotation: Annotation::Text {
                at: Point::new(10, 20),
                text: "Display".to_owned(),
            },
        }
    }

    fn press_key() -> ActionProposal {
        ActionProposal(InputAction::PressKey {
            key: KeyName("Enter".to_owned()),
            modifiers: vec![Modifier::Control],
        })
    }

    fn click() -> ActionProposal {
        ActionProposal(InputAction::Click {
            at: Point::new(100, 200),
            button: MouseButton::Left,
        })
    }

    fn held_inputs() -> Vec<HeldInput> {
        vec![
            HeldInput::MouseButton(MouseButton::Left),
            HeldInput::Key(KeyName("Space".to_owned())),
        ]
    }

    #[test]
    fn queue_runs_one_active_job_at_a_time_in_submission_order() {
        let mut runtime = test_runtime(ScriptedPolicy::allow());
        let first = runtime.submit(request("first")).unwrap();
        let second = runtime.submit(request("second")).unwrap();
        assert_eq!((first, second), (JobId(1), JobId(2)));
        assert_eq!(runtime.active_job(), None);
        assert_eq!(
            runtime
                .jobs()
                .iter()
                .map(|job| job.status())
                .collect::<Vec<_>>(),
            vec![JobStatus::Queued, JobStatus::Queued]
        );

        assert_eq!(runtime.start_next(), Ok(Some(first)));
        assert_eq!(runtime.active_job(), Some(first));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Running);
        assert_eq!(runtime.start_next(), Err(RuntimeError::ActiveJob(first)));

        let third = runtime.submit(request("third")).unwrap();
        assert_eq!(third, JobId(3));
        assert_eq!(runtime.job(second).unwrap().status(), JobStatus::Queued);

        assert_eq!(runtime.complete_job(first), Ok(()));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Completed);
        assert_eq!(runtime.active_job(), None);

        assert_eq!(runtime.start_next(), Ok(Some(second)));
        assert_eq!(runtime.job(second).unwrap().status(), JobStatus::Running);
        assert_eq!(runtime.complete_job(second), Ok(()));
        assert_eq!(runtime.start_next(), Ok(Some(third)));
        assert_eq!(runtime.complete_job(third), Ok(()));
        assert_eq!(runtime.start_next(), Ok(None));
        assert_eq!(
            runtime
                .jobs()
                .iter()
                .map(|job| job.status())
                .collect::<Vec<_>>(),
            vec![
                JobStatus::Completed,
                JobStatus::Completed,
                JobStatus::Completed
            ]
        );
        assert_eq!(runtime.policy.ended_jobs, vec![first, second, third]);
    }

    #[test]
    fn stopping_a_queued_job_does_not_touch_active_job_resources() {
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        let mut runtime = make_runtime(
            ScriptedInput::new().with_held(held_inputs()),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            overlay,
            ScriptedPolicy::allow(),
        );
        let first = runtime.submit(request("first")).unwrap();
        let second = runtime.submit(request("second")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(first)));

        assert_eq!(runtime.stop(second), Ok(()));
        assert_eq!(runtime.job(second).unwrap().status(), JobStatus::Cancelled);
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Running);
        assert_eq!(runtime.active_job(), Some(first));
        assert_eq!(runtime.policy.ended_jobs, vec![second]);
        assert_eq!(runtime.input().controller().release_attempts, 0);
        assert_eq!(runtime.input().controller().held, held_inputs());
        assert_eq!(runtime.overlay.clear_attempts, 0);
        assert_eq!(runtime.overlay.len(), 1);
        assert_eq!(runtime.speech_state(), SpeechState::Idle);

        assert_eq!(runtime.complete_job(first), Ok(()));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Completed);
    }

    #[test]
    fn stopping_active_job_releases_input_mic_and_overlay_before_stopped() {
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        let mut runtime = make_runtime(
            ScriptedInput::new().with_held(held_inputs()),
            MockMicrophone::new(clip()),
            MockTranscriber::new("never used"),
            overlay,
            ScriptedPolicy::allow(),
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        let job = runtime.submit(request("open display")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.active_job(), None);
        {
            let input = runtime.input().controller();
            assert_eq!(input.release_attempts, 1);
            assert!(input.held.is_empty());
        }
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert!(!runtime.speech().capture().is_capturing());
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        assert_eq!(runtime.speech().transcriber().calls(), 0);
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert!(runtime.overlay.is_empty());
        assert_eq!(runtime.policy.ended_jobs, vec![job]);

        // A repeated stop is an idempotent no-op and does not re-clean.
        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        assert_eq!(runtime.overlay.clear_attempts, 1);
    }

    #[test]
    fn failed_cleanup_keeps_stopping_and_retries_only_unconfirmed_stages() {
        let mut microphone = MockMicrophone::new(clip());
        microphone.fail_next_cancel(MockAudioError("cancel failed"));
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        overlay.fail_next_clear();
        let mut runtime = make_runtime(
            ScriptedInput::new()
                .with_held(held_inputs())
                .failing_release(1),
            microphone,
            MockTranscriber::new("unused"),
            overlay,
            ScriptedPolicy::allow(),
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        let job = runtime.submit(request("open display")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        let error = runtime.stop(job).expect_err("all cleanup stages should fail");
        match error {
            RuntimeError::CleanupFailed {
                job_id: Some(failed_job),
                errors,
            } => {
                assert_eq!(failed_job, job);
                assert_eq!(
                    errors.input,
                    Some(InputError::Release(TestInputError::Release))
                );
                assert_eq!(
                    errors.speech,
                    Some(SpeechCleanupError::Capture(MockAudioError(
                        "cancel failed"
                    )))
                );
                assert_eq!(errors.overlay, Some(MockOverlayError::Unavailable));
                assert!(!errors.is_empty());
            }
            other => panic!("unexpected stop error: {:?}", other),
        }

        // Every independent stage was attempted, but none is reported done.
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_eq!(runtime.active_job(), Some(job));
        assert_eq!(runtime.policy.ended_jobs, vec![job]);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.input().controller().held, held_inputs());
        assert_eq!(runtime.speech_state(), SpeechState::Listening);
        assert!(runtime.speech().capture().is_capturing());
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.overlay.len(), 1);

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.active_job(), None);
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert!(!runtime.speech().capture().is_capturing());
        assert_eq!(
            runtime.speech().capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel
            ]
        );
        assert_eq!(runtime.overlay.clear_attempts, 2);
        assert!(runtime.overlay.is_empty());
    }

    #[test]
    fn speech_cleanup_failure_does_not_repeat_confirmed_input_or_overlay_cleanup() {
        let mut microphone = MockMicrophone::new(clip());
        microphone.fail_next_cancel(MockAudioError("cancel failed"));
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        let mut runtime = make_runtime(
            ScriptedInput::new().with_held(held_inputs()),
            microphone,
            MockTranscriber::new("unused"),
            overlay,
            ScriptedPolicy::allow(),
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        let job = runtime.submit(request("open display")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        let error = runtime.stop(job).expect_err("microphone cancel should fail");
        match error {
            RuntimeError::CleanupFailed {
                job_id: Some(failed_job),
                errors,
            } => {
                assert_eq!(failed_job, job);
                assert_eq!(errors.input, None);
                assert_eq!(
                    errors.speech,
                    Some(SpeechCleanupError::Capture(MockAudioError(
                        "cancel failed"
                    )))
                );
                assert_eq!(errors.overlay, None);
            }
            other => panic!("unexpected stop error: {:?}", other),
        }
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.speech_state(), SpeechState::Listening);
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert!(runtime.overlay.is_empty());

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert!(!runtime.speech().capture().is_capturing());
        assert_eq!(
            runtime.speech().capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel
            ]
        );
    }

    #[test]
    fn overlay_cleanup_failure_keeps_stopping_without_reclearing_confirmed_resources() {
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        overlay.fail_next_clear();
        let mut runtime = make_runtime(
            ScriptedInput::new().with_held(held_inputs()),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            overlay,
            ScriptedPolicy::allow(),
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        let job = runtime.submit(request("annotate screen")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        let error = runtime.stop(job).expect_err("overlay clear should fail");
        match error {
            RuntimeError::CleanupFailed {
                job_id: Some(failed_job),
                errors,
            } => {
                assert_eq!(failed_job, job);
                assert_eq!(errors.input, None);
                assert_eq!(errors.speech, None);
                assert_eq!(errors.overlay, Some(MockOverlayError::Unavailable));
            }
            other => panic!("unexpected stop error: {:?}", other),
        }
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.overlay.len(), 1);

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        assert_eq!(runtime.overlay.clear_attempts, 2);
        assert!(runtime.overlay.is_empty());
    }

    #[test]
    fn waiting_or_denied_policy_moves_job_to_waiting_without_executing_input() {
        for (policy, expected) in [
            (
                ScriptedPolicy::needs_confirmation(),
                ActionOutcome::NeedsConfirmation,
            ),
            (ScriptedPolicy::deny(), ActionOutcome::Denied),
        ] {
            let mut runtime = test_runtime(policy);
            let job = runtime.submit(request("press Enter")).unwrap();
            assert_eq!(runtime.start_next(), Ok(Some(job)));

            assert_eq!(runtime.perform_action(job, press_key()), Ok(expected));
            assert_eq!(
                runtime.job(job).unwrap().status(),
                JobStatus::WaitingForUser
            );
            assert_eq!(runtime.policy.reviews, 1);
            assert!(runtime.input().controller().executed.is_empty());
            // Entering WaitingForUser requires confirmed cleanup in job.rs.
            assert_eq!(runtime.input().controller().release_attempts, 1);
            assert!(!runtime.input().is_active());
            assert_eq!(runtime.overlay.clear_attempts, 1);

            assert_eq!(
                runtime.perform_action(job, press_key()),
                Err(ActionError::JobNotReady {
                    job_id: job,
                    status: JobStatus::WaitingForUser,
                })
            );
            assert_eq!(runtime.policy.reviews, 1);

            assert_eq!(runtime.resume_job(job), Ok(()));
            assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Running);
            assert_eq!(runtime.active_job(), Some(job));
            assert!(runtime.input().is_active());
            assert_eq!(runtime.input().controller().release_attempts, 1);
            assert_eq!(runtime.overlay.clear_attempts, 1);
            assert_eq!(runtime.stop(job), Ok(()));
            assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
            assert_eq!(runtime.input().controller().release_attempts, 2);
            assert_eq!(runtime.overlay.clear_attempts, 2);
        }
    }

    #[test]
    fn policy_error_waits_for_user_and_allows_review_after_explicit_resume() {
        let mut policy = ScriptedPolicy::allow();
        policy.fail_next_review = true;
        let mut runtime = test_runtime(policy);
        let job = runtime.submit(request("press Enter")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        assert_eq!(
            runtime.perform_action(job, press_key()),
            Err(ActionError::Policy(TestPolicyError))
        );
        assert_eq!(
            runtime.job(job).unwrap().status(),
            JobStatus::WaitingForUser
        );
        assert_eq!(runtime.policy.reviews, 1);
        assert!(runtime.input().controller().executed.is_empty());
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.overlay.clear_attempts, 1);

        assert_eq!(
            runtime.perform_action(job, press_key()),
            Err(ActionError::JobNotReady {
                job_id: job,
                status: JobStatus::WaitingForUser,
            })
        );
        assert_eq!(runtime.policy.reviews, 1);

        assert_eq!(runtime.resume_job(job), Ok(()));
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.perform_action(job, press_key()), Ok(ActionOutcome::Executed));
        assert_eq!(runtime.policy.reviews, 2);
        assert_eq!(
            runtime.input().controller().executed,
            vec![press_key().0]
        );
        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert_eq!(runtime.overlay.clear_attempts, 2);
    }

    #[test]
    fn policy_cleanup_failure_preserves_policy_error_and_stops_instead_of_waiting() {
        let mut microphone = MockMicrophone::new(clip());
        microphone.fail_next_cancel(MockAudioError("cancel failed"));
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        let mut policy = ScriptedPolicy::allow();
        policy.fail_next_review = true;
        let mut runtime = make_runtime(
            ScriptedInput::new()
                .with_held(held_inputs())
                .failing_release(1),
            microphone,
            MockTranscriber::new("unused"),
            overlay,
            policy,
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        let job = runtime.submit(request("press Enter")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        let error = runtime
            .perform_action(job, press_key())
            .expect_err("policy and cleanup should fail");
        match error {
            ActionError::Cleanup {
                policy: Some(TestPolicyError),
                errors,
            } => {
                assert_eq!(
                    errors.input,
                    Some(InputError::Release(TestInputError::Release))
                );
                assert_eq!(
                    errors.speech,
                    Some(SpeechCleanupError::Capture(MockAudioError(
                        "cancel failed"
                    )))
                );
                assert_eq!(errors.overlay, None);
            }
            other => panic!("unexpected action error: {:?}", other),
        }
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_ne!(
            runtime.job(job).unwrap().status(),
            JobStatus::WaitingForUser
        );
        assert_eq!(runtime.active_job(), Some(job));
        assert_eq!(runtime.policy.ended_jobs, vec![job]);
        assert_eq!(runtime.policy.reviews, 1);
        assert!(runtime.input().controller().executed.is_empty());
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.input().controller().held, held_inputs());
        assert_eq!(runtime.speech_state(), SpeechState::Listening);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        // Overlay cleanup was confirmed on the first attempt and is not redone.
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert!(runtime.overlay.is_empty());

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.active_job(), None);
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel
            ]
        );
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.policy.ended_jobs, vec![job]);
    }

    #[test]
    fn capture_started_while_waiting_is_cleaned_before_stopping_the_job() {
        let mut runtime = test_runtime(ScriptedPolicy::needs_confirmation());
        let job = runtime.submit(request("press Enter")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));
        assert_eq!(
            runtime.perform_action(job, press_key()),
            Ok(ActionOutcome::NeedsConfirmation)
        );
        assert_eq!(
            runtime.job(job).unwrap().status(),
            JobStatus::WaitingForUser
        );
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.overlay.clear_attempts, 1);

        assert_eq!(runtime.start_listening(), Ok(()));
        assert_eq!(runtime.speech_state(), SpeechState::Listening);
        assert_eq!(runtime.stop(job), Ok(()));

        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert!(!runtime.speech().capture().is_capturing());
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        // Input and overlay were already confirmed before waiting.
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.overlay.clear_attempts, 1);
    }

    #[test]
    fn denied_action_cleanup_failure_reports_no_policy_cause_and_stops_job() {
        let mut runtime = make_runtime(
            ScriptedInput::new()
                .with_held(held_inputs())
                .failing_release(1),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            CountingOverlay::new(),
            ScriptedPolicy::deny(),
        );
        let job = runtime.submit(request("press Enter")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        let error = runtime
            .perform_action(job, press_key())
            .expect_err("waiting-state cleanup should fail");
        match error {
            ActionError::Cleanup { policy: None, errors } => {
                assert_eq!(
                    errors.input,
                    Some(InputError::Release(TestInputError::Release))
                );
                assert_eq!(errors.speech, None);
                assert_eq!(errors.overlay, None);
            }
            other => panic!("unexpected action error: {:?}", other),
        }
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_eq!(runtime.active_job(), Some(job));
        assert_eq!(runtime.policy.reviews, 1);
        assert_eq!(runtime.policy.ended_jobs, vec![job]);
        assert!(runtime.input().controller().executed.is_empty());
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.input().controller().held, held_inputs());
        assert_eq!(runtime.overlay.clear_attempts, 1);

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.policy.reviews, 1);
    }

    #[test]
    fn allowed_action_executes_once_and_completion_waits_for_cleanup() {
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        let mut runtime = make_runtime(
            ScriptedInput::new().with_held(held_inputs()),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            overlay,
            ScriptedPolicy::allow(),
        );
        let job = runtime.submit(request("press Enter")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        assert_eq!(
            runtime.perform_action(job, press_key()),
            Ok(ActionOutcome::Executed)
        );
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Running);
        assert_eq!(
            runtime.input().controller().executed,
            vec![press_key().0]
        );
        assert_eq!(runtime.input().controller().release_attempts, 0);

        assert_eq!(runtime.complete_job(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Completed);
        assert_eq!(runtime.active_job(), None);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert!(runtime.overlay.is_empty());
        assert_eq!(runtime.policy.ended_jobs, vec![job]);
        assert_eq!(runtime.speech_state(), SpeechState::Idle);

        assert!(runtime.complete_job(job).is_err());
        assert!(
            runtime.perform_action(job, press_key()).is_err(),
            "a terminal job must not accept actions"
        );
        assert_eq!(runtime.input().controller().release_attempts, 1);
    }

    #[test]
    fn invalid_action_is_rejected_without_halting_or_spending_cleanup() {
        let mut runtime = test_runtime(ScriptedPolicy::allow());
        let job = runtime.submit(request("press malformed key")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));
        let invalid = ActionProposal(InputAction::PressKey {
            key: KeyName(String::new()),
            modifiers: Vec::new(),
        });

        assert_eq!(
            runtime.perform_action(job, invalid),
            Err(ActionError::Input(InputError::Invalid(
                InputValidationError::EmptyKeyName
            )))
        );
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Running);
        assert_eq!(runtime.active_job(), Some(job));
        assert!(runtime.input().is_active());
        assert!(runtime.input().controller().executed.is_empty());
        assert_eq!(runtime.input().controller().release_attempts, 0);
        assert_eq!(runtime.overlay.clear_attempts, 0);
        assert_eq!(
            runtime.policy.reviews, 0,
            "malformed input must be rejected before policy review"
        );

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
    }

    #[test]
    fn controller_failure_retries_release_and_never_marks_stopped_before_confirmation() {
        let held = held_inputs();
        let mut runtime = make_runtime(
            ScriptedInput::new()
                .failing_execute(1, held.clone())
                .failing_release(2),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            CountingOverlay::new(),
            ScriptedPolicy::allow(),
        );
        let job = runtime.submit(request("click Settings")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        assert_eq!(
            runtime.perform_action(job, click()),
            Err(ActionError::CleanupAfterInput {
                input: InputError::ControllerRelease {
                    execute: TestInputError::Execute,
                    release: TestInputError::Release,
                },
                errors: CleanupErrors {
                    input: Some(InputError::Release(TestInputError::Release)),
                    speech: None,
                    overlay: None,
                },
            })
        );
        // The coordinator tried release once; the runtime tried it once more
        // and both failed. The job must remain Stopping with holds tracked.
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_eq!(runtime.active_job(), Some(job));
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert_eq!(runtime.input().controller().held, held);
        assert_eq!(runtime.policy.ended_jobs, vec![job]);
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.speech_state(), SpeechState::Idle);

        assert_eq!(
            runtime.perform_action(job, click()),
            Err(ActionError::JobNotReady {
                job_id: job,
                status: JobStatus::Stopping,
            })
        );
        assert_eq!(runtime.input().controller().executed.len(), 1);

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.active_job(), None);
        assert_eq!(runtime.input().controller().release_attempts, 3);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.input().controller().release_attempts, 3);
    }

    #[test]
    fn controller_failure_with_successful_retry_stops_and_still_reports_input_error() {
        let held = held_inputs();
        let mut runtime = make_runtime(
            ScriptedInput::new()
                .failing_execute(1, held.clone())
                .failing_release(1),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            CountingOverlay::new(),
            ScriptedPolicy::allow(),
        );
        let job = runtime.submit(request("click Settings")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        assert_eq!(
            runtime.perform_action(job, click()),
            Err(ActionError::Input(InputError::ControllerRelease {
                execute: TestInputError::Execute,
                release: TestInputError::Release,
            }))
        );
        // The immediate coordinator release failed, but the runtime's cleanup
        // retry succeeded. Only now is the job reported Stopped.
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.active_job(), None);
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.policy.ended_jobs, vec![job]);
    }

    #[test]
    fn completion_cleanup_failure_stops_instead_of_reporting_completed() {
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        overlay.fail_next_clear();
        let mut runtime = make_runtime(
            ScriptedInput::new().with_held(held_inputs()),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            overlay,
            ScriptedPolicy::allow(),
        );
        let job = runtime.submit(request("finish work")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        let error = runtime
            .complete_job(job)
            .expect_err("overlay cleanup should fail");
        match error {
            RuntimeError::CleanupFailed {
                job_id: Some(failed_job),
                errors,
            } => {
                assert_eq!(failed_job, job);
                assert_eq!(errors.input, None);
                assert_eq!(errors.speech, None);
                assert_eq!(errors.overlay, Some(MockOverlayError::Unavailable));
            }
            other => panic!("unexpected completion error: {:?}", other),
        }
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_ne!(runtime.job(job).unwrap().status(), JobStatus::Completed);
        assert_eq!(runtime.active_job(), Some(job));
        assert_eq!(runtime.policy.ended_jobs, vec![job]);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.overlay.len(), 1);

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_ne!(runtime.job(job).unwrap().status(), JobStatus::Completed);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.overlay.clear_attempts, 2);
        assert!(runtime.overlay.is_empty());
    }

    #[test]
    fn failure_cleanup_must_finish_before_failed_or_safe_stop_is_reported() {
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        let mut runtime = make_runtime(
            ScriptedInput::new()
                .with_held(held_inputs())
                .failing_release(1),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            overlay,
            ScriptedPolicy::allow(),
        );
        let job = runtime.submit(request("work that errors")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));

        let error = runtime.fail_job(job).expect_err("input release should fail");
        match error {
            RuntimeError::CleanupFailed {
                job_id: Some(failed_job),
                errors,
            } => {
                assert_eq!(failed_job, job);
                assert_eq!(
                    errors.input,
                    Some(InputError::Release(TestInputError::Release))
                );
                assert_eq!(errors.speech, None);
                assert_eq!(errors.overlay, None);
            }
            other => panic!("unexpected failure error: {:?}", other),
        }
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_ne!(runtime.job(job).unwrap().status(), JobStatus::Failed);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.input().controller().held, held_inputs());
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert!(runtime.overlay.is_empty());

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.overlay.clear_attempts, 1);

        // A failure whose cleanup succeeds is reported Failed normally.
        let mut clean_runtime = test_runtime(ScriptedPolicy::allow());
        let second = clean_runtime.submit(request("another failure")).unwrap();
        assert_eq!(clean_runtime.start_next(), Ok(Some(second)));
        assert_eq!(clean_runtime.fail_job(second), Ok(()));
        assert_eq!(clean_runtime.job(second).unwrap().status(), JobStatus::Failed);
        assert_eq!(clean_runtime.active_job(), None);
        assert_eq!(clean_runtime.input().controller().release_attempts, 1);
        assert_eq!(clean_runtime.policy.ended_jobs, vec![second]);
        assert_eq!(clean_runtime.stop(second), Ok(()));
        assert_eq!(clean_runtime.input().controller().release_attempts, 1);
    }

    #[test]
    fn shutdown_closes_admission_before_cleanup_and_retries_to_confirmation() {
        let mut microphone = MockMicrophone::new(clip());
        microphone.fail_next_cancel(MockAudioError("cancel failed"));
        let mut overlay = CountingOverlay::new();
        overlay.show_cue(&overlay_cue());
        overlay.fail_next_clear();
        let mut runtime = make_runtime(
            ScriptedInput::new()
                .with_held(held_inputs())
                .failing_release(1),
            microphone,
            MockTranscriber::new("unused"),
            overlay,
            ScriptedPolicy::allow(),
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        let first = runtime.submit(request("first")).unwrap();
        let second = runtime.submit(request("second")).unwrap();
        let third = runtime.submit(request("third")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(first)));

        let error = runtime.shutdown().expect_err("first cleanup should fail");
        match error {
            RuntimeError::CleanupFailed {
                job_id: Some(failed_job),
                errors,
            } => {
                assert_eq!(failed_job, first);
                assert_eq!(
                    errors.input,
                    Some(InputError::Release(TestInputError::Release))
                );
                assert_eq!(
                    errors.speech,
                    Some(SpeechCleanupError::Capture(MockAudioError(
                        "cancel failed"
                    )))
                );
                assert_eq!(errors.overlay, Some(MockOverlayError::Unavailable));
            }
            other => panic!("unexpected shutdown error: {:?}", other),
        }

        // Admission closed before any fallible cleanup call and does not reopen.
        assert!(runtime.is_closed());
        assert!(!runtime.is_accepting());
        assert_eq!(
            runtime.submit(request("late request")),
            Err(RuntimeError::Closed)
        );
        assert_eq!(runtime.start_next(), Err(RuntimeError::Closed));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Stopping);
        assert_eq!(runtime.job(second).unwrap().status(), JobStatus::Cancelled);
        assert_eq!(runtime.job(third).unwrap().status(), JobStatus::Cancelled);
        assert_eq!(runtime.policy.ended_jobs, vec![first, second, third]);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.speech_state(), SpeechState::Listening);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        assert_eq!(runtime.overlay.clear_attempts, 1);
        assert_eq!(runtime.overlay.len(), 1);

        assert_eq!(runtime.shutdown(), Ok(()));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.job(second).unwrap().status(), JobStatus::Cancelled);
        assert_eq!(runtime.job(third).unwrap().status(), JobStatus::Cancelled);
        assert_eq!(runtime.active_job(), None);
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert!(runtime.input().controller().held.is_empty());
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel
            ]
        );
        assert_eq!(runtime.overlay.clear_attempts, 2);
        assert!(runtime.overlay.is_empty());

        // Repeated successful shutdown performs no adapter calls.
        assert_eq!(runtime.shutdown(), Ok(()));
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel
            ]
        );
        assert_eq!(runtime.overlay.clear_attempts, 2);
        assert_eq!(runtime.policy.ended_jobs, vec![first, second, third]);
        assert_eq!(runtime.resume_job(first), Err(RuntimeError::Closed));
    }

    #[test]
    fn shutdown_preserves_stopped_job_and_is_idempotent_without_active_job() {
        let mut runtime = test_runtime(ScriptedPolicy::allow());
        let first = runtime.submit(request("first")).unwrap();
        let second = runtime.submit(request("second")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(first)));
        assert_eq!(runtime.stop(first), Ok(()));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.overlay.clear_attempts, 1);

        assert_eq!(runtime.shutdown(), Ok(()));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.job(second).unwrap().status(), JobStatus::Cancelled);
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert_eq!(runtime.overlay.clear_attempts, 2);
        assert_eq!(runtime.policy.ended_jobs, vec![first, second]);

        assert_eq!(runtime.shutdown(), Ok(()));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.input().controller().release_attempts, 2);
        assert_eq!(runtime.overlay.clear_attempts, 2);
        assert_eq!(runtime.policy.ended_jobs, vec![first, second]);
    }

    #[test]
    fn stopped_job_is_not_resumed_in_place_and_needs_a_fresh_submission() {
        let mut runtime = test_runtime(ScriptedPolicy::allow());
        let job = runtime.submit(request("press Enter")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));
        assert_eq!(
            runtime.perform_action(job, press_key()),
            Ok(ActionOutcome::Executed)
        );
        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert!(!runtime.input().is_active());
        assert_eq!(runtime.input().controller().release_attempts, 1);

        assert_eq!(
            runtime.perform_action(job, press_key()),
            Err(ActionError::JobNotReady {
                job_id: job,
                status: JobStatus::Stopped,
            })
        );
        assert_eq!(runtime.policy.reviews, 1);
        assert_eq!(runtime.input().controller().executed.len(), 1);

        assert_eq!(
            runtime.resume_job(job),
            Err(RuntimeError::JobEnded(job))
        );
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.active_job(), None);
        assert!(!runtime.input().is_active());
        assert_eq!(runtime.input().controller().release_attempts, 1);
        assert_eq!(runtime.policy.reviews, 1);

        let fresh = runtime.submit(request("press Enter again")).unwrap();
        assert_ne!(fresh, job);
        assert_eq!(runtime.start_next(), Ok(Some(fresh)));
        assert!(runtime.input().is_active());
        assert_eq!(
            runtime.perform_action(fresh, press_key()),
            Ok(ActionOutcome::Executed)
        );
        assert_eq!(runtime.policy.reviews, 2);
        assert_eq!(runtime.input().controller().executed.len(), 2);
        assert_eq!(runtime.complete_job(fresh), Ok(()));
        assert_eq!(runtime.job(fresh).unwrap().status(), JobStatus::Completed);
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
    }

    #[test]
    fn queued_job_can_start_after_prior_stop_without_reopening_the_old_job() {
        let mut runtime = test_runtime(ScriptedPolicy::allow());
        let first = runtime.submit(request("first")).unwrap();
        let second = runtime.submit(request("second")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(first)));
        assert_eq!(
            runtime.perform_action(first, press_key()),
            Ok(ActionOutcome::Executed)
        );
        assert_eq!(runtime.stop(first), Ok(()));
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Stopped);
        assert!(!runtime.input().is_active());
        assert_eq!(runtime.input().controller().release_attempts, 1);

        assert_eq!(runtime.start_next(), Ok(Some(second)));
        assert!(runtime.input().is_active());
        assert_eq!(runtime.job(first).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.job(second).unwrap().status(), JobStatus::Running);
        assert_eq!(
            runtime.perform_action(second, click()),
            Ok(ActionOutcome::Executed)
        );
        assert_eq!(runtime.input().controller().executed.len(), 2);
        assert_eq!(runtime.complete_job(second), Ok(()));
        assert_eq!(runtime.job(second).unwrap().status(), JobStatus::Completed);
        assert_eq!(runtime.policy.ended_jobs, vec![first, second]);
    }

    #[test]
    fn voice_transcription_is_not_submitted_automatically() {
        let mut runtime = make_runtime(
            ScriptedInput::new(),
            MockMicrophone::new(clip()),
            MockTranscriber::new("show display settings"),
            CountingOverlay::new(),
            ScriptedPolicy::allow(),
        );
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert_eq!(runtime.start_listening(), Ok(()));
        assert_eq!(runtime.speech_state(), SpeechState::Listening);

        let transcription = runtime
            .finish_listening()
            .expect("mock transcription should succeed");
        assert_eq!(transcription.text, "show display settings");
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert!(runtime.jobs().is_empty());
        assert!(runtime.input().controller().executed.is_empty());
        assert_eq!(runtime.speech().transcriber().calls(), 1);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Stop]
        );

        let voice_job = runtime
            .submit(UserRequest {
                text: transcription.text,
                source: CommandSource::Voice,
            })
            .unwrap();
        assert_eq!(voice_job, JobId(1));
        assert_eq!(
            runtime.job(voice_job).unwrap().request.source,
            CommandSource::Voice
        );
        assert_eq!(
            runtime.finish_listening(),
            Err(VoiceError::Speech(SpeechError::InvalidTransition {
                action: SpeechAction::StopListening,
                state: SpeechState::Idle,
            }))
        );
        assert_eq!(runtime.speech().transcriber().calls(), 1);
    }

    #[test]
    fn pending_cleanup_blocks_finish_and_new_listening_until_mic_cancel_confirmed() {
        let mut microphone = MockMicrophone::new(clip());
        microphone.fail_next_cancel(MockAudioError("cancel failed"));
        let mut runtime = make_runtime(
            ScriptedInput::new(),
            microphone,
            MockTranscriber::new("must not be transcribed"),
            CountingOverlay::new(),
            ScriptedPolicy::allow(),
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        let job = runtime.submit(request("stop while listening")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));
        let error = runtime.stop(job).expect_err("mic cancel should fail");
        assert!(matches!(
            error,
            RuntimeError::CleanupFailed {
                job_id: Some(failed_job),
                ..
            } if failed_job == job
        ));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopping);
        assert_eq!(runtime.speech_state(), SpeechState::Listening);

        assert_eq!(runtime.finish_listening(), Err(VoiceError::Unavailable));
        assert_eq!(runtime.start_listening(), Err(VoiceError::Unavailable));
        assert_eq!(runtime.speech().transcriber().calls(), 0);
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        assert!(runtime.speech().capture().is_capturing());

        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert!(!runtime.speech().capture().is_capturing());
        assert_eq!(
            runtime.speech().capture().calls(),
            &[
                MockCaptureCall::Start,
                MockCaptureCall::Cancel,
                MockCaptureCall::Cancel
            ]
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        assert_eq!(runtime.speech_state(), SpeechState::Listening);
        assert_eq!(runtime.shutdown(), Ok(()));
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
    }

    #[test]
    fn shutdown_cancels_voice_capture_and_closes_voice_entrypoints() {
        let mut runtime = make_runtime(
            ScriptedInput::new(),
            MockMicrophone::new(clip()),
            MockTranscriber::new("unused"),
            CountingOverlay::new(),
            ScriptedPolicy::allow(),
        );
        assert_eq!(runtime.start_listening(), Ok(()));
        assert_eq!(runtime.shutdown(), Ok(()));
        assert!(runtime.is_closed());
        assert_eq!(runtime.speech_state(), SpeechState::Idle);
        assert!(!runtime.speech().capture().is_capturing());
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );

        assert_eq!(runtime.start_listening(), Err(VoiceError::Unavailable));
        assert_eq!(runtime.finish_listening(), Err(VoiceError::Unavailable));
        assert_eq!(
            runtime.speech().capture().calls(),
            &[MockCaptureCall::Start, MockCaptureCall::Cancel]
        );
        assert_eq!(runtime.speech().transcriber().calls(), 0);
    }

    #[test]
    fn unknown_and_invalid_job_operations_call_no_adapters() {
        let mut runtime = test_runtime(ScriptedPolicy::allow());
        let missing = JobId(99);
        assert_eq!(runtime.stop(missing), Err(RuntimeError::UnknownJob(missing)));
        assert_eq!(
            runtime.complete_job(missing),
            Err(RuntimeError::UnknownJob(missing))
        );
        assert_eq!(
            runtime.fail_job(missing),
            Err(RuntimeError::UnknownJob(missing))
        );
        assert_eq!(
            runtime.resume_job(missing),
            Err(RuntimeError::UnknownJob(missing))
        );
        assert_eq!(
            runtime.perform_action(missing, press_key()),
            Err(ActionError::UnknownJob(missing))
        );
        assert!(runtime.jobs().is_empty());
        assert_eq!(runtime.policy.reviews, 0);
        assert!(runtime.policy.ended_jobs.is_empty());
        assert_eq!(runtime.input().controller().release_attempts, 0);
        assert_eq!(runtime.overlay.clear_attempts, 0);

        let queued = runtime.submit(request("queued")).unwrap();
        assert_eq!(
            runtime.resume_job(queued),
            Err(RuntimeError::Transition(TransitionError {
                from: JobStatus::Queued,
                to: JobStatus::Running,
                kind: TransitionErrorKind::InvalidTransition,
            }))
        );
        assert_eq!(
            runtime.complete_job(queued),
            Err(RuntimeError::JobNotActive(queued))
        );
        assert_eq!(
            runtime.fail_job(queued),
            Err(RuntimeError::JobNotActive(queued))
        );
        assert_eq!(
            runtime.perform_action(queued, press_key()),
            Err(ActionError::JobNotReady {
                job_id: queued,
                status: JobStatus::Queued,
            })
        );
        assert_eq!(runtime.job(queued).unwrap().status(), JobStatus::Queued);
        assert_eq!(runtime.input().controller().release_attempts, 0);
        assert_eq!(runtime.overlay.clear_attempts, 0);
        assert_eq!(runtime.policy.reviews, 0);
    }

    #[test]
    fn permission_ledger_job_ending_revokes_runtime_grants_and_rejects_new_ones() {
        let mut runtime: LedgerRuntime = Runtime::new(AssistantPorts {
            provider: (),
            screen: (),
            input: ScriptedInput::new(),
            audio: MockMicrophone::new(clip()),
            transcriber: MockTranscriber::new("unused"),
            overlay: CountingOverlay::new(),
            policy: PermissionLedger::new(),
        });
        let job = runtime.submit(request("press Enter")).unwrap();
        assert_eq!(runtime.start_next(), Ok(Some(job)));
        let proposal = press_key();

        assert_eq!(
            runtime.perform_action(job, proposal.clone()),
            Ok(ActionOutcome::NeedsConfirmation)
        );
        assert_eq!(
            runtime.job(job).unwrap().status(),
            JobStatus::WaitingForUser
        );

        runtime
            .policy
            .grant_action(job, proposal.clone())
            .expect("explicit fixture approval should be recorded");
        assert_eq!(runtime.resume_job(job), Ok(()));
        assert_eq!(
            runtime.perform_action(job, proposal.clone()),
            Ok(ActionOutcome::Executed)
        );
        assert_eq!(runtime.stop(job), Ok(()));
        assert_eq!(runtime.job(job).unwrap().status(), JobStatus::Stopped);

        let review = ActionReview {
            job_id: job,
            proposal: proposal.clone(),
        };
        assert_eq!(runtime.policy.review_action(&review), Ok(PolicyDecision::Deny));
        assert_eq!(
            runtime.policy.grant_action(job, proposal),
            Err(AuthorizationError::JobEnded)
        );
    }

    #[test]
    fn cleanup_and_runtime_errors_have_clear_display_text() {
        let empty: CleanupErrors<TestInputError, MockAudioError, MockOverlayError> =
            CleanupErrors::new();
        assert!(empty.is_empty());
        assert_eq!(empty.to_string(), "no cleanup failures");

        let errors = CleanupErrors {
            input: Some(InputError::Release(TestInputError::Release)),
            speech: Some(SpeechCleanupError::Capture(MockAudioError("no device"))),
            overlay: Some(MockOverlayError::Unavailable),
        };
        assert!(!errors.is_empty());
        let cleanup_text = errors.to_string();
        assert!(cleanup_text.contains("input release failed"));
        assert!(cleanup_text.contains("microphone cancel failed: no device"));
        assert!(cleanup_text.contains("overlay clear failed"));

        let error: RuntimeErrorForTests = RuntimeError::CleanupFailed {
            job_id: Some(JobId(7)),
            errors,
        };
        let runtime_text = error.to_string();
        assert!(runtime_text.contains("still pending for job 7"));
        assert!(runtime_text.contains("no device"));
        let _: &dyn std::error::Error = &error;

        let transcribing =
            SpeechCleanupError::<MockAudioError>::Unconfirmed(SpeechState::Transcribing);
        assert!(transcribing.to_string().contains("Transcribing"));
        let policy_error: ActionError<
            TestInputError,
            MockAudioError,
            MockOverlayError,
            TestPolicyError,
        > = ActionError::Policy(TestPolicyError);
        assert!(policy_error.to_string().contains("policy review failed"));
        let voice_error: VoiceError<MockAudioError, MockAudioError> = VoiceError::Unavailable;
        assert!(voice_error.to_string().contains("unavailable"));
        let action_cleanup: ActionError<
            TestInputError,
            MockAudioError,
            MockOverlayError,
            TestPolicyError,
        > = ActionError::Cleanup {
            policy: Some(TestPolicyError),
            errors: CleanupErrors::new(),
        };
        let action_text = action_cleanup.to_string();
        assert!(action_text.contains("policy review failed"));
        assert!(action_text.contains("cleanup remains pending"));

        let action_input_cleanup: ActionError<
            TestInputError,
            MockAudioError,
            MockOverlayError,
            TestPolicyError,
        > = ActionError::CleanupAfterInput {
            input: InputError::ControllerRelease {
                execute: TestInputError::Execute,
                release: TestInputError::Release,
            },
            errors: CleanupErrors {
                input: Some(InputError::Release(TestInputError::Release)),
                speech: None,
                overlay: None,
            },
        };
        let input_cleanup_text = action_input_cleanup.to_string();
        assert!(input_cleanup_text.contains("input action was not completed"));
        assert!(input_cleanup_text.contains("cleanup remains pending"));
    }
}
