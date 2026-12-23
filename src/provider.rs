//! User-selectable AI provider contracts and in-memory selection checks.
//!
//! This module provides capability resolution, explicit model selection, and a
//! deterministic in-process mock for tests. Real provider adapters, endpoints,
//! credential handling, and network I/O are not implemented here.

use std::cell::Cell;
use std::collections::VecDeque;
use std::convert::Infallible;
use std::fmt;

use crate::input::{validate_proposal, ActionProposal, InputValidationError};
use crate::job::JobId;

/// Identifies a provider that Orbit can be configured to use.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProviderId(pub String);

/// Identifies a model offered by a provider.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelId(pub String);

/// The provider and model explicitly selected by the user.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProviderSelection {
    /// Selected provider.
    pub provider: ProviderId,
    /// Selected model.
    pub model: ModelId,
}

/// A model ability that Orbit must check before depending on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelCapability {
    /// The model accepts image input, including screen imagery.
    ImageInput,
    /// The model can return proposals in Orbit's supported action schema.
    ActionProposals,
}

/// Evidence-backed status of a model capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityStatus {
    /// Verified for this model from recorded evidence.
    Verified,
    /// Checked and found not to be supported.
    Unsupported,
    /// Not yet checked, or not enough evidence exists to decide.
    Unverified,
}

/// A capability finding for one model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityReport {
    /// Capability being reported.
    pub capability: ModelCapability,
    /// Evidence-backed status. A missing report is not support.
    pub status: CapabilityStatus,
    /// Optional evidence summary or limitation.
    pub detail: Option<String>,
}

/// A model offered by a provider, with whatever capability reports exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// Adapter-defined model identifier.
    pub id: ModelId,
    /// Human-readable model name.
    pub name: String,
    /// Known capability findings. Absence of a finding means unverified.
    pub capabilities: Vec<CapabilityReport>,
}

const CONFLICTING_CAPABILITY_DETAIL: &str =
    "Conflicting capability reports for this model; treated as unverified.";

impl ModelInfo {
    /// Resolves what this model's reports say about `capability`.
    ///
    /// A missing report is [`CapabilityStatus::Unverified`], never support.
    /// Consistent duplicate reports retain their status and the first supplied
    /// detail. Reports that disagree resolve conservatively to `Unverified`.
    pub fn capability_report(&self, capability: ModelCapability) -> CapabilityReport {
        let mut status: Option<CapabilityStatus> = None;

        for report in self
            .capabilities
            .iter()
            .filter(|report| report.capability == capability)
        {
            match status {
                None => status = Some(report.status),
                Some(previous) if previous == report.status => {}
                Some(_) => {
                    return CapabilityReport {
                        capability,
                        status: CapabilityStatus::Unverified,
                        detail: Some(CONFLICTING_CAPABILITY_DETAIL.to_owned()),
                    };
                }
            }
        }

        let status = match status {
            Some(status) => status,
            None => {
                return CapabilityReport {
                    capability,
                    status: CapabilityStatus::Unverified,
                    detail: None,
                };
            }
        };
        let detail = self
            .capabilities
            .iter()
            .filter(|report| report.capability == capability && report.status == status)
            .find_map(|report| report.detail.clone());

        CapabilityReport {
            capability,
            status,
            detail,
        }
    }

    /// Checks whether this model meets the capabilities a task requires.
    ///
    /// Only required capabilities are reported. This evaluates supplied
    /// capability reports; it does not probe a provider or model.
    pub fn check_requirements(&self, requirements: CapabilityRequirements) -> CapabilityCheck {
        let mut findings = Vec::new();
        let mut unverified = false;
        let mut unsupported = false;

        for capability in requirements.required_capabilities() {
            let report = self.capability_report(capability);
            match report.status {
                CapabilityStatus::Verified => {}
                CapabilityStatus::Unsupported => unsupported = true,
                CapabilityStatus::Unverified => unverified = true,
            }
            findings.push(report);
        }

        let outcome = if unsupported {
            CapabilityOutcome::Unsupported
        } else if unverified {
            CapabilityOutcome::Unverified
        } else {
            CapabilityOutcome::RequirementsMet
        };

        CapabilityCheck { outcome, findings }
    }
}

/// Model capabilities a task needs before it can proceed.
///
/// Requirements are additive. A requirement with no listed capability is the
/// baseline for plain text-only work; no model capability is assumed for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CapabilityRequirements {
    image_input: bool,
    action_proposals: bool,
}

impl CapabilityRequirements {
    /// Creates requirements with no capabilities required yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns these requirements with `capability` added.
    pub fn require(mut self, capability: ModelCapability) -> Self {
        match capability {
            ModelCapability::ImageInput => self.image_input = true,
            ModelCapability::ActionProposals => self.action_proposals = true,
        }
        self
    }

    /// Returns whether `capability` is required.
    pub fn requires(&self, capability: ModelCapability) -> bool {
        match capability {
            ModelCapability::ImageInput => self.image_input,
            ModelCapability::ActionProposals => self.action_proposals,
        }
    }

