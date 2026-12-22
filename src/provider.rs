//! User-selectable AI provider contracts.
//!
//! No provider adapter, endpoint, credential handling, or network I/O is
//! implemented here.

use crate::input::ActionProposal;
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

/// Port implemented by each provider adapter.
///
/// Calls may block on I/O; scheduling and cancellation belong to the future
/// runtime, not this interface. No implementation ships in this scaffold.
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
