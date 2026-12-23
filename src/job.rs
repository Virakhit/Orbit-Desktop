//! Job vocabulary and lifecycle rules shared by the assistant's boundaries.
//!
//! These types carry job data and enforce status-transition ordering only.
//! Queueing, running actions, releasing held input, re-observing the screen,
//! persistence, and recording result summaries belong to a future runtime and
//! its adapters. The runtime acknowledges cleanup through [`Job`] before a job
//! may report a state that requires cleanup to be complete.

/// Identifies a user request handled by Orbit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(pub u64);

/// The channel that produced a request's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandSource {
    /// The user typed the command.
    Text,
    /// The text came from speech transcription.
    Voice,
}

/// A user's command after any speech transcription has completed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRequest {
    /// The command text, whether typed or transcribed.
    pub text: String,
    /// Where the command text came from.
    pub source: CommandSource,
}

/// A job and the last status reported for it.
///
/// Construct a job with [`Job::new`] and read its lifecycle state with
/// [`Job::status`]. The status cannot be assigned directly, so every status
/// change must pass through the checked transition methods on `Job`.
///
/// ```compile_fail
/// use orbit_desktop::job::{CommandSource, Job, JobId, JobStatus, UserRequest};
///
/// let mut job = Job::new(
///     JobId(1),
///     UserRequest {
///         text: "example".to_owned(),
///         source: CommandSource::Text,
///     },
/// );
/// job.status = JobStatus::Completed;
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Stable identifier for this job.
    pub id: JobId,
    /// The request that created the job.
    pub request: UserRequest,
    status: JobStatus,
    cleanup_complete: bool,
}

/// Vocabulary for reporting a job's lifecycle.
///
/// Read the current state with [`Job::status`]. [`JobStatus::can_transition_to`]
/// describes which status edges exist; [`Job`]'s transition methods additionally
/// enforce cleanup prerequisites before a job may leave active work or report a
/// final outcome. Changing status records only the lifecycle step; the runtime
/// remains responsible for reaching a safe point, releasing held input and
/// temporary resources, and verifying outcomes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobStatus {
    /// Accepted and waiting to run.
    Queued,
    /// Currently being worked on.
    Running,
    /// Waiting for clarification, consent, or another user decision.
    WaitingForUser,
    /// Temporarily set aside so another job can use the UI.
    Paused,
    /// Stop requested; cleanup and a safe stopping point are still pending.
    Stopping,
    /// Stopped at a safe point. Changes already made are not undone.
    Stopped,
    /// Finished, with success limited to what Orbit could verify.
    Completed,
    /// Ended with an error or an outcome that could not be completed.
    Failed,
    /// Dropped without being run or resumed.
    Cancelled,
}

impl JobStatus {
    /// Returns whether `self` may transition directly to `next` at the status
    /// level.
    ///
    /// This predicate describes lifecycle edges only. Some allowed edges also
    /// require cleanup to be acknowledged on the [`Job`] before the
    /// corresponding operation succeeds. In particular, an operation may
    /// return [`TransitionErrorKind::CleanupPending`] even when this method
    /// returns `true`.
    ///
    /// `Stopped` is reachable only through `Stopping`, never directly from
    /// `Running`, so a job is not reported as safely stopped before cleanup
    /// and a safe stopping point. [`JobStatus::Completed`],
    /// [`JobStatus::Failed`], and [`JobStatus::Cancelled`] have no outgoing
    /// transitions. [`JobStatus::Stopped`] is not terminal because an explicit
    /// user command may resume it.
    pub fn can_transition_to(self, next: JobStatus) -> bool {
        use JobStatus::*;

        matches!(
            (self, next),
            (Queued, Running)
                | (Queued, Cancelled)
                | (Running, WaitingForUser)
                | (Running, Paused)
                | (Running, Stopping)
                | (Running, Completed)
                | (Running, Failed)
                | (WaitingForUser, Running)
                | (WaitingForUser, Stopping)
                | (WaitingForUser, Cancelled)
                | (Paused, Running)
                | (Paused, Stopping)
                | (Paused, Cancelled)
                | (Stopping, Stopped)
                | (Stopped, Running)
                | (Stopped, Cancelled)
        )
    }

    /// Returns whether no further transition is allowed from this status.
    ///
    /// [`JobStatus::Stopped`] is intentionally not terminal: it can be resumed
    /// on an explicit user request or cancelled.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
        )
    }
}

/// Why a lifecycle operation was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransitionErrorKind {
    /// The current status cannot enter the requested status through the
    /// attempted operation.
    InvalidTransition,
    /// The status edge is valid, but required cleanup or safe-point work has
    /// not been acknowledged yet with [`Job::mark_cleanup_complete`].
    CleanupPending,
}

/// A lifecycle operation was rejected without changing the job.
///
/// `from` is the job's status when the operation was attempted and `to` is the
/// status the operation would have entered. `kind` distinguishes an invalid
/// status edge from an allowed edge whose cleanup precondition is not met. The
/// same `from`/`to` pair can be reachable through a different operation: for
/// example, `start` rejects `Paused -> Running`, but `resume` accepts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TransitionError {
    /// Status of the job when the operation was attempted.
    pub from: JobStatus,
    /// Status the rejected operation would have entered.
    pub to: JobStatus,
    /// Reason the operation was rejected.
    pub kind: TransitionErrorKind,
}

