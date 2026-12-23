//! Cancellable, purpose-bound operations on the runtime owner's thread.
use super::*;

impl<P, S, I, A, T, O, G> Runtime<P, S, I, A, T, O, PermissionLedger, G>
where
    I: InputController,
    A: MicrophoneCapture,
    T: SpeechTranscriber,
    O: Overlay,
    G: ActionGuard,
{
    fn running(&self, job: JobId) -> Result<(), &'static str> {
        self.stop_token.check()?;
        if self.closed
            || self.active_job != Some(job)
            || self.job(job).map(Job::status) != Some(JobStatus::Running)
        {
            return Err("Inactive job");
        }
        Ok(())
    }

    /// Resolve only the currently outstanding request, at most once. A grant
    /// still requires resume and both ordinary guard/policy checkpoints.
    pub fn decide(&mut self, request: &ApprovalRequest, allow: bool) -> Result<(), &'static str> {
        if self.pending_approval() != Some(request)
            || self.active_job != Some(request.job_id)
            || self.job(request.job_id).map(Job::status) != Some(JobStatus::WaitingForUser)
        {
            return Err("Expired approval");
        }
        self.approval = None;
        let f = if allow {
            PermissionLedger::grant_action
        } else {
            PermissionLedger::deny_action
        };
        f(
            &mut self.policy,
            request.job_id,
            request.proposal.clone(),
            request.target,
        )
        .map_err(|_| "Invalid approval")
    }

    pub fn revoke(&mut self, request: &ApprovalRequest) -> Result<(), &'static str> {
        if self.approval.as_ref() == Some(request) {
            self.approval = None;
        }
        self.policy
            .revoke_action(request.job_id, request.proposal.clone(), request.target)
            .map_err(|_| "Expired approval")
    }

    pub fn consent(
        &mut self,
        scope: &ScreenShareConsentRequest,
        allow: bool,
    ) -> Result<(), &'static str> {
        self.running(scope.job_id)?;
        if allow {
            self.policy.grant_screen_share_consent(scope)
        } else {
            self.policy.revoke_screen_share_consent(scope)
        }
        .map_err(|_| "Invalid consent")
    }

    fn authorized(&self, scope: &ScreenShareConsentRequest) -> Result<(), &'static str> {
        self.running(scope.job_id)?;
        if self.policy.review_screen_share_consent(scope) != PolicyDecision::Allow {
            return Err("No consent for this job, area, purpose and destination");
        }
        Ok(())
    }

    /// Local capture never accepts an outbound model grant.
    pub fn observe(
        &mut self,
        scope: &ScreenShareConsentRequest,
    ) -> Result<ScreenObservation, &'static str>
    where
        S: ScreenObserver<Error = &'static str>,
    {
        self.authorized(scope)?;
        if scope.destination.provider.0 != "local" || scope.destination.model.0 != "capture" {
            return Err("Local capture consent required");
        }
        let observation = self.screen.observe(&scope.target)?;
        self.authorized(scope)?;
        if observation.target != scope.target {
            return Err("Capture area changed");
        }
        Ok(observation)
    }

    /// Only the owner builds ModelRequest from the final approved preview.
    pub fn propose(
        &mut self,
        scope: &ScreenShareConsentRequest,
        request: ModelRequest,
    ) -> Result<ModelReply, &'static str>
    where
        P: Provider<Error = &'static str>,
    {
        self.authorized(scope)?;
        if request.selection != scope.destination
            || request.job_id != scope.job_id
            || scope.destination.model.0 == "capture"
        {
            return Err("Wrong provider or job");
        }
        let reply = self.provider.complete(request)?;
        self.authorized(scope)?;
        Ok(reply)
    }
}