    /// Lists required capabilities in a stable order, without duplicates.
    pub fn required_capabilities(&self) -> Vec<ModelCapability> {
        let mut required = Vec::new();
        if self.image_input {
            required.push(ModelCapability::ImageInput);
        }
        if self.action_proposals {
            required.push(ModelCapability::ActionProposals);
        }
        required
    }
}

/// Result of checking a model against a task's capability requirements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityOutcome {
    /// Every required capability is verified. With no requirements, this is
    /// also the result; it makes no claim beyond capability requirements.
    RequirementsMet,
    /// At least one required capability is explicitly unsupported. Other
    /// required capabilities may be verified or still unverified; inspect
    /// `findings` for each status.
    Unsupported,
    /// No required capability is unsupported, but at least one is unverified.
    Unverified,
}

/// Capability findings for one model and one set of requirements.
///
/// If requirements include both an unsupported and an unverified capability,
/// `outcome` is `Unsupported`, while `findings` still reports each status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityCheck {
    /// Overall result for the requested requirements.
    pub outcome: CapabilityOutcome,
    /// One resolved report per required capability, in model capability order.
    pub findings: Vec<CapabilityReport>,
}

/// Image bytes passed to a provider request.
///
/// This may contain sensitive screen content. It intentionally has no
/// `Debug` implementation, and this crate provides no persistence for it.
#[derive(Clone, PartialEq, Eq)]
pub struct ModelImage {
    /// Media type of `bytes`, for example `image/png`.
    pub media_type: String,
    /// Encoded image data.
    pub bytes: Vec<u8>,
}

/// One request for a model response.
///
/// This type intentionally has no `Debug` implementation because it can carry
/// screen content. The caller must only populate `images` within an explicit
/// screen-sharing permission for this job and destination; nothing here
/// enforces that rule yet.
#[derive(Clone, PartialEq, Eq)]
pub struct ModelRequest {
    /// Job this exchange belongs to.
    pub job_id: JobId,
    /// User-selected provider and model for this exchange.
    pub selection: ProviderSelection,
    /// Text context and instruction for the model.
    pub prompt: String,
    /// Images the user has permitted for this request.
    pub images: Vec<ModelImage>,
}

/// A provider's response.
///
/// `proposed_actions` are untrusted proposals, not input instructions.
#[derive(Clone, PartialEq, Eq)]
pub struct ModelReply {
    /// Optional text to show the user.
    pub text: Option<String>,
    /// Structured actions the model proposes; none are validated or executed.
    pub proposed_actions: Vec<ActionProposal>,
}

/// Models one adapter exposes under a provider identifier.
///
/// This is adapter-reported catalog data, not independent proof that a real
/// provider supports each model. Capability support is represented only by
/// the model's explicit [`CapabilityReport`] entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderOffering {
    /// Provider under which these models are offered.
    pub provider: ProviderId,
    /// Models the adapter reports as available for this provider.
    pub models: Vec<ModelInfo>,
}

/// A catalog registration that would make a provider or model ambiguous.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    /// The provider identifier is already registered.
    DuplicateProvider(ProviderId),
    /// The same model identifier appears more than once in one offering.
    DuplicateModel {
        /// Provider whose offering contains the duplicate.
        provider: ProviderId,
        /// Repeated model identifier.
        model: ModelId,
    },
}

/// Why a requested selection was rejected or could not be assessed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionError {
    /// No model has been selected by the user yet.
    NoSelection,
    /// The provider identifier is not present in the current offerings.
    ProviderNotOffered(ProviderId),
    /// The provider is offered, but that provider does not offer the model.
    ModelNotOffered {
        /// Provider named by the selection.
        provider: ProviderId,
        /// Model named by the selection.
        model: ModelId,
    },
}

/// Offered providers and models, plus the pair the user explicitly chose.
///
/// The catalog itself only reflects adapter-reported offerings. `select`
/// validates a complete pair and is the only operation that changes the saved
/// choice, so capability findings or rejected attempts never switch it on the
/// user's behalf. This type stores nothing outside memory, performs no I/O,
/// and does not verify actual provider availability or user identity.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProviderChoices {
    offerings: Vec<ProviderOffering>,
    selected: Option<ProviderSelection>,
}

impl ProviderChoices {
    /// Creates an empty catalog with no selection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers one provider's offering without changing the current choice.
    ///
    /// Provider identifiers must be unique, as must model identifiers within
    /// an offering. A rejected offering leaves the catalog and selection as
    /// they were.
    pub fn add_offering(&mut self, offering: ProviderOffering) -> Result<(), CatalogError> {
        if self
            .offerings
            .iter()
            .any(|existing| existing.provider == offering.provider)
        {
            return Err(CatalogError::DuplicateProvider(offering.provider));
        }

        for (index, entry) in offering.models.iter().enumerate() {
            if offering.models[..index]
                .iter()
                .any(|previous| previous.id == entry.id)
            {
                return Err(CatalogError::DuplicateModel {
                    provider: offering.provider.clone(),
                    model: entry.id.clone(),
                });
            }
        }

        self.offerings.push(offering);
        Ok(())
    }

