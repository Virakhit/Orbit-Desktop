//! Permission review vocabulary and an in-memory ledger of explicit user decisions.
//!
//! The module defines the request and decision types plus [`PermissionLedger`],
//! which evaluates those requests against decisions recorded by the caller. It
//! never grants access by default. It does not prompt the user, capture or send
//! screen content, inject input, or enforce a [`PolicyDecision`]. A runtime must
//! act on its answer. The scaffold runtime enforces action decisions through its
//! input path. Screen capture and transmission are outside that path.
//!
//! [`PermissionLedger`] also has additive, purpose-bound screen-sharing methods
//! (`*_screen_share_consent`). They bind a decision to a declared
//! [`ScreenSharePurpose`] in addition to the job, capture area, and
//! provider/model destination. They are still in-memory policy bookkeeping;
//! they do not add a consent UI, preview or redaction, capture, or sending.
//!
//! Action permissions are bound to the job, exact proposal, and observed
//! [`ActionTargetScope`]. A review without a scope is denied, and changing the
//! target, topology, or target state requires a new matching grant.

use std::collections::HashSet;
use std::convert::Infallible;
use std::fmt;

use crate::input::{validate_proposal, ActionProposal};
use crate::job::JobId;
use crate::provider::ProviderSelection;
use crate::screen::{CaptureTarget, DisplayId, WindowId};

/// Observed target and state scope to which an action permission is bound.
///
/// A grant, denial, or revocation applies only to the exact job, proposal,
/// and this target scope. The guard adapter owns the revision semantics; the
/// runtime supplies these values from validated fresh evidence. A changed
/// window, display, topology, or target state is a different scope and needs
/// its own decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActionTargetScope {
    /// Top-level target window.
    pub window: WindowId,
    /// Display on which the target or pointer currently sits.
    pub display: DisplayId,
    /// Display topology/scaling snapshot identity reported by the adapter.
    pub topology_revision: u64,
    /// Target geometry/content/layout snapshot identity reported by the
    /// adapter.
    pub target_revision: u64,
}

/// A proposed action submitted for a permission and safety review.
///
/// [`PermissionLedger`] treats the job, exact proposal, and exact observed
/// target scope as the authorization scope. A missing scope (`None`) is never
/// granted: reviewing it returns [`PolicyDecision::Deny`]. Focus, command
/// clarity, and risk remain outside this data and must be checked by the
/// runtime before acting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionReview {
    /// Job that would perform the action.
    pub job_id: JobId,
    /// Untrusted action proposed for that job.
    pub proposal: ActionProposal,
    /// Target/state scope observed for this review. `None` represents a
    /// missing scope and is denied rather than matched to any grant.
    pub target: Option<ActionTargetScope>,
}

/// The job, screen target, and provider destination involved in a proposed
/// screen capture or transmission.
///
/// [`PermissionLedger`] evaluates these fields as the scope of an explicit
/// screen-sharing permission. Previewing, redaction, capture status,
/// withdrawal, and the act of sending images are not performed or enforced by
/// this module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenShareRequest {
    /// Job that would use the screen content.
    pub job_id: JobId,
    /// Display, window, or display region involved.
    pub target: CaptureTarget,
    /// Provider and model that would receive images.
    pub destination: ProviderSelection,
}

/// The reason a job needs screen content, as disclosed to the user before the
/// first image is sent.
///
/// This is opaque consent text, not a policy tag or an instruction. The ledger
/// neither displays nor interprets it. Matching uses the whole value verbatim:
/// it is never trimmed or case-folded, so a purpose that differs by even one
/// whitespace character is a different purpose and needs its own decision. An
/// empty or whitespace-only purpose is incomplete and is always denied. The
/// caller must show this exact text to the user before recording a grant; the
/// ledger cannot check that it did.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ScreenSharePurpose(pub String);

/// A screen-sharing request carrying the purpose disclosed to the user.
///
/// This is the input to the additive purpose-bound methods on
/// [`PermissionLedger`]: [`PermissionLedger::grant_screen_share_consent`],
/// [`PermissionLedger::deny_screen_share_consent`],
/// [`PermissionLedger::revoke_screen_share_consent`], and
/// [`PermissionLedger::review_screen_share_consent`]. Such decisions match the
/// job, capture area, and provider/model destination as well as the exact
/// [`ScreenSharePurpose`]. A grant recorded through the purpose-unaware
/// [`PermissionLedger::grant_screen_share`] path does not satisfy one of these
/// requests.
///
/// Recording a grant asserts that the caller already told the user what the
/// image is for, which display, window, or region it comes from, and which
/// provider and model will receive it; that the user could inspect a preview
/// and hide content; and that the user explicitly allowed this scope. None of
/// that is implemented or verified here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenShareConsentRequest {
    /// Job that would use the screen content.
    pub job_id: JobId,
    /// Reason for the capture that was disclosed to the user.
    pub purpose: ScreenSharePurpose,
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
/// [`PermissionLedger`] is an in-memory implementation backed by explicit user
/// decisions. This port does not execute actions, capture or send screen
/// content, prompt the user, or enforce a decision by itself. A runtime must
/// call it before each effective action or sharing step and honor the result.
/// The scaffold runtime uses this port for action review.
pub trait PermissionPolicy {
    /// Adapter-specific failure type.
    type Error;

    /// Reviews one proposed input action for its job and observed target scope.
    ///
    /// Return [`PolicyDecision::Deny`] when `review.target` is `None`. An `Allow`
    /// requires a current grant for the exact job, proposal, and
    /// [`ActionTargetScope`], including the window, display, topology revision,
    /// and target revision. A denied or revoked grant cannot authorize execution.
    ///
    /// Custom policy adapters must enforce these checks themselves. The runtime
    /// supplies observed scope and rechecks policy before execution. It cannot
    /// validate how the adapter matches or stores its grants.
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

/// Why an attempt to record an explicit permission decision was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthorizationError {
    /// The action proposal is incomplete or fails structural input validation.
    IncompleteAction,
    /// The screen-sharing scope has no usable destination or capture area.
    IncompleteScreenShareScope,
    /// The job has ended, so its permissions are closed and no new decision can
    /// be recorded for it.
    JobEnded,
}

impl fmt::Display for AuthorizationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::IncompleteAction => "action proposal is incomplete or invalid",
            Self::IncompleteScreenShareScope => "screen-sharing scope is incomplete",
            Self::JobEnded => "job has ended",
        };
        f.write_str(message)
    }
}

impl std::error::Error for AuthorizationError {}

