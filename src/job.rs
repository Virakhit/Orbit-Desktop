//! Job vocabulary shared by the assistant's boundaries.
//!
//! These types carry data only. Queueing, transitions, persistence, and
//! cancellation behavior are not implemented here.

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Stable identifier for this job.
    pub id: JobId,
    /// The request that created the job.
    pub request: UserRequest,
    /// Last reported lifecycle state.
    pub status: JobStatus,
}

/// Vocabulary for reporting a job's lifecycle.
///
/// Transitions and the conditions for entering each state are not implemented
/// in this scaffold.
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