    /// Returns all offered providers and their models for presentation.
    pub fn offerings(&self) -> &[ProviderOffering] {
        &self.offerings
    }

    /// Looks up one provider's offering.
    pub fn offering(&self, provider: &ProviderId) -> Option<&ProviderOffering> {
        self.offerings
            .iter()
            .find(|offering| &offering.provider == provider)
    }

    /// Looks up one model within a provider's offering.
    pub fn model(&self, provider: &ProviderId, model: &ModelId) -> Option<&ModelInfo> {
        self.offering(provider)?
            .models
            .iter()
            .find(|entry| &entry.id == model)
    }

    /// Returns the provider and model most recently accepted by `select`.
    pub fn selected(&self) -> Option<&ProviderSelection> {
        self.selected.as_ref()
    }

    /// Saves an explicit user choice of a complete provider-model pair.
    ///
    /// Both identifiers must belong to the same currently offered pair. An
    /// error leaves the previous selection untouched; no default or fallback
    /// model is chosen.
    pub fn select(&mut self, selection: ProviderSelection) -> Result<(), SelectionError> {
        self.offered_model(&selection)?;
        self.selected = Some(selection);
        Ok(())
    }

    /// Checks the saved model against `requirements`.
    ///
    /// This only evaluates the catalog's capability reports. It does not
    /// contact the provider, change the selected model, grant permission to
    /// share screen images, or establish overall readiness for a task.
    pub fn assess_selected(
        &self,
        requirements: CapabilityRequirements,
    ) -> Result<CapabilityCheck, SelectionError> {
        let selection = self.selected.as_ref().ok_or(SelectionError::NoSelection)?;
        let model = self.offered_model(selection)?;
        Ok(model.check_requirements(requirements))
    }

    fn offered_model<'a>(
        &'a self,
        selection: &ProviderSelection,
    ) -> Result<&'a ModelInfo, SelectionError> {
        let offering = self
            .offering(&selection.provider)
            .ok_or_else(|| SelectionError::ProviderNotOffered(selection.provider.clone()))?;
        offering
            .models
            .iter()
            .find(|entry| entry.id == selection.model)
            .ok_or_else(|| SelectionError::ModelNotOffered {
                provider: selection.provider.clone(),
                model: selection.model.clone(),
            })
    }
}

/// Port implemented by each provider adapter.
///
/// Calls may block on I/O; scheduling and cancellation belong to the future
/// runtime, not this interface. No real adapter ships in this scaffold; the
/// only implementation here is the offline `MockProvider` test double.
pub trait Provider {
    /// Adapter-specific failure type.
    type Error;

    /// Lists models this adapter exposes for user selection.
    fn models(&self) -> Result<Vec<ModelInfo>, Self::Error>;

    /// Sends one model request and returns its reply.
    ///
    /// Implementations must not infer that a model supports images or action
    /// proposals without a corresponding verified capability report.
    fn complete(&mut self, request: ModelRequest) -> Result<ModelReply, Self::Error>;
}

/// Deterministic provider double that works entirely with caller-supplied data.
///
/// It performs no network I/O, reads no credentials, and records no requests.
/// `models` returns the supplied catalog, and `complete` returns the supplied
/// reply unchanged, including any proposed actions. Those actions remain
/// unexecuted data. Fixture models and capability reports are test inputs, not
/// evidence about a real provider or model.
#[derive(Clone)]
pub struct MockProvider {
    provider_id: ProviderId,
    models: Vec<ModelInfo>,
    reply: ModelReply,
}

impl MockProvider {
    /// Creates a mock from a provider identifier, fixture models, and a reply.
    pub fn new(provider_id: ProviderId, models: Vec<ModelInfo>, reply: ModelReply) -> Self {
        Self {
            provider_id,
            models,
            reply,
        }
    }

    /// Returns the provider identifier this mock was created with.
    pub fn provider_id(&self) -> &ProviderId {
        &self.provider_id
    }

    /// Returns an offering suitable for registration with `ProviderChoices`.
    pub fn offering(&self) -> ProviderOffering {
        ProviderOffering {
            provider: self.provider_id.clone(),
            models: self.models.clone(),
        }
    }
}

impl Provider for MockProvider {
    type Error = Infallible;

    fn models(&self) -> Result<Vec<ModelInfo>, Self::Error> {
        Ok(self.models.clone())
    }

    fn complete(&mut self, _request: ModelRequest) -> Result<ModelReply, Self::Error> {
        Ok(self.reply.clone())
    }
}