impl TransitionError {
    fn invalid(from: JobStatus, to: JobStatus) -> Self {
        Self {
            from,
            to,
            kind: TransitionErrorKind::InvalidTransition,
        }
    }

    fn cleanup_pending(from: JobStatus, to: JobStatus) -> Self {
        Self {
            from,
            to,
            kind: TransitionErrorKind::CleanupPending,
        }
    }
}

impl std::fmt::Display for TransitionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.kind {
            TransitionErrorKind::InvalidTransition => {
                write!(
                    formatter,
                    "cannot transition job from {:?} to {:?}",
                    self.from, self.to
                )
            }
            TransitionErrorKind::CleanupPending => {
                write!(
                    formatter,
                    "cannot transition job from {:?} to {:?} before cleanup is complete",
                    self.from, self.to
                )
            }
        }
    }
}

impl std::error::Error for TransitionError {}

impl Job {
    /// Creates a newly accepted job in [`JobStatus::Queued`].
    pub fn new(id: JobId, request: UserRequest) -> Self {
        Self {
            id,
            request,
            status: JobStatus::Queued,
            cleanup_complete: false,
        }
    }

    /// Returns the job's current lifecycle status.
    ///
    /// The status can only be changed through the checked lifecycle methods on
    /// [`Job`]; it cannot be assigned directly.
    pub fn status(&self) -> JobStatus {
        self.status
    }

    /// Acknowledges that runtime cleanup and safe-point work is complete.
    ///
    /// Call this only after the runtime has actually canceled actions that
    /// have not started, released every mouse button and key Orbit was
    /// holding, waited for started actions to reach a safe point, and released
    /// job-owned temporary resources such as screen images. This method only
    /// records the acknowledgement; it cannot perform, verify, or retry any
    /// cleanup. Calling it in a status where cleanup is not needed or already
    /// recorded is idempotent and does not change the status.
    ///
    /// Acknowledgment is required while [`JobStatus::Running`] before
    /// [`Job::wait_for_user`], [`Job::pause`], [`Job::complete`], or
    /// [`Job::fail`], and while [`JobStatus::Stopping`] before
    /// [`Job::finish_stop`]. Entering `Running` again through [`Job::start`] or
    /// [`Job::resume`], or requesting a stop through [`Job::request_stop`],
    /// clears the acknowledgement so fresh cleanup must be confirmed. A
    /// transition that succeeds from `WaitingForUser`, `Paused`, or `Stopped`
    /// to `Cancelled` relies on the acknowledgement that was required before
    /// entering that safe state.
    pub fn mark_cleanup_complete(&mut self) {
        self.cleanup_complete = true;
    }

    /// Starts a queued job and moves it to [`JobStatus::Running`].
    ///
    /// Accepted only from [`JobStatus::Queued`]. Cleanup is marked pending
    /// again on entry. Returning interrupted work to running uses
    /// [`Job::resume`].
    pub fn start(&mut self) -> Result<(), TransitionError> {
        if self.status != JobStatus::Queued {
            return Err(self.invalid(JobStatus::Running));
        }
        self.transition(JobStatus::Running, false, false)
    }

    /// Returns an interrupted job to [`JobStatus::Running`].
    ///
    /// Accepted from [`JobStatus::WaitingForUser`], [`JobStatus::Paused`], and
    /// [`JobStatus::Stopped`]. The caller must only call this after the user
    /// explicitly asks to continue or supplies the awaited decision, and must
    /// observe the screen and focus again before sending further actions.
    /// Changes already made are kept; this method only updates the status.
    /// Cleanup is marked pending again because resumed work can hold input and
    /// create temporary resources again.
    ///
    /// This is the job-vocabulary rule only: `Job` neither stores nor restores
    /// permission state. A higher-level runtime may end job-scoped permissions
    /// when stopping and reject in-place resume of a stopped job; that policy
    /// must be enforced before calling this method.
    pub fn resume(&mut self) -> Result<(), TransitionError> {
        match self.status {
            JobStatus::WaitingForUser | JobStatus::Paused | JobStatus::Stopped => {
                self.transition(JobStatus::Running, false, false)
            }
            _ => Err(self.invalid(JobStatus::Running)),
        }
    }

    /// Moves a running job to [`JobStatus::WaitingForUser`].
    ///
    /// Accepted only from [`JobStatus::Running`] after cleanup has been
    /// acknowledged with [`Job::mark_cleanup_complete`]. Use when
    /// clarification, consent, or another user decision is required. No
    /// pending actions may be sent while waiting; cleanup remains acknowledged
    /// until the job resumes.
    pub fn wait_for_user(&mut self) -> Result<(), TransitionError> {
        self.transition(JobStatus::WaitingForUser, true, true)
    }