/// Why an attempt to record a purpose-bound screen-sharing decision was
/// rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenShareConsentError {
    /// The purpose is absent or contains only whitespace.
    IncompletePurpose,
    /// The capture area has zero size, or the destination omits the provider
    /// or model.
    IncompleteScope,
    /// The job has ended, so its permissions are closed and no new decision can
    /// be recorded for it.
    JobEnded,
}

impl fmt::Display for ScreenShareConsentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::IncompletePurpose => "screen-sharing purpose is missing or blank",
            Self::IncompleteScope => "screen-sharing scope is incomplete",
            Self::JobEnded => "job has ended",
        };
        f.write_str(message)
    }
}

impl std::error::Error for ScreenShareConsentError {}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActionScope {
    job_id: JobId,
    proposal: ActionProposal,
    target: ActionTargetScope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScreenShareScope {
    job_id: JobId,
    target: CaptureTarget,
    destination: ProviderSelection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScreenShareConsentScope {
    job_id: JobId,
    purpose: ScreenSharePurpose,
    target: CaptureTarget,
    destination: ProviderSelection,
}

/// In-memory state of explicit user decisions for actions and screen sharing.
///
/// A newly created ledger grants nothing: a complete request is answered with
/// [`PolicyDecision::NeedsConfirmation`] until the caller records an explicit
/// approval for the user. Callers must only invoke the `grant_*` methods after
/// the user has actually allowed that specific scope. The ledger cannot verify
/// who approved a request or enforce a decision outside its own methods.
///
/// A decision is limited to one job and its exact scope:
///
/// - Action grants, denials, and revocations match the exact job,
///   [`ActionProposal`], and [`ActionTargetScope`]. An action review without
///   an observed target scope is denied, and there is no targetless grant
///   path that can authorize it or a different target.
/// - Screen-sharing decisions match the provider and model, and cover only
///   their capture area. An approved display includes regions on that display;
///   an approved region includes contained regions. Expanding the area,
///   changing the destination, or using another job needs a new decision.
/// - A Window's geometry is unknown here, so it is never assumed to contain or
///   be contained by a display or region. For conflict checks, a window is
///   conservatively treated as possibly overlapping them and other windows.
/// - Recording a denial or revocation removes overlapping grants, and a new
///   grant removes conflicting blocks, so stale state cannot reactivate old
///   approvals. A narrower re-grant never restores a revoked wider grant.
/// - Ending a job clears its state, makes every later review return
///   [`PolicyDecision::Deny`], and rejects new decisions for that job.
///
/// # Purpose-bound screen sharing
///
/// The `*_screen_share_consent` methods keep a separate set of screen-sharing
/// decisions that additionally match on [`ScreenSharePurpose`]. They use the
/// same target-coverage rules as the purpose-unaware screen methods above:
/// an approved display covers regions on that display, an approved region
/// covers contained regions, and a window matches only itself.
///
/// - The purpose must be non-empty after trimming. It is then compared
///   verbatim, without normalization.
/// - Only the same job, exact purpose, destination, and a target contained in
///   the granted, refused, or withdrawn area match. Different purposes are
///   separate decisions: denying or revoking one purpose does not drop another
///   purpose's grants.
/// - Approvals are never shared between the two screen-sharing families. A
///   purpose-bound review never allows on the strength of a purpose-unaware
///   [`Self::grant_screen_share`], and [`Self::review_screen_share`] never
///   allows on the strength of a purpose-bound grant.
/// - Refusals and withdrawals are conservative across both families. A
///   purpose-unaware denial or revocation discards every overlapping
///   screen-sharing grant (any purpose) for the same job and destination, and
///   its block also denies purpose-bound requests. A purpose-bound denial or
///   revocation discards overlapping grants of that same purpose and any
///   purpose-unaware grants for that job and destination; its block covers
///   purpose-bound requests for that purpose and purpose-unaware reviews. A
///   denial for one purpose does not discard another purpose's grant.
/// - Any new grant clears overlapping refusal blocks: a purpose-bound grant
///   clears blocks for that same purpose and purpose-unaware blocks, while a
///   purpose-unaware grant clears blocks of both families for the same job and
///   destination. A grant never creates approval for the other family.
/// - Callers adopting the purpose-bound methods should use them for every
///   screen-sharing grant, refusal, revocation, and review.
///   [`Self::end_job`] closes both families.
/// - A grant is reusable for every review within its scope, including
///   continuous images. Reviewing never consumes it. There is no wall-clock
///   expiry or one-time screen-sharing approval in this module.
#[derive(Debug, Clone, Default)]
pub struct PermissionLedger {
    action_grants: Vec<ActionScope>,
    action_blocks: Vec<ActionScope>,
    screen_grants: Vec<ScreenShareScope>,
    screen_blocks: Vec<ScreenShareScope>,
    screen_consent_grants: Vec<ScreenShareConsentScope>,
    screen_consent_blocks: Vec<ScreenShareConsentScope>,
    ended_jobs: HashSet<JobId>,
}

impl PermissionLedger {
    /// Creates an empty ledger that has recorded no user decisions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an explicit user approval for one concrete action on one job
    /// and observed target scope.
    ///
    /// The approval is reusable only for the identical job, proposal, and
    /// target scope until it is denied, revoked, or the job ends. It does not
    /// authorize the same proposal on a different target, topology, or target
    /// state. A new approval also replaces an earlier denial of the identical
    /// scope.
    pub fn grant_action(
        &mut self,
        job_id: JobId,
        proposal: ActionProposal,
        target: ActionTargetScope,
    ) -> Result<(), AuthorizationError> {
        ensure_action_complete(&proposal)?;
        self.ensure_job_open(job_id)?;
        let scope = ActionScope {
            job_id,
            proposal,
            target,
        };
        self.action_blocks.retain(|blocked| blocked != &scope);
        if !self.action_grants.contains(&scope) {
            self.action_grants.push(scope);
        }
        Ok(())
    }

    /// Records an explicit user refusal for one concrete action on one job
    /// and target scope.
    ///
    /// Any approval of that exact scope is discarded. Later reviews of the
    /// same job, proposal, and target scope return [`PolicyDecision::Deny`].
    pub fn deny_action(
        &mut self,
        job_id: JobId,
        proposal: ActionProposal,
        target: ActionTargetScope,
    ) -> Result<(), AuthorizationError> {
        self.block_action(job_id, proposal, target)
    }

    /// Records that the user withdrew permission for one concrete action on
    /// one job and target scope.
    ///
    /// Any approval of that exact scope is discarded. Later reviews of the
    /// same job, proposal, and target scope return [`PolicyDecision::Deny`]
    /// until the user explicitly grants that exact scope again through
    /// [`Self::grant_action`].
    pub fn revoke_action(
        &mut self,
        job_id: JobId,
        proposal: ActionProposal,
        target: ActionTargetScope,
    ) -> Result<(), AuthorizationError> {
        self.block_action(job_id, proposal, target)
    }

    /// Records an explicit user approval to share the given capture area with
    /// one destination for one job.
    ///
    /// The approval covers only targets contained in `target` (see the type
    /// documentation), the same destination, and the same job. It replaces
    /// earlier blocks that may overlap the newly approved area because the user
    /// has supplied a newer explicit decision. This includes purpose-bound
    /// refusal blocks, but it does not create purpose-bound approval.
    pub fn grant_screen_share(
        &mut self,
        job_id: JobId,
        target: CaptureTarget,
        destination: ProviderSelection,
    ) -> Result<(), AuthorizationError> {
        ensure_screen_scope_complete(&target, &destination)?;
        self.ensure_job_open(job_id)?;
        let scope = ScreenShareScope {
            job_id,
            target,
            destination,
        };

        // Drop conflicting blocks, or this new approval could never take effect.
        self.screen_blocks.retain(|blocked| {
            blocked.job_id != job_id
                || blocked.destination != scope.destination
                || !targets_may_overlap(&blocked.target, &scope.target)
        });
        // A newer explicit approval also supersedes purpose-bound refusal
        // blocks in its area. It does not create purpose-bound approval, so the
        // purpose-bound flow must still obtain its own grant.
        self.screen_consent_blocks.retain(|blocked| {
            blocked.job_id != job_id
                || blocked.destination != scope.destination
                || !targets_may_overlap(&blocked.target, &scope.target)
        });
        // The new grant subsumes older grants that are contained in it.
        self.screen_grants.retain(|grant| {
            grant.job_id != job_id
                || grant.destination != scope.destination
                || !target_covers(&scope.target, &grant.target)
        });
        if !self.screen_grants.contains(&scope) {
            self.screen_grants.push(scope);
        }
        Ok(())
    }

    /// Records an explicit user refusal to share the given scope.
    ///
    /// Any grant that may overlap the refused area for the same job and
    /// destination is discarded. Later requests contained in the refused scope
    /// return [`PolicyDecision::Deny`]; requests outside it need a new decision
    /// rather than reusing stale permission. Overlapping purpose-bound grants
    /// are discarded too because this refusal is not limited to one purpose.
    pub fn deny_screen_share(
        &mut self,
        job_id: JobId,
        target: CaptureTarget,
        destination: ProviderSelection,
    ) -> Result<(), AuthorizationError> {
        self.block_screen_share(job_id, target, destination)
    }

    /// Records that the user withdrew screen-sharing permission for a scope.
    ///
    /// Any grant that may overlap the withdrawn area for the same job and
    /// destination is discarded. Later requests contained in the withdrawn
    /// scope return [`PolicyDecision::Deny`]. Requests outside it return
    /// [`PolicyDecision::NeedsConfirmation`] and require a new explicit grant;
    /// revoking a permission therefore cannot be bypassed with a narrower
    /// request or an automatic re-prompt. Overlapping purpose-bound grants are
    /// discarded too because this withdrawal is not limited to one purpose.
    pub fn revoke_screen_share(
        &mut self,
        job_id: JobId,
        target: CaptureTarget,
        destination: ProviderSelection,
    ) -> Result<(), AuthorizationError> {
        self.block_screen_share(job_id, target, destination)
    }

    /// Records an explicit user approval for screen sharing bound to a purpose.
    ///
    /// The approval allows only the same job, the exact purpose, the same
    /// provider/model destination, and targets contained in `request.target`.
    /// It is reusable for continuous frames within that scope; reviewing it
    /// never consumes it. Denying or revoking (for the same job, purpose,
    /// destination, and an overlapping area) or [`Self::end_job`] removes it.
    ///
    /// Record this only after the user actually allowed that scope following
    /// the disclosure, preview, and redaction opportunity described in
    /// [`ScreenShareConsentRequest`]. The ledger cannot verify any of that.
    ///
    /// A new approval replaces overlapping refusals for the same job, purpose,
    /// and destination (and purpose-unaware refusal blocks for the same job and
    /// destination), and it subsumes older approvals of that purpose that it
    /// covers. A narrower re-approval never restores a previously refused
    /// wider scope; it never creates a purpose-unaware legacy grant.
    pub fn grant_screen_share_consent(
        &mut self,
        request: &ScreenShareConsentRequest,
    ) -> Result<(), ScreenShareConsentError> {
        ensure_screen_consent_complete(request)?;
        self.ensure_job_open(request.job_id)
            .map_err(|_| ScreenShareConsentError::JobEnded)?;
        let scope = ScreenShareConsentScope {
            job_id: request.job_id,
            purpose: request.purpose.clone(),
            target: request.target,
            destination: request.destination.clone(),
        };

        // Drop conflicting refusals for this consent, or the new approval
        // could never take effect. Other purposes and destinations are
        // separate decisions.
        self.screen_consent_blocks.retain(|blocked| {
            blocked.job_id != scope.job_id
                || blocked.purpose != scope.purpose
                || blocked.destination != scope.destination
                || !targets_may_overlap(&blocked.target, &scope.target)
        });
        // A newer explicit approval also supersedes purpose-unaware refusal
        // blocks in its area. It does not create a legacy grant.
        self.screen_blocks.retain(|blocked| {
            blocked.job_id != scope.job_id
                || blocked.destination != scope.destination
                || !targets_may_overlap(&blocked.target, &scope.target)
        });
        // The new approval subsumes older approvals of this consent that are
        // contained in it.
        self.screen_consent_grants.retain(|grant| {
            grant.job_id != scope.job_id
                || grant.purpose != scope.purpose
                || grant.destination != scope.destination
                || !target_covers(&scope.target, &grant.target)
        });
        if !self.screen_consent_grants.contains(&scope) {
            self.screen_consent_grants.push(scope);
        }
        Ok(())
    }

    /// Records an explicit user refusal for a purpose-bound screen-sharing
    /// scope.
    ///
    /// Any approval that may overlap the refused area for the same job, exact
    /// purpose, and destination is discarded. Later requests contained in the
    /// refused scope return [`PolicyDecision::Deny`]; requests outside it need
    /// a new decision. Other purposes, destinations, and jobs are unaffected,
    /// except that any overlapping purpose-unaware grants for the same job and
    /// destination are discarded because they carry no purpose limitation.
    pub fn deny_screen_share_consent(
        &mut self,
        request: &ScreenShareConsentRequest,
    ) -> Result<(), ScreenShareConsentError> {
        self.block_screen_share_consent(request)
    }

    /// Records that the user withdrew a purpose-bound screen-sharing approval.
    ///
    /// Any approval that may overlap the withdrawn area for the same job, exact
    /// purpose, and destination is discarded. Later requests contained in the
    /// withdrawn scope return [`PolicyDecision::Deny`]. Requests outside it,
    /// including other purposes, return [`PolicyDecision::NeedsConfirmation`]
    /// and require a new explicit grant; revoking cannot be bypassed with a
    /// narrower request or an automatic re-prompt. Any overlapping
    /// purpose-unaware grants for the same job and destination are discarded
    /// too because they carry no purpose limitation.
    pub fn revoke_screen_share_consent(
        &mut self,
        request: &ScreenShareConsentRequest,
    ) -> Result<(), ScreenShareConsentError> {
        self.block_screen_share_consent(request)
    }

    /// Reviews whether a job may capture and send screen content for its
    /// declared purpose to a target and provider/model destination.
    ///
    /// Returns [`PolicyDecision::Deny`] for an incomplete purpose or scope, an
    /// ended job, or a refused/withdrawn scope that covers the request. Returns
    /// [`PolicyDecision::Allow`] only when a purpose-bound approval covers the
    /// exact job, purpose, destination, and target. Otherwise it returns
    /// [`PolicyDecision::NeedsConfirmation`]. A purpose-unaware refusal block
    /// covering the request is also denied, but a purpose-unaware grant never
    /// allows it. Reviewing is read-only and never consumes an approval.
    pub fn review_screen_share_consent(
        &self,
        request: &ScreenShareConsentRequest,
    ) -> PolicyDecision {
        self.decide_screen_share_consent(request)
    }

    /// Marks a job as ended, covering completion, failure, stopping, or
    /// cancellation.
    ///
    /// All grants and blocks for the job are released, every later review for
    /// it returns [`PolicyDecision::Deny`], and attempts to record further
    /// decisions fail with [`AuthorizationError::JobEnded`]. Calling this again
    /// for the same job is harmless. Other jobs are unaffected.
    pub fn end_job(&mut self, job_id: JobId) {
        self.action_grants.retain(|scope| scope.job_id != job_id);
        self.action_blocks.retain(|scope| scope.job_id != job_id);
        self.screen_grants.retain(|scope| scope.job_id != job_id);
        self.screen_blocks.retain(|scope| scope.job_id != job_id);
        self.screen_consent_grants
            .retain(|scope| scope.job_id != job_id);
        self.screen_consent_blocks
            .retain(|scope| scope.job_id != job_id);
        self.ended_jobs.insert(job_id);
    }

    fn block_action(
        &mut self,
        job_id: JobId,
        proposal: ActionProposal,
        target: ActionTargetScope,
    ) -> Result<(), AuthorizationError> {
        ensure_action_complete(&proposal)?;
        self.ensure_job_open(job_id)?;
        let scope = ActionScope {
            job_id,
            proposal,
            target,
        };
        self.action_grants.retain(|grant| grant != &scope);
        if !self.action_blocks.contains(&scope) {
            self.action_blocks.push(scope);
        }
        Ok(())
    }

    fn block_screen_share(
        &mut self,
        job_id: JobId,
        target: CaptureTarget,
        destination: ProviderSelection,
    ) -> Result<(), AuthorizationError> {
        ensure_screen_scope_complete(&target, &destination)?;
        self.ensure_job_open(job_id)?;
        let scope = ScreenShareScope {
            job_id,
            target,
            destination,
        };
        self.screen_grants.retain(|grant| {
            grant.job_id != job_id
                || grant.destination != scope.destination
                || !targets_may_overlap(&grant.target, &scope.target)
        });
        // This refusal has no purpose limitation, so it also withdraws
        // overlapping purpose-bound grants for the same job and destination.
        self.screen_consent_grants.retain(|grant| {
            grant.job_id != job_id
                || grant.destination != scope.destination
                || !targets_may_overlap(&grant.target, &scope.target)
        });
        if !self.screen_blocks.contains(&scope) {
            self.screen_blocks.push(scope);
        }
        Ok(())
    }

    fn block_screen_share_consent(
        &mut self,
        request: &ScreenShareConsentRequest,
    ) -> Result<(), ScreenShareConsentError> {
        ensure_screen_consent_complete(request)?;
        self.ensure_job_open(request.job_id)
            .map_err(|_| ScreenShareConsentError::JobEnded)?;
        let scope = ScreenShareConsentScope {
            job_id: request.job_id,
            purpose: request.purpose.clone(),
            target: request.target,
            destination: request.destination.clone(),
        };
        self.screen_consent_grants.retain(|grant| {
            grant.job_id != scope.job_id
                || grant.purpose != scope.purpose
                || grant.destination != scope.destination
                || !targets_may_overlap(&grant.target, &scope.target)
        });
        // Purpose-unaware legacy grants carry no purpose limitation, so a new
        // refusal or withdrawal for this job and destination also discards the
        // ones that may overlap. Other purposes keep their own approvals.
        self.screen_grants.retain(|grant| {
            grant.job_id != scope.job_id
                || grant.destination != scope.destination
                || !targets_may_overlap(&grant.target, &scope.target)
        });
        if !self.screen_consent_blocks.contains(&scope) {
            self.screen_consent_blocks.push(scope);
        }
        Ok(())
    }

    fn ensure_job_open(&self, job_id: JobId) -> Result<(), AuthorizationError> {
        if self.ended_jobs.contains(&job_id) {
            Err(AuthorizationError::JobEnded)
        } else {
            Ok(())
        }
    }

    fn decide_action(&self, review: &ActionReview) -> PolicyDecision {
        if !action_is_complete(&review.proposal) {
            return PolicyDecision::Deny;
        }
        let Some(target) = review.target else {
            return PolicyDecision::Deny;
        };
        if self.ended_jobs.contains(&review.job_id) {
            return PolicyDecision::Deny;
        }
        let blocked = self.action_blocks.iter().any(|blocked| {
            blocked.job_id == review.job_id
                && blocked.proposal == review.proposal
                && blocked.target == target
        });
        if blocked {
            return PolicyDecision::Deny;
        }
        let allowed = self.action_grants.iter().any(|grant| {
            grant.job_id == review.job_id
                && grant.proposal == review.proposal
                && grant.target == target
        });
        if allowed {
            return PolicyDecision::Allow;
        }
        PolicyDecision::NeedsConfirmation
    }

    fn decide_screen_share(&self, request: &ScreenShareRequest) -> PolicyDecision {
        if !screen_scope_is_complete(&request.target, &request.destination) {
            return PolicyDecision::Deny;
        }
        if self.ended_jobs.contains(&request.job_id) {
            return PolicyDecision::Deny;
        }
        let blocked = self.screen_blocks.iter().any(|blocked| {
            blocked.job_id == request.job_id
                && blocked.destination == request.destination
                && target_covers(&blocked.target, &request.target)
        }) || self.screen_consent_blocks.iter().any(|blocked| {
            blocked.job_id == request.job_id
                && blocked.destination == request.destination
                && target_covers(&blocked.target, &request.target)
        });
        if blocked {
            return PolicyDecision::Deny;
        }
        let allowed = self.screen_grants.iter().any(|grant| {
            grant.job_id == request.job_id
                && grant.destination == request.destination
                && target_covers(&grant.target, &request.target)
        });
        if allowed {
            return PolicyDecision::Allow;
        }
        PolicyDecision::NeedsConfirmation
    }

    fn decide_screen_share_consent(
        &self,
        request: &ScreenShareConsentRequest,
    ) -> PolicyDecision {
        if ensure_screen_consent_complete(request).is_err() {
            return PolicyDecision::Deny;
        }
        if self.ended_jobs.contains(&request.job_id) {
            return PolicyDecision::Deny;
        }
        let blocked = self.screen_consent_blocks.iter().any(|blocked| {
            blocked.job_id == request.job_id
                && blocked.purpose == request.purpose
                && blocked.destination == request.destination
                && target_covers(&blocked.target, &request.target)
        }) || self.screen_blocks.iter().any(|blocked| {
            blocked.job_id == request.job_id
                && blocked.destination == request.destination
                && target_covers(&blocked.target, &request.target)
        });
        if blocked {
            return PolicyDecision::Deny;
        }
        let allowed = self.screen_consent_grants.iter().any(|grant| {
            grant.job_id == request.job_id
                && grant.purpose == request.purpose
                && grant.destination == request.destination
                && target_covers(&grant.target, &request.target)
        });
        if allowed {
            PolicyDecision::Allow
        } else {
            PolicyDecision::NeedsConfirmation
        }
    }
}

impl PermissionPolicy for PermissionLedger {
    type Error = Infallible;

    fn review_action(
        &mut self,
        review: &ActionReview,
    ) -> Result<PolicyDecision, Self::Error> {
        Ok(self.decide_action(review))
    }

    fn review_screen_share(
        &mut self,
        request: &ScreenShareRequest,
    ) -> Result<PolicyDecision, Self::Error> {
        Ok(self.decide_screen_share(request))
    }
}

fn ensure_action_complete(proposal: &ActionProposal) -> Result<(), AuthorizationError> {
    if action_is_complete(proposal) {
        Ok(())
    } else {
        Err(AuthorizationError::IncompleteAction)
    }
}

fn action_is_complete(proposal: &ActionProposal) -> bool {
    // Shape validation belongs to the input contract. This module adds the
    // permission decision; an action that fails the shape check is denied
    // rather than being treated as something the user could approve.
    validate_proposal(proposal).is_ok()
}

fn ensure_screen_scope_complete(
    target: &CaptureTarget,
    destination: &ProviderSelection,
) -> Result<(), AuthorizationError> {
    if screen_scope_is_complete(target, destination) {
        Ok(())
    } else {
        Err(AuthorizationError::IncompleteScreenShareScope)
    }
}

fn screen_scope_is_complete(
    target: &CaptureTarget,
    destination: &ProviderSelection,
) -> bool {
    target_is_complete(target)
        && !destination.provider.0.trim().is_empty()
        && !destination.model.0.trim().is_empty()
}

fn ensure_screen_consent_complete(
    request: &ScreenShareConsentRequest,
) -> Result<(), ScreenShareConsentError> {
    if request.purpose.0.trim().is_empty() {
        return Err(ScreenShareConsentError::IncompletePurpose);
    }
    if screen_scope_is_complete(&request.target, &request.destination) {
        Ok(())
    } else {
        Err(ScreenShareConsentError::IncompleteScope)
    }
}

fn target_is_complete(target: &CaptureTarget) -> bool {
    match target {
        CaptureTarget::Region { bounds, .. } => !bounds.is_empty(),
        CaptureTarget::Display(_) | CaptureTarget::Window(_) => true,
    }
}

/// Returns whether `requested` is wholly inside the area described by
/// `granted`. Window containment is never assumed because a window's displays
/// and bounds are not part of this module's data.
fn target_covers(granted: &CaptureTarget, requested: &CaptureTarget) -> bool {
    match (granted, requested) {
        (CaptureTarget::Display(granted_display), CaptureTarget::Display(requested_display)) => {
            granted_display == requested_display
        }
        (CaptureTarget::Window(granted_window), CaptureTarget::Window(requested_window)) => {
            granted_window == requested_window
        }
        (
            CaptureTarget::Display(granted_display),
            CaptureTarget::Region {
                display: requested_display,
                ..
            },
        ) => granted_display == requested_display,
        (
            CaptureTarget::Region {
                display: granted_display,
                bounds: granted_bounds,
            },
            CaptureTarget::Region {
                display: requested_display,
                bounds: requested_bounds,
            },
        ) => {
            granted_display == requested_display
                && granted_bounds.contains_rect(*requested_bounds)
        }
        _ => false,
    }
}

/// Returns whether two scopes might intersect for conflict bookkeeping. Only
/// pairs that can be proven disjoint return false; window geometry is unknown,
/// so windows are conservatively treated as possibly overlapping.
fn targets_may_overlap(first: &CaptureTarget, second: &CaptureTarget) -> bool {
    match (first, second) {
        (CaptureTarget::Display(first_display), CaptureTarget::Display(second_display)) => {
            first_display == second_display
        }
        (
            CaptureTarget::Display(first_display),
            CaptureTarget::Region {
                display: second_display,
                ..
            },
        )
        | (
            CaptureTarget::Region {
                display: first_display,
                ..
            },
            CaptureTarget::Display(second_display),
        ) => first_display == second_display,
        (
            CaptureTarget::Region {
                display: first_display,
                bounds: first_bounds,
            },
            CaptureTarget::Region {
                display: second_display,
                bounds: second_bounds,
            },
        ) => {
            first_display == second_display && first_bounds.intersects(*second_bounds)
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ActionReview, ActionTargetScope, AuthorizationError, PermissionLedger, PermissionPolicy,
        PolicyDecision, ScreenShareRequest,
    };
    use crate::input::{
        ActionProposal, InputAction, KeyName, Modifier, MouseButton, MAX_TYPE_TEXT_BYTES,
    };
    use crate::job::JobId;
    use crate::provider::{ModelId, ProviderId, ProviderSelection};
    use crate::screen::{CaptureTarget, DisplayId, Point, Rect, WindowId};

    fn job(id: u64) -> JobId {
        JobId(id)
    }

    fn destination(provider: &str, model: &str) -> ProviderSelection {
        ProviderSelection {
            provider: ProviderId(provider.to_string()),
            model: ModelId(model.to_string()),
        }
    }

    fn click(x: i32, y: i32) -> ActionProposal {
        ActionProposal(InputAction::Click {
            at: Point { x, y },
            button: MouseButton::Left,
        })
    }

    fn display(id: u64) -> CaptureTarget {
        CaptureTarget::Display(DisplayId(id))
    }

    fn window(id: u64) -> CaptureTarget {
        CaptureTarget::Window(WindowId(id))
    }

    fn region(display: u64, x: i32, y: i32, width: u32, height: u32) -> CaptureTarget {
        CaptureTarget::Region {
            display: DisplayId(display),
            bounds: Rect {
                x,
                y,
                width,
                height,
            },
        }
    }

    fn action_review(job_id: u64, proposal: ActionProposal) -> ActionReview {
        ActionReview {
            job_id: JobId(job_id),
            proposal,
            target: Some(action_scope()),
        }
    }

    fn action_scope() -> ActionTargetScope {
        ActionTargetScope {
            window: WindowId(7),
            display: DisplayId(3),
            topology_revision: 1,
            target_revision: 1,
        }
    }

    fn share_request(
        job_id: u64,
        target: CaptureTarget,
        destination: ProviderSelection,
    ) -> ScreenShareRequest {
        ScreenShareRequest {
            job_id: JobId(job_id),
            target,
            destination,
        }
    }

    fn review_action(ledger: &mut PermissionLedger, review: &ActionReview) -> PolicyDecision {
        ledger
            .review_action(review)
            .expect("ledger reviews are infallible")
    }

    fn review_screen(
        ledger: &mut PermissionLedger,
        request: &ScreenShareRequest,
    ) -> PolicyDecision {
        ledger
            .review_screen_share(request)
            .expect("ledger reviews are infallible")
    }

    #[test]
    fn default_reviews_ask_the_user_instead_of_allowing() {
        let mut ledger = PermissionLedger::default();
        let action = action_review(1, click(10, 20));
        assert_eq!(
            review_action(&mut ledger, &action),
            PolicyDecision::NeedsConfirmation
        );
        // Reviewing the same request again does not turn it into a grant.
        assert_eq!(
            review_action(&mut ledger, &action),
            PolicyDecision::NeedsConfirmation
        );

        let dest = destination("provider-a", "model-a");
        let request = share_request(1, display(1), dest);
        assert_eq!(
            review_screen(&mut ledger, &request),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &request),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn action_grant_allows_only_the_same_job_and_exact_proposal() {
        let mut ledger = PermissionLedger::new();
        let approved = click(5, 6);
        ledger
            .grant_action(job(1), approved.clone(), action_scope())
            .unwrap();

        assert_eq!(
            review_action(&mut ledger, &action_review(1, approved.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(1, approved.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(2, approved)),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(1, click(7, 8))),
            PolicyDecision::NeedsConfirmation
        );
        let different_kind = ActionProposal(InputAction::MovePointer {
            to: Point { x: 5, y: 6 },
        });
        assert_eq!(
            review_action(&mut ledger, &action_review(1, different_kind)),
            PolicyDecision::NeedsConfirmation
        );

        let text = |value: &str| {
            ActionProposal(InputAction::TypeText {
                text: value.to_string(),
            })
        };
        ledger
            .grant_action(job(1), text("hello"), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(1, text("hello"))),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(1, text("hello!"))),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(2, text("hello"))),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn action_denial_returns_deny_for_that_action_without_blocking_other_scopes() {
        let mut ledger = PermissionLedger::new();
        let proposal = click(1, 1);
        ledger
            .grant_action(job(1), proposal.clone(), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::Allow
        );

        ledger
            .deny_action(job(1), proposal.clone(), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(1, click(2, 2))),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(2, proposal.clone())),
            PolicyDecision::NeedsConfirmation
        );

        ledger
            .deny_action(job(3), proposal.clone(), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(3, proposal)),
            PolicyDecision::Deny
        );
    }

    #[test]
    fn action_revocation_denies_until_the_user_explicitly_grants_again() {
        let mut ledger = PermissionLedger::new();
        let proposal = ActionProposal(InputAction::PressKey {
            key: KeyName("Enter".to_string()),
            modifiers: vec![Modifier::Control],
        });
        ledger
            .grant_action(job(1), proposal.clone(), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::Allow
        );

        ledger
            .revoke_action(job(1), proposal.clone(), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(1, click(1, 1))),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_action(&mut ledger, &action_review(2, proposal.clone())),
            PolicyDecision::NeedsConfirmation
        );

        ledger
            .revoke_action(job(3), click(1, 1), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(3, click(1, 1))),
            PolicyDecision::Deny
        );