/// A scripted failure returned by [`CheckedMockProvider`].
///
/// These values are offline test inputs only. They stand in for failure
/// categories a real adapter might report, but the mock performs no network
/// I/O, reads no credentials, inspects no endpoint, and infers nothing about
/// any real provider or account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MockProviderFault {
    /// The offline exchange reports an authentication/authorization rejection.
    AuthenticationRejected,
    /// The offline exchange reports a rate-limit rejection.
    RateLimited,
    /// The offline exchange reports a timeout.
    Timeout,
    /// The offline exchange reports a disconnected transport.
    Disconnected,
    /// The offline exchange reports a server-side error.
    ServerError,
}

impl fmt::Display for MockProviderFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::AuthenticationRejected => "mock provider rejected authentication",
            Self::RateLimited => "mock provider rate-limited the request",
            Self::Timeout => "mock provider request timed out",
            Self::Disconnected => "mock provider connection was disconnected",
            Self::ServerError => "mock provider returned a server error",
        })
    }
}

/// Why a supplied [`ModelReply`] failed offline shape validation.
///
/// This is not wire parsing or proof that a real reply is well formed. It
/// checks only the typed data already present in a [`ModelReply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MalformedReply {
    /// The reply has no non-whitespace text and no proposed actions.
    Empty,
    /// A proposed action at `index` failed [`validate_proposal`].
    InvalidProposal {
        /// Zero-based position in [`ModelReply::proposed_actions`].
        index: usize,
        /// Shape error reported by the existing action validation.
        error: InputValidationError,
    },
}

impl fmt::Display for MalformedReply {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("reply has no text and no proposed actions"),
            Self::InvalidProposal { index, error } => {
                write!(
                    formatter,
                    "invalid proposed action at index {}: {}",
                    index, error
                )
            }
        }
    }
}

impl std::error::Error for MalformedReply {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidProposal { error, .. } => Some(error),
            Self::Empty => None,
        }
    }
}

/// Explicit failure returned by [`CheckedMockProvider`].
///
/// Every variant is produced from caller-supplied fixture data and local
/// checks. It carries no reply text, screen image, credential, or endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockProviderError {
    /// The request's provider/model pair is not in this mock's own offering.
    SelectionNotOffered(ProviderSelection),
    /// The selected model needs `capability` but its resolved report is not
    /// [`CapabilityStatus::Verified`]. Missing, unverified, conflicting, and
    /// unsupported reports all produce this error.
    CapabilityMismatch {
        /// Capability required by the request or supplied reply.
        capability: ModelCapability,
        /// Resolved report explaining the status; its detail is preserved
        /// here rather than echoed in error text.
        report: CapabilityReport,
    },
    /// The supplied reply failed offline shape validation and was not
    /// returned as a success.
    MalformedReply(MalformedReply),
    /// A queued fault was returned before the supplied reply.
    Injected(MockProviderFault),
}

impl fmt::Display for MockProviderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SelectionNotOffered(selection) => write!(
                formatter,
                "mock provider does not offer provider {:?} model {:?}",
                selection.provider.0, selection.model.0
            ),
            Self::CapabilityMismatch { capability, report } => write!(
                formatter,
                "selected model does not have a verified {} capability: {}",
                capability_name(*capability),
                status_name(report.status)
            ),
            Self::MalformedReply(error) => write!(formatter, "malformed model reply: {}", error),
            Self::Injected(fault) => fmt::Display::fmt(fault, formatter),
        }
    }
}

impl std::error::Error for MockProviderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::MalformedReply(error) => Some(error),
            _ => None,
        }
    }
}

fn capability_name(capability: ModelCapability) -> &'static str {
    match capability {
        ModelCapability::ImageInput => "image input",
        ModelCapability::ActionProposals => "action proposal",
    }
}

fn status_name(status: CapabilityStatus) -> &'static str {
    match status {
        CapabilityStatus::Verified => "verified",
        CapabilityStatus::Unsupported => "unsupported",
        CapabilityStatus::Unverified => "unverified",
    }
}

/// Offline provider double that rejects capability mismatches, malformed
/// replies, unknown selections, and scripted faults explicitly.
///
/// Unlike [`MockProvider`], which always returns its supplied reply unchanged
/// and has `Error = Infallible`, this opt-in double implements the same
/// [`Provider`] port with [`MockProviderError`]. Each `complete` call:
///
/// 1. Rejects a selection that is not in this mock's offering.
/// 2. Rejects a request containing images unless the selected model's
///    `ImageInput` report resolves to [`CapabilityStatus::Verified`].
/// 3. Returns the next queued [`MockProviderFault`], if any, without
///    validating or returning the reply. A rejected preflight does not consume
///    a queued fault.
/// 4. Rejects a supplied reply containing proposed actions unless the selected
///    model's `ActionProposals` report resolves to `Verified`.
/// 5. Rejects an empty reply or a reply whose proposed actions fail
///    [`validate_proposal`].
///
/// It also returns a queued fault from `models` instead of the supplied
/// catalog. Failures never change the mock's catalog or reply.
///
/// This is an offline test double, not a provider adapter. It performs no
/// network I/O, reads no credentials, checks no endpoint, and never probes a
/// provider. Every capability report and fault is caller-supplied fixture
/// data; `Verified` here is not evidence about any real provider or model.
/// The mock also neither enforces image-sharing consent nor executes proposed
/// actions; callers still need those separate controls.
#[derive(Clone)]
pub struct CheckedMockProvider {
    provider_id: ProviderId,
    models: Vec<ModelInfo>,
    reply: ModelReply,
    next_models_fault: Cell<Option<MockProviderFault>>,
    next_complete_faults: VecDeque<MockProviderFault>,
    complete_calls: usize,
    models_calls: Cell<usize>,
}