    /// Pauses a running job at a safe point.
    ///
    /// Accepted only from [`JobStatus::Running`] after cleanup has been
    /// acknowledged with [`Job::mark_cleanup_complete`]. The caller must have
    /// canceled actions that have not started, released held mouse buttons and
    /// keys, and waited for started actions to reach a safe point before
    /// acknowledging cleanup. Changes already made and partial results remain
    /// valid and are not undone by pausing. Cleanup remains acknowledged while
    /// paused and is marked pending again on [`Job::resume`].
    pub fn pause(&mut self) -> Result<(), TransitionError> {
        self.transition(JobStatus::Paused, true, true)
    }

    /// Records a stop request and moves the job to [`JobStatus::Stopping`].
    ///
    /// Accepted from [`JobStatus::Running`], [`JobStatus::WaitingForUser`],
    /// and [`JobStatus::Paused`]. A queued job has not run and is dropped with
    /// [`Job::cancel`] instead. Jobs already `Stopping`, `Stopped`, or terminal
    /// reject the request; a runtime receiving a repeated stop can inspect
    /// [`Job::status`] and treat it as already handled.
    ///
    /// This method only records the request and marks cleanup pending. The
    /// caller must cancel actions not yet started, release held input, avoid
    /// sending new actions, and wait for started actions to reach a safe
    /// point. Only then may it call [`Job::mark_cleanup_complete`] followed by
    /// [`Job::finish_stop`].
    pub fn request_stop(&mut self) -> Result<(), TransitionError> {
        self.transition(JobStatus::Stopping, false, false)
    }

    /// Marks a stopping job as [`JobStatus::Stopped`] at a safe point.
    ///
    /// Accepted only from [`JobStatus::Stopping`] after cleanup has been
    /// acknowledged with [`Job::mark_cleanup_complete`]. The caller must
    /// already have completed cleanup and reached a safe stopping point,
    /// keeping changes already made. A running job cannot jump directly to
    /// stopped, a stopping job cannot report another outcome, and without the
    /// cleanup acknowledgement this returns
    /// [`TransitionErrorKind::CleanupPending`] and leaves the job `Stopping`.
    pub fn finish_stop(&mut self) -> Result<(), TransitionError> {
        self.transition(JobStatus::Stopped, true, true)
    }

    /// Moves a running job to [`JobStatus::Completed`].
    ///
    /// Accepted only from [`JobStatus::Running`] after cleanup has been
    /// acknowledged with [`Job::mark_cleanup_complete`]. The caller must only
    /// report completion for success it could actually verify and only after
    /// releasing job-owned temporary resources. If cleanup is still pending,
    /// the job stays `Running` and this returns
    /// [`TransitionErrorKind::CleanupPending`]. This method neither verifies
    /// nor stores a result summary.
    pub fn complete(&mut self) -> Result<(), TransitionError> {
        self.transition(JobStatus::Completed, true, true)
    }

    /// Moves a running job to [`JobStatus::Failed`].
    ///
    /// Accepted only from [`JobStatus::Running`] after cleanup has been
    /// acknowledged with [`Job::mark_cleanup_complete`]. Use for an error or
    /// an outcome that could not be completed, including releasing job-owned
    /// temporary resources before reporting the terminal result. A stopping
    /// job must reach [`JobStatus::Stopped`] instead of reporting failure
    /// before safe cleanup.
    pub fn fail(&mut self) -> Result<(), TransitionError> {
        self.transition(JobStatus::Failed, true, true)
    }

    /// Drops an unfinished job without running or resuming it.
    ///
    /// A [`JobStatus::Queued`] job has never run or held resources, so it can
    /// be cancelled immediately. From [`JobStatus::WaitingForUser`],
    /// [`JobStatus::Paused`], and [`JobStatus::Stopped`], cleanup must already
    /// be acknowledged (as required before entering those states); otherwise
    /// this returns [`TransitionErrorKind::CleanupPending`]. A running job must
    /// stop through [`Job::request_stop`], [`Job::mark_cleanup_complete`], and
    /// [`Job::finish_stop`] so started actions can reach a safe point. A
    /// stopping job must finish stopping, and completed, failed, or cancelled
    /// jobs are terminal. Changes already made are not undone.
    pub fn cancel(&mut self) -> Result<(), TransitionError> {
        if self.status == JobStatus::Queued {
            return self.transition(JobStatus::Cancelled, false, true);
        }
        self.transition(JobStatus::Cancelled, true, true)
    }

    fn transition(
        &mut self,
        next: JobStatus,
        requires_cleanup: bool,
        cleanup_after: bool,
    ) -> Result<(), TransitionError> {
        if !self.status.can_transition_to(next) {
            return Err(self.invalid(next));
        }
        if requires_cleanup && !self.cleanup_complete {
            return Err(TransitionError::cleanup_pending(self.status, next));
        }
        self.status = next;
        self.cleanup_complete = cleanup_after;
        Ok(())
    }