        // Only a new explicit user approval makes the action allowed again.
        ledger
            .grant_action(job(1), proposal.clone(), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal)),
            PolicyDecision::Allow
        );
    }

    #[test]
    fn screen_grant_allows_only_the_same_job_target_and_destination() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();

        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, display(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(2), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(2, 0, 0, 10, 10), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );

        let other_provider = destination("provider-b", "model-a");
        let other_model = destination("provider-a", "model-b");
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, display(1), other_provider)
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), other_model)),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn approved_display_covers_regions_on_that_display_only() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();

        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 10, 20, 100, 50), dest.clone())
            ),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, -1920, -1080, 1920, 1080), dest.clone())
            ),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(2, 10, 20, 100, 50), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(2, region(1, 10, 20, 100, 50), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(
                    1,
                    region(1, 10, 20, 100, 50),
                    destination("provider-b", "model-a")
                )
            ),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn approved_region_covers_contained_regions_but_not_expansion() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        let approved = region(1, 100, 100, 200, 150);
        ledger
            .grant_screen_share(job(1), approved, dest.clone())
            .unwrap();

        assert_eq!(
            review_screen(&mut ledger, &share_request(1, approved, dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 150, 120, 150, 100), dest.clone())
            ),
            PolicyDecision::Allow
        );
        // Extending past any approved edge is an expansion, not reuse.
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 99, 100, 200, 150), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 100, 100, 201, 150), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 100, 100, 200, 151), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(2, 100, 100, 200, 150), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(
                    1,
                    region(1, 100, 100, 200, 150),
                    destination("provider-b", "model-a")
                )
            ),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn approved_window_covers_only_that_window() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        ledger
            .grant_screen_share(job(1), window(7), dest.clone())
            .unwrap();

        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(7), dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(7), dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(8), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 0, 0, 10, 10), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, window(7), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, window(7), destination("provider-b", "model-a"))
            ),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn approval_for_one_kind_of_permission_never_authorizes_the_other() {
        let mut screen_ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        screen_ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        assert_eq!(
            review_action(&mut screen_ledger, &action_review(1, click(1, 1))),
            PolicyDecision::NeedsConfirmation
        );

        let mut action_ledger = PermissionLedger::new();
        action_ledger
            .grant_action(job(1), click(1, 1), action_scope())
            .unwrap();
        assert_eq!(
            review_screen(&mut action_ledger, &share_request(1, display(1), dest)),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn screen_denial_blocks_that_region_and_drops_overlapping_grants() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        let refused_region = region(1, 100, 100, 50, 50);
        ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, refused_region, dest.clone())),
            PolicyDecision::Allow
        );

        ledger
            .deny_screen_share(job(1), refused_region, dest.clone())
            .unwrap();

        // The refused scope and any contained region are refused without asking again.
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, refused_region, dest.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 110, 110, 10, 10), dest.clone())
            ),
            PolicyDecision::Deny
        );
        // The rest of the formerly approved display is no longer auto-approved.
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 0, 0, 50, 50), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        // The refusal is scoped to the job and destination too.
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, refused_region, dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, refused_region, destination("provider-b", "model-a"))
            ),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn denied_display_and_window_scopes_block_only_requests_inside_them() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        ledger
            .deny_screen_share(job(1), display(1), dest.clone())
            .unwrap();

        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, -10, -10, 50, 50), dest.clone())
            ),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(2), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        // Window containment is unknown, so it is neither refused nor allowed as covered.
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, display(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, display(1), destination("provider-b", "model-a"))
            ),
            PolicyDecision::NeedsConfirmation
        );

        ledger
            .deny_screen_share(job(2), window(7), dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, window(7), dest.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, window(8), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, display(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, region(1, 0, 0, 10, 10), dest)),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn denial_in_a_disjoint_region_keeps_an_unrelated_grant() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        let left = region(1, 0, 0, 100, 100);
        let right = region(1, 100, 0, 100, 100);
        ledger
            .grant_screen_share(job(1), left, dest.clone())
            .unwrap();
        ledger
            .deny_screen_share(job(1), right, dest.clone())
            .unwrap();

        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 10, 10, 20, 20), dest.clone())
            ),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 110, 10, 20, 20), dest.clone())
            ),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 200, 0, 50, 50), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn screen_revocation_denies_the_withdrawn_scope_and_requires_a_new_decision_elsewhere() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 0, 0, 20, 20), dest.clone())
            ),
            PolicyDecision::Allow
        );

        ledger
            .revoke_screen_share(job(1), display(1), dest.clone())
            .unwrap();

        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 0, 0, 20, 20), dest.clone())
            ),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, -1920, -1080, 1920, 1080), dest.clone())
            ),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(2), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, display(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, display(1), destination("provider-b", "model-a"))
            ),
            PolicyDecision::NeedsConfirmation
        );

        // A new explicit user approval is possible and stays within its scope.
        ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 0, 0, 20, 20), dest)
            ),
            PolicyDecision::Allow
        );
    }

    #[test]
    fn revoking_a_subregion_drops_the_overlapping_grant_without_resurrecting_it_later() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        let outer = region(1, 0, 0, 300, 300);
        let patch = region(1, 100, 100, 50, 50);
        ledger
            .grant_screen_share(job(1), outer, dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, outer, dest.clone())),
            PolicyDecision::Allow
        );

        ledger
            .revoke_screen_share(job(1), patch, dest.clone())
            .unwrap();

        assert_eq!(
            review_screen(&mut ledger, &share_request(1, patch, dest.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 110, 110, 10, 10), dest.clone())
            ),
            PolicyDecision::Deny
        );
        // The surrounding grant overlapped the revoked scope and was dropped.
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, outer, dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 0, 0, 50, 50), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );

        // Re-approving only the revoked patch must not make the old outer grant usable.
        ledger
            .grant_screen_share(job(1), patch, dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, patch, dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 125, 125, 10, 10), dest.clone())
            ),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, outer, dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 0, 0, 50, 50), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest)),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn narrowing_a_grant_after_revocation_does_not_restore_the_revoked_wider_grant() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        let inner = region(1, 0, 0, 100, 100);
        ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        ledger
            .revoke_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Deny
        );

        ledger
            .grant_screen_share(job(1), inner, dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, inner, dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 10, 10, 20, 20), dest.clone())
            ),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 150, 0, 10, 10), dest.clone())
            ),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, window(7), dest.clone())),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn ending_or_cancelling_a_job_denies_every_future_review_and_rejects_new_decisions() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        let proposal = click(4, 5);
        ledger
            .grant_action(job(1), proposal.clone(), action_scope())
            .unwrap();
        ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        ledger
            .grant_action(job(2), proposal.clone(), action_scope())
            .unwrap();
        ledger
            .grant_screen_share(job(2), display(1), dest.clone())
            .unwrap();

        ledger.end_job(job(1));

        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 0, 0, 10, 10), dest.clone())
            ),
            PolicyDecision::Deny
        );
        assert_eq!(
            ledger.grant_action(job(1), click(9, 9), action_scope()),
            Err(AuthorizationError::JobEnded)
        );
        assert_eq!(
            ledger.deny_action(job(1), proposal.clone(), action_scope()),
            Err(AuthorizationError::JobEnded)
        );
        assert_eq!(
            ledger.revoke_action(job(1), proposal.clone(), action_scope()),
            Err(AuthorizationError::JobEnded)
        );
        assert_eq!(
            ledger.grant_screen_share(job(1), display(1), dest.clone()),
            Err(AuthorizationError::JobEnded)
        );
        assert_eq!(
            ledger.deny_screen_share(job(1), display(1), dest.clone()),
            Err(AuthorizationError::JobEnded)
        );
        assert_eq!(
            ledger.revoke_screen_share(job(1), display(1), dest.clone()),
            Err(AuthorizationError::JobEnded)
        );

        // Ending a job with no grants also returns Deny rather than prompting.
        ledger.end_job(job(3));
        assert_eq!(
            review_action(&mut ledger, &action_review(3, proposal.clone())),
            PolicyDecision::Deny
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(3, display(1), dest.clone())),
            PolicyDecision::Deny
        );

        // Ending is idempotent and does not affect other jobs.
        ledger.end_job(job(1));
        assert_eq!(
            review_action(&mut ledger, &action_review(2, proposal)),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(&mut ledger, &share_request(2, display(1), dest)),
            PolicyDecision::Allow
        );
    }

    #[test]
    fn incomplete_or_malformed_action_proposals_are_denied_and_never_grantable() {
        let mut ledger = PermissionLedger::new();
        let incomplete = [
            ActionProposal(InputAction::PressKey {
                key: KeyName(String::new()),
                modifiers: vec![],
            }),
            ActionProposal(InputAction::PressKey {
                key: KeyName(" \t ".to_string()),
                modifiers: vec![Modifier::Alt],
            }),
            ActionProposal(InputAction::TypeText {
                text: String::new(),
            }),
            ActionProposal(InputAction::PressKey {
                key: KeyName("Not A Key".to_string()),
                modifiers: vec![],
            }),
            ActionProposal(InputAction::PressKey {
                key: KeyName("Enter".to_string()),
                modifiers: vec![Modifier::Control, Modifier::Control],
            }),
            ActionProposal(InputAction::TypeText {
                text: "bad\0text".to_string(),
            }),
            ActionProposal(InputAction::TypeText {
                text: "x".repeat(MAX_TYPE_TEXT_BYTES + 1),
            }),
        ];

        for proposal in incomplete {
            assert_eq!(
                review_action(&mut ledger, &action_review(1, proposal.clone())),
                PolicyDecision::Deny
            );
            assert_eq!(
                ledger.grant_action(job(1), proposal.clone(), action_scope()),
                Err(AuthorizationError::IncompleteAction)
            );
            assert_eq!(
                ledger.deny_action(job(1), proposal.clone(), action_scope()),
                Err(AuthorizationError::IncompleteAction)
            );
            assert_eq!(
                ledger.revoke_action(job(1), proposal.clone(), action_scope()),
                Err(AuthorizationError::IncompleteAction)
            );
            // Failed attempts to record a decision leave the review denied.
            assert_eq!(
                review_action(&mut ledger, &action_review(1, proposal)),
                PolicyDecision::Deny
            );
        }
    }

    #[test]
    fn complete_action_proposals_are_not_rejected_as_incomplete() {
        let mut ledger = PermissionLedger::new();
        let proposals = [
            ActionProposal(InputAction::MovePointer {
                to: Point { x: -1920, y: -1 },
            }),
            ActionProposal(InputAction::Click {
                at: Point { x: 0, y: 0 },
                button: MouseButton::Right,
            }),
            ActionProposal(InputAction::PressKey {
                key: KeyName("Space".to_string()),
                modifiers: vec![Modifier::Control, Modifier::Shift],
            }),
            // Whitespace is literal text to type, not an absent value.
            ActionProposal(InputAction::TypeText {
                text: " ".to_string(),
            }),
            ActionProposal(InputAction::TypeText {
                text: "สวัสดี".to_string(),
            }),
        ];

        for (index, proposal) in proposals.into_iter().enumerate() {
            let job_id = index as u64 + 1;
            assert_eq!(
                review_action(&mut ledger, &action_review(job_id, proposal.clone())),
                PolicyDecision::NeedsConfirmation
            );
            ledger
                .grant_action(job(job_id), proposal.clone(), action_scope())
                .unwrap();
            assert_eq!(
                review_action(&mut ledger, &action_review(job_id, proposal)),
                PolicyDecision::Allow
            );
        }
    }

    #[test]
    fn incomplete_screen_share_scopes_are_denied_and_rejected_for_every_decision() {
        let mut ledger = PermissionLedger::new();
        let valid_dest = destination("provider-a", "model-a");
        let invalid = [
            share_request(1, display(1), destination("", "model-a")),
            share_request(1, display(1), destination(" \t", "model-a")),
            share_request(1, display(1), destination("provider-a", "")),
            share_request(1, display(1), destination("provider-a", "   ")),
            share_request(1, region(1, 10, 10, 0, 10), valid_dest.clone()),
            share_request(1, region(1, 10, 10, 10, 0), valid_dest.clone()),
            share_request(1, region(1, 10, 10, 0, 0), valid_dest.clone()),
        ];

        for request in &invalid {
            assert_eq!(
                review_screen(&mut ledger, request),
                PolicyDecision::Deny
            );
            assert_eq!(
                ledger.grant_screen_share(
                    request.job_id,
                    request.target,
                    request.destination.clone()
                ),
                Err(AuthorizationError::IncompleteScreenShareScope)
            );
            assert_eq!(
                ledger.deny_screen_share(
                    request.job_id,
                    request.target,
                    request.destination.clone()
                ),
                Err(AuthorizationError::IncompleteScreenShareScope)
            );
            assert_eq!(
                ledger.revoke_screen_share(
                    request.job_id,
                    request.target,
                    request.destination.clone()
                ),
                Err(AuthorizationError::IncompleteScreenShareScope)
            );
            // Failed attempts to record a decision leave the review denied.
            assert_eq!(
                review_screen(&mut ledger, request),
                PolicyDecision::Deny
            );
        }
    }

    #[test]
    fn complete_screen_scopes_with_negative_coordinates_or_opaque_zero_ids_need_explicit_approval()
    {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        let negative_region = region(7, -1920, -1080, 1920, 1080);
        let request = share_request(1, negative_region, dest.clone());
        assert_eq!(
            review_screen(&mut ledger, &request),
            PolicyDecision::NeedsConfirmation
        );
        ledger
            .grant_screen_share(request.job_id, request.target, dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &request),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(7, -1920, -1080, 100, 100), dest.clone())
            ),
            PolicyDecision::Allow
        );

        // IDs are opaque: the ledger does not guess that zero is invalid.
        let zero_display = share_request(2, display(0), dest.clone());
        assert_eq!(
            review_screen(&mut ledger, &zero_display),
            PolicyDecision::NeedsConfirmation
        );
        ledger
            .grant_screen_share(zero_display.job_id, zero_display.target, dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &zero_display),
            PolicyDecision::Allow
        );
        let zero_window = share_request(3, window(0), dest);
        assert_eq!(
            review_screen(&mut ledger, &zero_window),
            PolicyDecision::NeedsConfirmation
        );
    }

    #[test]
    fn explicit_new_grant_replaces_a_prior_denial_for_the_same_scope() {
        let mut ledger = PermissionLedger::new();
        let dest = destination("provider-a", "model-a");
        let proposal = click(1, 2);

        ledger
            .deny_action(job(1), proposal.clone(), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::Deny
        );
        ledger
            .grant_action(job(1), proposal.clone(), action_scope())
            .unwrap();
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal)),
            PolicyDecision::Allow
        );

        ledger
            .deny_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 10, 10, 10, 10), dest.clone())
            ),
            PolicyDecision::Deny
        );
        ledger
            .grant_screen_share(job(1), display(1), dest.clone())
            .unwrap();
        assert_eq!(
            review_screen(&mut ledger, &share_request(1, display(1), dest.clone())),
            PolicyDecision::Allow
        );
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, region(1, 10, 10, 10, 10), dest)
            ),
            PolicyDecision::Allow
        );
    }
}
