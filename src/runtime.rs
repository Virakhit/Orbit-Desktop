//! Front-door and adapter-grouping contracts for a future runtime.
//!
//! No orchestrator, queue, event loop, scheduler, or concrete adapter is
//! included.

use crate::job::{Job, JobId, UserRequest};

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
/// Constructing this value would not run, check, or enforce anything. No port
/// has a concrete implementation in this scaffold.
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