impl CheckedMockProvider {
    /// Creates a checked mock from a provider identifier, fixture models, and
    /// a supplied reply. No fault is queued initially.
    pub fn new(provider_id: ProviderId, models: Vec<ModelInfo>, reply: ModelReply) -> Self {
        Self {
            provider_id,
            models,
            reply,
            next_models_fault: Cell::new(None),
            next_complete_faults: VecDeque::new(),
            complete_calls: 0,
            models_calls: Cell::new(0),
        }
    }

    /// Creates a checked mock from the data of an existing [`MockProvider`].
    pub fn from_mock(mock: MockProvider) -> Self {
        Self::new(mock.provider_id, mock.models, mock.reply)
    }

    /// Returns the provider identifier this mock was created with.
    pub fn provider_id(&self) -> &ProviderId {
        &self.provider_id
    }

    /// Returns an offering suitable for registration with `ProviderChoices`.
    pub fn offering(&self) -> ProviderOffering {
        ProviderOffering {
            provider: self.provider_id.clone(),
            models: self.models.clone(),
        }
    }

    /// Makes the next `models` call return the supplied fault.
    ///
    /// Arming another models fault before it is consumed replaces the pending
    /// one. Complete faults and the supplied catalog are unaffected.
    pub fn fail_next_models(&mut self, fault: MockProviderFault) {
        self.next_models_fault.set(Some(fault));
    }

    /// Queues a fault for a later `complete` call.
    ///
    /// Faults are returned in first-in, first-out order. A call consumes one
    /// only after selection and image-input preflight checks pass, and before
    /// reply capability and shape validation. The mock does not retry.
    pub fn fail_next_complete(&mut self, fault: MockProviderFault) {
        self.next_complete_faults.push_back(fault);
    }

    /// Returns how many queued complete faults have not been consumed.
    pub fn pending_complete_faults(&self) -> usize {
        self.next_complete_faults.len()
    }

    /// Returns how many times `complete` has been called, including calls that
    /// returned an error. No request content is retained.
    pub fn complete_calls(&self) -> usize {
        self.complete_calls
    }

    /// Returns how many times `models` has been called, including calls that
    /// returned an injected fault.
    pub fn models_calls(&self) -> usize {
        self.models_calls.get()
    }

    fn offered_model(
        &self,
        selection: &ProviderSelection,
    ) -> Result<&ModelInfo, MockProviderError> {
        if selection.provider != self.provider_id {
            return Err(MockProviderError::SelectionNotOffered(selection.clone()));
        }
        self.models
            .iter()
            .find(|entry| entry.id == selection.model)
            .ok_or_else(|| MockProviderError::SelectionNotOffered(selection.clone()))
    }

    fn require_verified(
        &self,
        model: &ModelInfo,
        capability: ModelCapability,
    ) -> Result<(), MockProviderError> {
        let report = model.capability_report(capability);
        if report.status == CapabilityStatus::Verified {
            Ok(())
        } else {
            Err(MockProviderError::CapabilityMismatch { capability, report })
        }
    }

    fn check_reply(&self, model: &ModelInfo, reply: &ModelReply) -> Result<(), MockProviderError> {
        if !reply.proposed_actions.is_empty() {
            self.require_verified(model, ModelCapability::ActionProposals)?;
        }

        let has_text = reply
            .text
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty());
        if !has_text && reply.proposed_actions.is_empty() {
            return Err(MockProviderError::MalformedReply(MalformedReply::Empty));
        }

        for (index, proposal) in reply.proposed_actions.iter().enumerate() {
            if let Err(error) = validate_proposal(proposal) {
                return Err(MockProviderError::MalformedReply(
                    MalformedReply::InvalidProposal { index, error },
                ));
            }
        }
        Ok(())
    }
}

impl Provider for CheckedMockProvider {
    type Error = MockProviderError;

    fn models(&self) -> Result<Vec<ModelInfo>, Self::Error> {
        self.models_calls.set(self.models_calls.get() + 1);
        if let Some(fault) = self.next_models_fault.take() {
            return Err(MockProviderError::Injected(fault));
        }
        Ok(self.models.clone())
    }