    fn invalid(&self, to: JobStatus) -> TransitionError {
        TransitionError::invalid(self.status, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Operation = fn(&mut Job) -> Result<(), TransitionError>;

    const ALL_STATUSES: [JobStatus; 9] = [
        JobStatus::Queued,
        JobStatus::Running,
        JobStatus::WaitingForUser,
        JobStatus::Paused,
        JobStatus::Stopping,
        JobStatus::Stopped,
        JobStatus::Completed,
        JobStatus::Failed,
        JobStatus::Cancelled,
    ];

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Op {
        Start,
        Resume,
        WaitForUser,
        Pause,
        RequestStop,
        FinishStop,
        Complete,
        Fail,
        Cancel,
    }

    const ALL_OPERATIONS: [Op; 9] = [
        Op::Start,
        Op::Resume,
        Op::WaitForUser,
        Op::Pause,
        Op::RequestStop,
        Op::FinishStop,
        Op::Complete,
        Op::Fail,
        Op::Cancel,
    ];

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Expected {
        Ok {
            status: JobStatus,
            cleanup_complete: bool,
        },
        Rejected {
            to: JobStatus,
            kind: TransitionErrorKind,
        },
    }

    impl Op {
        fn function(self) -> Operation {
            match self {
                Op::Start => Job::start,
                Op::Resume => Job::resume,
                Op::WaitForUser => Job::wait_for_user,
                Op::Pause => Job::pause,
                Op::RequestStop => Job::request_stop,
                Op::FinishStop => Job::finish_stop,
                Op::Complete => Job::complete,
                Op::Fail => Job::fail,
                Op::Cancel => Job::cancel,
            }
        }

        fn expected(self, from: JobStatus, cleanup: bool) -> Expected {
            use JobStatus::*;
            use TransitionErrorKind::*;

            let cleanup_result = |to: JobStatus, cleanup_after: bool| {
                if cleanup {
                    Expected::Ok {
                        status: to,
                        cleanup_complete: cleanup_after,
                    }
                } else {
                    Expected::Rejected {
                        to,
                        kind: CleanupPending,
                    }
                }
            };

            match self {
                Op::Start => match from {
                    Queued => Expected::Ok {
                        status: Running,
                        cleanup_complete: false,
                    },
                    _ => Expected::Rejected {
                        to: Running,
                        kind: InvalidTransition,
                    },
                },
                Op::Resume => match from {
                    WaitingForUser | Paused | Stopped => Expected::Ok {
                        status: Running,
                        cleanup_complete: false,
                    },
                    _ => Expected::Rejected {
                        to: Running,
                        kind: InvalidTransition,
                    },
                },
                Op::WaitForUser => match from {
                    Running => cleanup_result(WaitingForUser, true),
                    _ => Expected::Rejected {
                        to: WaitingForUser,
                        kind: InvalidTransition,
                    },
                },
                Op::Pause => match from {
                    Running => cleanup_result(Paused, true),
                    _ => Expected::Rejected {
                        to: Paused,
                        kind: InvalidTransition,
                    },
                },
                Op::RequestStop => match from {
                    Running | WaitingForUser | Paused => Expected::Ok {
                        status: Stopping,
                        cleanup_complete: false,
                    },
                    _ => Expected::Rejected {
                        to: Stopping,
                        kind: InvalidTransition,
                    },
                },
                Op::FinishStop => match from {
                    Stopping => cleanup_result(Stopped, true),
                    _ => Expected::Rejected {
                        to: Stopped,
                        kind: InvalidTransition,
                    },
                },
                Op::Complete => match from {
                    Running => cleanup_result(Completed, true),
                    _ => Expected::Rejected {
                        to: Completed,
                        kind: InvalidTransition,
                    },
                },
                Op::Fail => match from {
                    Running => cleanup_result(Failed, true),
                    _ => Expected::Rejected {
                        to: Failed,
                        kind: InvalidTransition,
                    },
                },
                Op::Cancel => match from {
                    Queued => Expected::Ok {
                        status: Cancelled,
                        cleanup_complete: true,
                    },
                    WaitingForUser | Paused | Stopped => cleanup_result(Cancelled, true),
                    _ => Expected::Rejected {
                        to: Cancelled,
                        kind: InvalidTransition,
                    },
                },
            }
        }
    }

    fn sample_request() -> UserRequest {
        UserRequest {
            text: "Open Windows Settings to the Display page".to_owned(),
            source: CommandSource::Text,
        }
    }

    fn sample_job() -> Job {
        Job::new(JobId(7), sample_request())
    }

    fn canonical_cleanup_complete(status: JobStatus) -> bool {
        matches!(
            status,
            JobStatus::WaitingForUser
                | JobStatus::Paused
                | JobStatus::Stopped
                | JobStatus::Completed
                | JobStatus::Failed
                | JobStatus::Cancelled
        )
    }

    fn job_with_cleanup(status: JobStatus, cleanup_complete: bool) -> Job {
        let mut job = sample_job();
        job.status = status;
        job.cleanup_complete = cleanup_complete;
        job
    }

    fn job_in(status: JobStatus) -> Job {
        job_with_cleanup(status, canonical_cleanup_complete(status))
    }

    fn stopped_job_after_cleanup() -> Job {
        let mut job = sample_job();
        job.start().expect("queued job should start");
        job.request_stop()
            .expect("running job should begin stopping");
        job.mark_cleanup_complete();
        job.finish_stop()
            .expect("cleaned-up stopping job should stop");
        assert_eq!(job.status(), JobStatus::Stopped);
        assert!(job.cleanup_complete);
        job
    }

    fn assert_rejected(
        job: &mut Job,
        to: JobStatus,
        kind: TransitionErrorKind,
        operation: Operation,
    ) {
        let before = job.clone();
        let error = operation(job).expect_err("operation should be rejected");

        assert_eq!(
            error,
            TransitionError {
                from: before.status(),
                to,
                kind,
            }
        );
        assert_eq!(*job, before, "a rejected operation must not change the job");
    }

    fn assert_invalid(job: &mut Job, to: JobStatus, operation: Operation) {
        assert_rejected(job, to, TransitionErrorKind::InvalidTransition, operation);
    }

    fn assert_cleanup_pending(job: &mut Job, to: JobStatus, operation: Operation) {
        assert_rejected(job, to, TransitionErrorKind::CleanupPending, operation);
    }

    fn assert_all_operations_rejected(job: &mut Job) {
        assert_invalid(job, JobStatus::Running, Job::start);
        assert_invalid(job, JobStatus::Running, Job::resume);
        assert_invalid(job, JobStatus::WaitingForUser, Job::wait_for_user);
        assert_invalid(job, JobStatus::Paused, Job::pause);
        assert_invalid(job, JobStatus::Stopping, Job::request_stop);
        assert_invalid(job, JobStatus::Stopped, Job::finish_stop);
        assert_invalid(job, JobStatus::Completed, Job::complete);
        assert_invalid(job, JobStatus::Failed, Job::fail);
        assert_invalid(job, JobStatus::Cancelled, Job::cancel);
    }

    #[test]
    fn new_job_starts_queued_and_status_is_readable() {
        let request = UserRequest {
            text: "Turn on dark mode".to_owned(),
            source: CommandSource::Voice,
        };
        let job = Job::new(JobId(41), request.clone());

        assert_eq!(job.id, JobId(41));
        assert_eq!(job.request, request);
        assert_eq!(job.status(), JobStatus::Queued);
        assert!(!job.cleanup_complete);
    }

    #[test]
    fn normal_sequence_requires_cleanup_before_idle_and_completion() {
        let mut job = sample_job();
        let initial = job.clone();

        job.start().expect("queued job should start");
        assert_eq!(job.status(), JobStatus::Running);

        assert_cleanup_pending(&mut job, JobStatus::WaitingForUser, Job::wait_for_user);
        job.mark_cleanup_complete();
        assert_eq!(job.status(), JobStatus::Running);
        job.wait_for_user()
            .expect("cleaned-up running job should wait");
        assert_eq!(job.status(), JobStatus::WaitingForUser);

        job.resume()
            .expect("waiting job should resume after user responds");
        assert_eq!(job.status(), JobStatus::Running);

        assert_cleanup_pending(&mut job, JobStatus::Paused, Job::pause);
        job.mark_cleanup_complete();
        job.pause().expect("cleaned-up running job should pause");
        assert_eq!(job.status(), JobStatus::Paused);

        job.resume().expect("paused job should resume on request");
        assert_eq!(job.status(), JobStatus::Running);

        assert_cleanup_pending(&mut job, JobStatus::Completed, Job::complete);
        job.mark_cleanup_complete();
        assert_eq!(job.status(), JobStatus::Running);
        job.complete()
            .expect("cleaned-up running job should complete");
        assert_eq!(job.status(), JobStatus::Completed);
        assert!(job.status().is_terminal());
        assert_eq!(job.id, initial.id);
        assert_eq!(job.request, initial.request);
    }

    #[test]
    fn failure_is_reported_only_after_cleanup_and_is_terminal() {
        let mut job = sample_job();
        job.start().expect("queued job should start");

        assert_cleanup_pending(&mut job, JobStatus::Failed, Job::fail);
        assert_eq!(job.status(), JobStatus::Running);
        assert!(!job.status().is_terminal());

        job.mark_cleanup_complete();
        assert_eq!(job.status(), JobStatus::Running);
        job.fail().expect("cleaned-up running job should fail");
        assert_eq!(job.status(), JobStatus::Failed);
        assert!(job.status().is_terminal());
        assert_all_operations_rejected(&mut job);
    }

    #[test]
    fn stop_stays_nonterminal_until_cleanup_and_safe_point_are_acknowledged() {
        let mut job = sample_job();

        assert_invalid(&mut job, JobStatus::Stopping, Job::request_stop);
        job.start().expect("queued job should start");

        job.mark_cleanup_complete();
        assert_invalid(&mut job, JobStatus::Stopped, Job::finish_stop);
        assert_eq!(job.status(), JobStatus::Running);

        job.request_stop()
            .expect("running job should begin stopping");
        assert_eq!(job.status(), JobStatus::Stopping);
        assert!(!job.cleanup_complete);
        assert_cleanup_pending(&mut job, JobStatus::Stopped, Job::finish_stop);
        assert_eq!(job.status(), JobStatus::Stopping);

        job.mark_cleanup_complete();
        assert_eq!(job.status(), JobStatus::Stopping);
        assert_invalid(&mut job, JobStatus::Completed, Job::complete);
        assert_invalid(&mut job, JobStatus::Failed, Job::fail);
        assert_invalid(&mut job, JobStatus::Cancelled, Job::cancel);

        job.finish_stop()
            .expect("cleaned-up stopping job should stop");
        assert_eq!(job.status(), JobStatus::Stopped);
        assert!(!job.status().is_terminal());

        job.resume().expect("stopped job should resume on request");
        assert_eq!(job.status(), JobStatus::Running);
        assert_cleanup_pending(&mut job, JobStatus::Paused, Job::pause);
    }

    #[test]
    fn stop_from_running_waiting_or_paused_requires_fresh_cleanup() {
        for &from in &[
            JobStatus::Running,
            JobStatus::WaitingForUser,
            JobStatus::Paused,
        ] {
            let mut job = job_in(from);

            job.request_stop().expect("stop should be recorded");
            assert_eq!(job.status(), JobStatus::Stopping, "from {:?}", from);
            assert!(!job.cleanup_complete, "from {:?}", from);
            assert_cleanup_pending(&mut job, JobStatus::Stopped, Job::finish_stop);

            job.mark_cleanup_complete();
            job.finish_stop().expect("stop should finish after cleanup");
            assert_eq!(job.status(), JobStatus::Stopped, "from {:?}", from);
        }
    }

    #[test]
    fn stop_request_is_rejected_for_queued_stopping_stopped_and_terminal_jobs() {
        for &from in &[
            JobStatus::Queued,
            JobStatus::Stopping,
            JobStatus::Stopped,
            JobStatus::Completed,
            JobStatus::Failed,
            JobStatus::Cancelled,
        ] {
            for &cleanup in &[false, true] {
                let mut job = job_with_cleanup(from, cleanup);
                assert_invalid(&mut job, JobStatus::Stopping, Job::request_stop);
            }
        }
    }

    #[test]
    fn finish_stop_requires_stopping_state_and_cleanup() {
        for &from in &ALL_STATUSES {
            for &cleanup in &[false, true] {
                let mut job = job_with_cleanup(from, cleanup);

                if from == JobStatus::Stopping {
                    if cleanup {
                        job.finish_stop()
                            .expect("cleaned-up stopping job should stop");
                        assert_eq!(job.status(), JobStatus::Stopped);
                    } else {
                        assert_cleanup_pending(&mut job, JobStatus::Stopped, Job::finish_stop);
                    }
                } else {
                    assert_invalid(&mut job, JobStatus::Stopped, Job::finish_stop);
                }
            }
        }
    }

    #[test]
    fn queued_job_cancels_immediately_without_running_or_cleanup() {
        let mut job = sample_job();
        assert!(!job.cleanup_complete);

        job.cancel().expect("queued job should be cancellable");
        assert_eq!(job.status(), JobStatus::Cancelled);
        assert!(job.status().is_terminal());
        assert_all_operations_rejected(&mut job);
    }

    #[test]
    fn waiting_and_paused_jobs_can_be_cancelled_without_resuming() {
        for &target in &[JobStatus::WaitingForUser, JobStatus::Paused] {
            let mut job = sample_job();
            job.start().expect("queued job should start");
            job.mark_cleanup_complete();

            match target {
                JobStatus::WaitingForUser => job
                    .wait_for_user()
                    .expect("cleaned-up job should wait for the user"),
                JobStatus::Paused => job.pause().expect("cleaned-up job should pause"),
                _ => unreachable!(),
            }
            assert_eq!(job.status(), target);

            job.cancel().expect("idle cleaned-up job should cancel");
            assert_eq!(job.status(), JobStatus::Cancelled, "from {:?}", target);
            assert!(job.status().is_terminal());
            assert_all_operations_rejected(&mut job);
        }
    }

    #[test]
    fn waiting_or_paused_job_without_cleanup_acknowledgement_cannot_cancel() {
        for &from in &[JobStatus::WaitingForUser, JobStatus::Paused] {
            let mut job = job_with_cleanup(from, false);

            assert_cleanup_pending(&mut job, JobStatus::Cancelled, Job::cancel);
            assert_eq!(job.status(), from);
            assert!(!job.status().is_terminal());

            job.mark_cleanup_complete();
            job.cancel()
                .expect("cancellation should work after cleanup");
            assert_eq!(job.status(), JobStatus::Cancelled);
        }
    }

    #[test]
    fn stopped_job_can_be_cancelled_without_resuming_after_safe_stop() {
        let mut job = sample_job();
        job.start().expect("queued job should start");
        job.request_stop().expect("stop should be requested");
        job.mark_cleanup_complete();
        job.finish_stop().expect("job should reach a safe stop");
        assert_eq!(job.status(), JobStatus::Stopped);

        job.cancel()
            .expect("stopped job should be dropped without resuming");
        assert_eq!(job.status(), JobStatus::Cancelled);
        assert!(job.status().is_terminal());
        assert_all_operations_rejected(&mut job);
    }

    #[test]
    fn running_and_stopping_jobs_cannot_cancel_even_after_cleanup_acknowledgement() {
        let mut running = sample_job();
        running.start().expect("queued job should start");
        running.mark_cleanup_complete();
        assert_invalid(&mut running, JobStatus::Cancelled, Job::cancel);
        assert_eq!(running.status(), JobStatus::Running);

        let mut stopping = sample_job();
        stopping.start().expect("queued job should start");
        stopping.request_stop().expect("stop should be requested");
        stopping.mark_cleanup_complete();
        assert_invalid(&mut stopping, JobStatus::Cancelled, Job::cancel);
        assert_eq!(stopping.status(), JobStatus::Stopping);

        stopping
            .finish_stop()
            .expect("stopping job should finish stopping");
        assert_eq!(stopping.status(), JobStatus::Stopped);
        stopping
            .cancel()
            .expect("stopped job may then be cancelled");
        assert_eq!(stopping.status(), JobStatus::Cancelled);
    }

    #[test]
    fn start_and_resume_accept_different_sources_and_reset_cleanup() {
        let mut queued = sample_job();
        assert_invalid(&mut queued, JobStatus::Running, Job::resume);

        for &from in &[
            JobStatus::WaitingForUser,
            JobStatus::Paused,
            JobStatus::Stopped,
        ] {
            let mut job = job_in(from);
            assert!(
                job.cleanup_complete,
                "canonical {:?} job should already be clean",
                from
            );

            assert_invalid(&mut job, JobStatus::Running, Job::start);
            job.resume().expect("interrupted job should resume");
            assert_eq!(job.status(), JobStatus::Running, "from {:?}", from);
            assert!(!job.cleanup_complete, "resume must require fresh cleanup");
            assert_cleanup_pending(&mut job, JobStatus::Completed, Job::complete);
        }
    }

    #[test]
    fn resume_from_stopped_rearms_cleanup_before_any_cleanup_gated_transition() {
        let mut job = stopped_job_after_cleanup();
        let before_resume = job.clone();

        // Job-layer contract snapshot: `Stopped` is nonterminal here and an
        // explicit user request may resume it. `Runtime` applies a stricter
        // job-scoped permission policy and rejects in-place resume of a stopped
        // job; permission state is outside `Job`.
        job.resume()
            .expect("stopped job should remain resumable at the job layer");
        assert_eq!(job.status(), JobStatus::Running);
        assert!(!job.cleanup_complete, "resume must rearm cleanup");
        assert_eq!(job.id, before_resume.id);
        assert_eq!(job.request, before_resume.request);

        // The acknowledgement that allowed Stopped must not authorize any
        // outcome or safe state on the resumed run.
        assert_cleanup_pending(&mut job, JobStatus::WaitingForUser, Job::wait_for_user);
        assert_cleanup_pending(&mut job, JobStatus::Paused, Job::pause);
        assert_cleanup_pending(&mut job, JobStatus::Completed, Job::complete);
        assert_cleanup_pending(&mut job, JobStatus::Failed, Job::fail);
        assert_invalid(&mut job, JobStatus::Stopped, Job::finish_stop);
        assert_invalid(&mut job, JobStatus::Cancelled, Job::cancel);
        assert_invalid(&mut job, JobStatus::Running, Job::start);
        assert_invalid(&mut job, JobStatus::Running, Job::resume);
        assert_eq!(job.status(), JobStatus::Running);
        assert!(!job.cleanup_complete);
    }

    #[test]
    fn resumed_stopped_job_requires_fresh_cleanup_for_completion_and_a_later_stop() {
        let mut completing = stopped_job_after_cleanup();
        completing.resume().expect("stopped job should resume");
        assert_cleanup_pending(&mut completing, JobStatus::Completed, Job::complete);
        completing.mark_cleanup_complete();
        completing
            .complete()
            .expect("fresh cleanup acknowledgement should permit completion");
        assert_eq!(completing.status(), JobStatus::Completed);
        assert!(completing.status().is_terminal());
        assert_all_operations_rejected(&mut completing);

        let mut stopped_again = stopped_job_after_cleanup();
        stopped_again.resume().expect("stopped job should resume");
        stopped_again.mark_cleanup_complete();
        stopped_again
            .request_stop()
            .expect("resumed job should accept another stop request");
        assert_eq!(stopped_again.status(), JobStatus::Stopping);
        assert!(
            !stopped_again.cleanup_complete,
            "a new stop must discard prior cleanup acknowledgement"
        );
        assert_cleanup_pending(&mut stopped_again, JobStatus::Stopped, Job::finish_stop);
        assert_eq!(stopped_again.status(), JobStatus::Stopping);

        stopped_again.mark_cleanup_complete();
        stopped_again
            .finish_stop()
            .expect("fresh cleanup acknowledgement should permit Stopped again");
        assert_eq!(stopped_again.status(), JobStatus::Stopped);
        assert!(!stopped_again.status().is_terminal());
    }

    #[test]
    fn cleanup_acknowledgement_does_not_unlock_invalid_transitions() {
        let mut queued = sample_job();
        queued.mark_cleanup_complete();
        assert_invalid(&mut queued, JobStatus::WaitingForUser, Job::wait_for_user);
        assert_invalid(&mut queued, JobStatus::Paused, Job::pause);
        assert_invalid(&mut queued, JobStatus::Stopping, Job::request_stop);
        assert_invalid(&mut queued, JobStatus::Stopped, Job::finish_stop);
        assert_invalid(&mut queued, JobStatus::Completed, Job::complete);
        assert_invalid(&mut queued, JobStatus::Failed, Job::fail);
        assert_eq!(queued.status(), JobStatus::Queued);

        queued.start().expect("queued job should start");
        assert!(!queued.cleanup_complete);
        assert_cleanup_pending(&mut queued, JobStatus::Completed, Job::complete);

        queued.mark_cleanup_complete();
        queued.mark_cleanup_complete();
        assert_eq!(queued.status(), JobStatus::Running);
        assert_invalid(&mut queued, JobStatus::Stopped, Job::finish_stop);
        assert_invalid(&mut queued, JobStatus::Cancelled, Job::cancel);
        assert_invalid(&mut queued, JobStatus::Running, Job::start);
        assert_invalid(&mut queued, JobStatus::Running, Job::resume);
        assert_eq!(queued.status(), JobStatus::Running);
    }

    #[test]
    fn terminal_states_reject_every_operation_even_when_cleanup_is_marked() {
        for &status in &[
            JobStatus::Completed,
            JobStatus::Failed,
            JobStatus::Cancelled,
        ] {
            for &cleanup in &[false, true] {
                let mut job = job_with_cleanup(status, cleanup);

                assert_all_operations_rejected(&mut job);
                job.mark_cleanup_complete();
                assert_eq!(job.status(), status);
                assert_all_operations_rejected(&mut job);
            }
        }
    }

    #[test]
    fn allowed_status_edges_are_exactly_the_documented_matrix() {
        use JobStatus::*;

        let allowed: &[(JobStatus, JobStatus)] = &[
            (Queued, Running),
            (Queued, Cancelled),
            (Running, WaitingForUser),
            (Running, Paused),
            (Running, Stopping),
            (Running, Completed),
            (Running, Failed),
            (WaitingForUser, Running),
            (WaitingForUser, Stopping),
            (WaitingForUser, Cancelled),
            (Paused, Running),
            (Paused, Stopping),
            (Paused, Cancelled),
            (Stopping, Stopped),
            (Stopped, Running),
            (Stopped, Cancelled),
        ];

        for &from in &ALL_STATUSES {
            for &to in &ALL_STATUSES {
                assert_eq!(
                    from.can_transition_to(to),
                    allowed.contains(&(from, to)),
                    "unexpected edge {:?} -> {:?}",
                    from,
                    to
                );
            }
        }
    }

    #[test]
    fn terminal_states_are_completed_failed_and_cancelled_only() {
        for &status in &ALL_STATUSES {
            let expected = matches!(
                status,
                JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
            );

            assert_eq!(status.is_terminal(), expected, "status {:?}", status);
        }
    }

    #[test]
    fn every_operation_enforces_lifecycle_and_cleanup_preconditions() {
        for &operation in &ALL_OPERATIONS {
            for &from in &ALL_STATUSES {
                for &cleanup in &[false, true] {
                    let mut job = job_with_cleanup(from, cleanup);
                    let before = job.clone();
                    let expected = operation.expected(from, cleanup);
                    let function = operation.function();
                    let result = function(&mut job);

                    match expected {
                        Expected::Ok {
                            status,
                            cleanup_complete,
                        } => {
                            assert!(
                                result.is_ok(),
                                "operation {:?} should succeed from {:?} with cleanup={} but got {:?}",
                                operation,
                                from,
                                cleanup,
                                result
                            );
                            assert_eq!(
                                job.status(),
                                status,
                                "operation {:?} from {:?}",
                                operation,
                                from
                            );
                            assert_eq!(
                                job.cleanup_complete, cleanup_complete,
                                "operation {:?} from {:?}",
                                operation, from
                            );
                            assert_eq!(job.id, before.id);
                            assert_eq!(job.request, before.request);
                        }
                        Expected::Rejected { to, kind } => {
                            let expected_error = TransitionError { from, to, kind };
                            assert_eq!(
                                result.err(),
                                Some(expected_error),
                                "operation {:?} from {:?} with cleanup={}",
                                operation,
                                from,
                                cleanup
                            );
                            assert_eq!(
                                job, before,
                                "operation {:?} from {:?} must be unchanged",
                                operation, from
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn transition_error_reports_statuses_and_reason() {
        let mut stopped = job_in(JobStatus::Stopped);
        let invalid = stopped
            .complete()
            .expect_err("stopped job must resume before completing");

        assert_eq!(
            invalid,
            TransitionError {
                from: JobStatus::Stopped,
                to: JobStatus::Completed,
                kind: TransitionErrorKind::InvalidTransition,
            }
        );
        let invalid_message = invalid.to_string();
        assert!(invalid_message.contains("Stopped"));
        assert!(invalid_message.contains("Completed"));
        assert!(!invalid_message.contains("cleanup"));

        let mut running = job_in(JobStatus::Running);
        let pending = running
            .complete()
            .expect_err("running job must clean up before completing");

        assert_eq!(
            pending,
            TransitionError {
                from: JobStatus::Running,
                to: JobStatus::Completed,
                kind: TransitionErrorKind::CleanupPending,
            }
        );
        let pending_message = pending.to_string();
        assert!(pending_message.contains("Running"));
        assert!(pending_message.contains("Completed"));
        assert!(pending_message.contains("cleanup"));
        assert_eq!(running.status(), JobStatus::Running);

        let _: &dyn std::error::Error = &invalid;
        let _: &dyn std::error::Error = &pending;
    }
}
