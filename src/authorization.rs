//! Review points for permissions before sensitive or effective actions.
//!
//! Only request and decision vocabulary is defined. There is no policy logic,
//! consent storage, prompt UI, grant scope, revocation, or enforcement here.

use crate::input::ActionProposal;
use crate::job::JobId;
use crate::provider::ProviderSelection;
use crate::screen::CaptureTarget;

/// A proposed action submitted for a permission and safety review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionReview {
    /// Job that would perform the action.
    pub job_id: JobId,
    /// Untrusted action proposed for that job.
    pub proposal: ActionProposal,
}

/// The job, screen target, and provider destination involved in a proposed
/// screen capture or transmission.
///
/// This is only the first review seam. Previewing, redaction, per-job grants,
/// destination changes, and withdrawal of permission are not modeled yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenShareRequest {
    /// Job that would use the screen content.
    pub job_id: JobId,
    /// Display, window, or display region involved.
    pub target: CaptureTarget,
    /// Provider and model that would receive images.
    pub destination: ProviderSelection,
}

/// Outcome requested from a policy review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PolicyDecision {
    /// The action may proceed under the policy's existing scope.
    Allow,
    /// The runtime must ask the user before proceeding.
    NeedsConfirmation,
    /// The action must not proceed.
    Deny,
}

/// Port for reviewing effective actions and screen sharing.
///
/// A real implementation must be supplied later. This scaffold does not
/// enforce any decision and must not be treated as a security boundary.
pub trait PermissionPolicy {
    /// Adapter-specific failure type.
    type Error;

    /// Reviews one proposed input action for its job.
    fn review_action(
        &mut self,
        review: &ActionReview,
    ) -> Result<PolicyDecision, Self::Error>;

    /// Reviews whether screen content may be captured and sent to a destination.
    fn review_screen_share(
        &mut self,
        request: &ScreenShareRequest,
    ) -> Result<PolicyDecision, Self::Error>;
}