    fn complete(&mut self, request: ModelRequest) -> Result<ModelReply, Self::Error> {
        self.complete_calls += 1;

        {
            let model = self.offered_model(&request.selection)?;
            if !request.images.is_empty() {
                self.require_verified(model, ModelCapability::ImageInput)?;
            }
        }
        if let Some(fault) = self.next_complete_faults.pop_front() {
            return Err(MockProviderError::Injected(fault));
        }
        let model = self.offered_model(&request.selection)?;
        self.check_reply(model, &self.reply)?;
        Ok(self.reply.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::InputAction;

    fn provider_id(value: &str) -> ProviderId {
        ProviderId(value.to_owned())
    }

    fn model_id(value: &str) -> ModelId {
        ModelId(value.to_owned())
    }

    fn selection(provider: &str, model: &str) -> ProviderSelection {
        ProviderSelection {
            provider: provider_id(provider),
            model: model_id(model),
        }
    }

    fn report(capability: ModelCapability, status: CapabilityStatus) -> CapabilityReport {
        CapabilityReport {
            capability,
            status,
            detail: None,
        }
    }

    fn detailed_report(
        capability: ModelCapability,
        status: CapabilityStatus,
        detail: &str,
    ) -> CapabilityReport {
        CapabilityReport {
            capability,
            status,
            detail: Some(detail.to_owned()),
        }
    }

    fn model(id: &str, capabilities: Vec<CapabilityReport>) -> ModelInfo {
        ModelInfo {
            id: model_id(id),
            name: format!("{} fixture", id),
            capabilities,
        }
    }

    fn screen_requirements() -> CapabilityRequirements {
        CapabilityRequirements::new().require(ModelCapability::ImageInput)
    }

    fn screen_and_action_requirements() -> CapabilityRequirements {
        screen_requirements().require(ModelCapability::ActionProposals)
    }

    #[test]
    fn missing_reports_are_unverified_not_supported() {
        let fixture = model("text-fixture", Vec::new());

        let resolved = fixture.capability_report(ModelCapability::ImageInput);
        assert_eq!(resolved.capability, ModelCapability::ImageInput);
        assert_eq!(resolved.status, CapabilityStatus::Unverified);
        assert_eq!(resolved.detail, None);

        let check = fixture.check_requirements(screen_requirements());
        assert_eq!(check.outcome, CapabilityOutcome::Unverified);
        assert_eq!(check.findings, vec![resolved]);
    }

    #[test]
    fn only_required_capabilities_affect_the_outcome() {
        let fixture = model(
            "image-only-fixture",
            vec![
                report(ModelCapability::ImageInput, CapabilityStatus::Verified),
                report(
                    ModelCapability::ActionProposals,
                    CapabilityStatus::Unsupported,
                ),
            ],
        );

        let image_check = fixture.check_requirements(screen_requirements());
        assert_eq!(image_check.outcome, CapabilityOutcome::RequirementsMet);
        assert_eq!(
            image_check.findings,
            vec![report(
                ModelCapability::ImageInput,
                CapabilityStatus::Verified
            )]
        );

        let action_requirements =
            CapabilityRequirements::new().require(ModelCapability::ActionProposals);
        let action_check = fixture.check_requirements(action_requirements);
        assert_eq!(action_check.outcome, CapabilityOutcome::Unsupported);
        assert_eq!(
            action_check.findings,
            vec![report(
                ModelCapability::ActionProposals,
                CapabilityStatus::Unsupported
            )]
        );

        let both_check = fixture.check_requirements(screen_and_action_requirements());
        assert_eq!(both_check.outcome, CapabilityOutcome::Unsupported);
        assert_eq!(
            both_check.findings,
            vec![
                report(ModelCapability::ImageInput, CapabilityStatus::Verified),
                report(
                    ModelCapability::ActionProposals,
                    CapabilityStatus::Unsupported
                ),
            ]
        );
    }

    #[test]
    fn unverified_required_capability_prevents_requirements_met() {
        let fixture = model(
            "partial-fixture",
            vec![report(
                ModelCapability::ImageInput,
                CapabilityStatus::Verified,
            )],
        );

        let check = fixture.check_requirements(screen_and_action_requirements());
        assert_eq!(check.outcome, CapabilityOutcome::Unverified);
        assert_eq!(
            check.findings,
            vec![
                report(ModelCapability::ImageInput, CapabilityStatus::Verified),
                report(
                    ModelCapability::ActionProposals,
                    CapabilityStatus::Unverified
                ),
            ]
        );
    }

    #[test]
    fn unsupported_takes_precedence_but_unverified_findings_remain_visible() {
        let fixture = model(
            "unsupported-fixture",
            vec![report(
                ModelCapability::ImageInput,
                CapabilityStatus::Unsupported,
            )],
        );

        let check = fixture.check_requirements(screen_and_action_requirements());
        assert_eq!(check.outcome, CapabilityOutcome::Unsupported);
        assert_eq!(
            check.findings,
            vec![
                report(
                    ModelCapability::ImageInput,
                    CapabilityStatus::Unsupported
                ),
                report(
                    ModelCapability::ActionProposals,
                    CapabilityStatus::Unverified
                ),
            ]
        );
    }

    #[test]
    fn no_requirements_are_met_for_a_text_only_model() {
        let fixture = model(
            "text-only-fixture",
            vec![report(
                ModelCapability::ImageInput,
                CapabilityStatus::Unsupported,
            )],
        );

        let check = fixture.check_requirements(CapabilityRequirements::new());
        assert_eq!(check.outcome, CapabilityOutcome::RequirementsMet);
        assert!(check.findings.is_empty());
    }

    #[test]
    fn requirements_are_additive_and_deduplicated() {
        let requirements = CapabilityRequirements::new()
            .require(ModelCapability::ImageInput)
            .require(ModelCapability::ImageInput)
            .require(ModelCapability::ActionProposals);

        assert!(requirements.requires(ModelCapability::ImageInput));
        assert!(requirements.requires(ModelCapability::ActionProposals));
        assert_eq!(
            requirements.required_capabilities(),
            vec![
                ModelCapability::ImageInput,
                ModelCapability::ActionProposals
            ]
        );
        assert!(!CapabilityRequirements::new().requires(ModelCapability::ImageInput));
    }

    #[test]
    fn consistent_duplicate_reports_keep_status_and_conflicts_are_unverified() {
        let consistent = model(
            "duplicate-fixture",
            vec![
                detailed_report(
                    ModelCapability::ImageInput,
                    CapabilityStatus::Verified,
                    "fixture evidence one",
                ),
                detailed_report(
                    ModelCapability::ImageInput,
                    CapabilityStatus::Verified,
                    "fixture evidence two",
                ),
            ],
        );
        let resolved = consistent.capability_report(ModelCapability::ImageInput);
        assert_eq!(resolved.status, CapabilityStatus::Verified);
        assert_eq!(resolved.detail.as_deref(), Some("fixture evidence one"));

        let conflicting = model(
            "conflict-fixture",
            vec![
                report(ModelCapability::ImageInput, CapabilityStatus::Verified),
                report(
                    ModelCapability::ImageInput,
                    CapabilityStatus::Unsupported,
                ),
            ],
        );
        let resolved = conflicting.capability_report(ModelCapability::ImageInput);
        assert_eq!(resolved.status, CapabilityStatus::Unverified);
        assert!(resolved.detail.is_some());
        assert_eq!(
            conflicting.check_requirements(screen_requirements()).outcome,
            CapabilityOutcome::Unverified
        );
    }

    #[test]
    fn valid_selection_is_remembered_and_explicitly_replaceable() {
        let mut choices = ProviderChoices::default();
        assert_eq!(choices.selected(), None);
        assert_eq!(
            choices.assess_selected(screen_requirements()),
            Err(SelectionError::NoSelection)
        );

        choices
            .add_offering(ProviderOffering {
                provider: provider_id("fixture-provider"),
                models: vec![
                    model("model-a", Vec::new()),
                    model("model-b", Vec::new()),
                ],
            })
            .unwrap();

        let first = selection("fixture-provider", "model-a");
        choices.select(first.clone()).unwrap();
        assert_eq!(choices.selected(), Some(&first));
        assert_eq!(choices.offerings().len(), 1);
        assert_eq!(
            choices
                .model(&provider_id("fixture-provider"), &model_id("model-b"))
                .map(|entry| entry.id.clone()),
            Some(model_id("model-b"))
        );

        let second = selection("fixture-provider", "model-b");
        choices.select(second.clone()).unwrap();
        assert_eq!(choices.selected(), Some(&second));
    }

    #[test]
    fn invalid_choice_keeps_the_previous_selection() {
        let mut choices = ProviderChoices::new();
        choices
            .add_offering(ProviderOffering {
                provider: provider_id("fixture-a"),
                models: vec![model("shared", Vec::new()), model("a-only", Vec::new())],
            })
            .unwrap();
        choices
            .add_offering(ProviderOffering {
                provider: provider_id("fixture-b"),
                models: vec![model("shared", Vec::new()), model("b-only", Vec::new())],
            })
            .unwrap();

        let original = selection("fixture-a", "a-only");
        choices.select(original.clone()).unwrap();

        let unknown_provider = selection("fixture-missing", "shared");
        assert_eq!(
            choices.select(unknown_provider),
            Err(SelectionError::ProviderNotOffered(provider_id(
                "fixture-missing"
            )))
        );
        assert_eq!(choices.selected(), Some(&original));

        let wrong_provider = selection("fixture-a", "b-only");
        assert_eq!(
            choices.select(wrong_provider),
            Err(SelectionError::ModelNotOffered {
                provider: provider_id("fixture-a"),
                model: model_id("b-only"),
            })
        );
        assert_eq!(choices.selected(), Some(&original));
        assert_eq!(
            choices
                .assess_selected(CapabilityRequirements::new())
                .unwrap()
                .outcome,
            CapabilityOutcome::RequirementsMet
        );
    }

    #[test]
    fn duplicate_catalog_entries_are_rejected_without_side_effects() {
        let mut choices = ProviderChoices::new();
        choices
            .add_offering(ProviderOffering {
                provider: provider_id("fixture-a"),
                models: vec![model("model-a", Vec::new())],
            })
            .unwrap();
        let chosen = selection("fixture-a", "model-a");
        choices.select(chosen.clone()).unwrap();

        let duplicate_provider = ProviderOffering {
            provider: provider_id("fixture-a"),
            models: vec![model("model-other", Vec::new())],
        };
        assert_eq!(
            choices.add_offering(duplicate_provider),
            Err(CatalogError::DuplicateProvider(provider_id("fixture-a")))
        );
        assert_eq!(choices.offerings().len(), 1);
        assert_eq!(choices.selected(), Some(&chosen));

        let duplicate_model = ProviderOffering {
            provider: provider_id("fixture-b"),
            models: vec![model("same", Vec::new()), model("same", Vec::new())],
        };
        assert_eq!(
            choices.add_offering(duplicate_model),
            Err(CatalogError::DuplicateModel {
                provider: provider_id("fixture-b"),
                model: model_id("same"),
            })
        );
        assert_eq!(choices.offerings().len(), 1);
        assert_eq!(choices.offering(&provider_id("fixture-b")), None);
        assert_eq!(choices.selected(), Some(&chosen));
    }

    #[test]
    fn capability_failures_do_not_auto_switch_the_selected_model() {
        let mut choices = ProviderChoices::new();
        choices
            .add_offering(ProviderOffering {
                provider: provider_id("fixture"),
                models: vec![
                    model(
                        "image-fixture",
                        vec![report(
                            ModelCapability::ImageInput,
                            CapabilityStatus::Verified,
                        )],
                    ),
                    model(
                        "text-only-fixture",
                        vec![report(
                            ModelCapability::ImageInput,
                            CapabilityStatus::Unsupported,
                        )],
                    ),
                ],
            })
            .unwrap();

        let chosen = selection("fixture", "text-only-fixture");
        choices.select(chosen.clone()).unwrap();

        let unsupported = choices.assess_selected(screen_requirements()).unwrap();
        assert_eq!(unsupported.outcome, CapabilityOutcome::Unsupported);
        assert_eq!(choices.selected(), Some(&chosen));

        let unverified = choices
            .assess_selected(
                CapabilityRequirements::new().require(ModelCapability::ActionProposals),
            )
            .unwrap();
        assert_eq!(unverified.outcome, CapabilityOutcome::Unverified);
        assert_eq!(choices.selected(), Some(&chosen));

        let mixed = choices
            .assess_selected(screen_and_action_requirements())
            .unwrap();
        assert_eq!(mixed.outcome, CapabilityOutcome::Unsupported);
        assert_eq!(
            mixed.findings,
            vec![
                report(
                    ModelCapability::ImageInput,
                    CapabilityStatus::Unsupported
                ),
                report(
                    ModelCapability::ActionProposals,
                    CapabilityStatus::Unverified
                ),
            ]
        );
        assert_eq!(choices.selected(), Some(&chosen));

        let plain_text = choices
            .assess_selected(CapabilityRequirements::new())
            .unwrap();
        assert_eq!(plain_text.outcome, CapabilityOutcome::RequirementsMet);
        assert_eq!(choices.selected(), Some(&chosen));
    }

    #[test]
    fn mock_provider_is_deterministic_without_network_or_credentials() {
        let listed_model = model(
            "vision-fixture",
            vec![report(
                ModelCapability::ImageInput,
                CapabilityStatus::Verified,
            )],
        );
        let reply = ModelReply {
            text: Some("mock fixture reply".to_owned()),
            proposed_actions: vec![ActionProposal(InputAction::TypeText {
                text: "fixture text".to_owned(),
            })],
        };
        let mut mock = MockProvider::new(
            provider_id("mock-fixture"),
            vec![listed_model.clone()],
            reply.clone(),
        );
        assert_eq!(mock.provider_id(), &provider_id("mock-fixture"));

        let offered = mock.offering();
        assert_eq!(offered.provider, provider_id("mock-fixture"));
        assert_eq!(offered.models, vec![listed_model.clone()]);

        let mut choices = ProviderChoices::new();
        choices.add_offering(offered).unwrap();
        let chosen = selection("mock-fixture", "vision-fixture");
        choices.select(chosen.clone()).unwrap();
        let check = choices.assess_selected(screen_requirements()).unwrap();
        assert_eq!(check.outcome, CapabilityOutcome::RequirementsMet);

        let request = ModelRequest {
            job_id: JobId(7),
            selection: chosen,
            prompt: "fixture-only prompt".to_owned(),
            images: Vec::new(),
        };
        let first = Provider::complete(&mut mock, request.clone()).unwrap();
        let second = Provider::complete(&mut mock, request).unwrap();
        assert!(first == reply);
        assert!(second == first);
        assert_eq!(Provider::models(&mock).unwrap(), vec![listed_model]);
    }
}
