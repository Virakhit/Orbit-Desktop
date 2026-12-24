//! Single cancellable transport. Fixed origins prevent credentials following a
//! redirect, model-proposed URL or untrusted preference file.
use super::{agent::*, model::encode, Fallible};
use base64::{engine::general_purpose::STANDARD, Engine};
use orbit_desktop::{
    provider::{
        estimate_cost_micros, extract_usage, parse_completion, parse_go_catalog, plan_completion,
        select_transport, ApiProtocol, BudgetLimits, CompletedProposal, CompletionOptions,
        GoModelMetadata, ProviderError, ProviderFeature, ProviderKind, ReadinessKey, ReplyMode,
        StreamLimits, StreamParser, TokenPricing, TokenUsage, TransportMode, UsageSnapshot,
        ANTHROPIC_MESSAGES_ENDPOINT, ANTHROPIC_MODELS_ENDPOINT, OLLAMA_CHAT_COMPLETIONS_ENDPOINT,
        OLLAMA_LOOPBACK_CAVEAT, OLLAMA_MODELS_ENDPOINT, OPENAI_MODELS_ENDPOINT,
        OPENAI_RESPONSES_ENDPOINT, OPENCODE_GO_MODELS_ENDPOINT, TOOL_NAME,
    },
    runtime::StopToken,
    screen::ScreenFrame,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    hash::{BuildHasher, RandomState},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::Security::Credentials::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    OpenAI,
    Anthropic,
    Ollama,
    Go,
}
pub const SERVICES: [Service; 4] = [
    Service::OpenAI,
    Service::Anthropic,
    Service::Ollama,
    Service::Go,
];
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    #[serde(default)]
    pub fast: bool,
    #[serde(default)]
    pub low: bool,
    pub service: Service,
    pub model: String,
}
#[cfg(test)]
impl Default for Choice {
    fn default() -> Self {
        Self {
            fast: false,
            low: false,
            service: Service::OpenAI,
            model: "gpt-6-luna".into(),
        }
    }
}
fn prefs() -> Option<std::path::PathBuf> {
    Some(
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("OrbitDesktop")
            .join("model.json"),
    )
}
/// Product launch preferences contain no credential, probe result or grant.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchPreferences {
    // Older launchers persisted an offline switch. Never use it to grant readiness.
    #[serde(default, skip_serializing, rename = "offline")]
    pub _legacy_offline: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openai_environment: Option<bool>,
    pub text_only: bool,
    pub stream: bool,
}
impl LaunchPreferences {
    pub fn load() -> Self {
        prefs()
            .and_then(|p| std::fs::read(p.with_file_name("launcher.json")).ok())
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default()
    }
    pub fn persist(&self) -> Fallible<()> {
        let f = prefs()
            .ok_or("No local app directory")?
            .with_file_name("launcher.json");
        std::fs::create_dir_all(f.parent().unwrap())
            .and_then(|_| std::fs::write(f, serde_json::to_vec(self)?))
            .map_err(|_| "Unable to save launcher settings")
    }
}

impl Choice {
    pub fn terra(&self) -> bool {
        self.service == Service::OpenAI && self.model == "gpt-6.1-terra"
    }
    pub fn effort(&self) -> &'static str {
        if !self.terra() {
            "model default"
        } else if self.low {
            "low"
        } else {
            "medium"
        }
    }
    pub fn processing(&self) -> &'static str {
        if self.fast {
            "fast"
        } else {
            "default"
        }
    }
    pub fn valid(&self) -> bool {
        if (self.fast || self.low) && !self.terra() {
            return false;
        }
        !self.model.is_empty()
            && !self.model.starts_with("sk-")
            && self.model.len() <= 100
            && self
                .model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.:/".contains(&b))
            && match self.service {
                Service::OpenAI => true,
                Service::Anthropic => self.model.starts_with("claude-"),
                // Catalog membership is checked by metadata(); inference stays blocked.
                Service::Go => true,
                Service::Ollama => !self.model.to_lowercase().contains("cloud"),
            }
    }
    pub fn load() -> Option<Self> {
        let v: Self = serde_json::from_slice(&std::fs::read(prefs()?).ok()?).ok()?;
        v.valid().then_some(v)
    }
    pub fn persist(&self) -> Fallible<()> {
        if !self.valid() {
            return Err("Check model ID. No settings saved.");
        }
        let f = prefs().ok_or("No local app directory")?;
        std::fs::create_dir_all(f.parent().unwrap())
            .and_then(|_| std::fs::write(f, serde_json::to_vec(self)?))
            .map_err(|_| "Unable to save model choice")
    }
    pub fn destination(&self) -> String {
        format!(
            "{:?} / {}\r\n{}",
            self.service,
            self.model,
            self.service.endpoint(false)
        )
    }
    pub fn provider_kind(&self) -> ProviderKind {
        match self.service {
            Service::OpenAI => ProviderKind::OpenAi,
            Service::Anthropic => ProviderKind::Anthropic,
            Service::Ollama => ProviderKind::Ollama,
            Service::Go => ProviderKind::OpenCodeGo,
        }
    }
    /// Binding used by the capability registry; no credential material is included.
    #[allow(dead_code)] // additive seam for capability registry integration
    pub fn readiness_key(&self, account: &str, session: u64) -> ReadinessKey {
        ReadinessKey::new(
            self.provider_kind().id(),
            &self.model,
            self.service.endpoint(false),
            &format!("{account}|{}|{}", self.processing(), self.effort()),
            self.service.credential_revision(),
            session,
        )
    }
    /// Verified Terra Fast multiplier for short-context list prices.
    fn fast_price(&self) -> Option<TokenPricing> {
        if !self.terra() {
            return None;
        }
        let mut price = self.pricing()?;
        price.input_micros_per_million_tokens *= 2;
        price.output_micros_per_million_tokens *= 2;
        Some(price)
    }
    pub fn pricing(&self) -> Option<TokenPricing> {
        if self.service == Service::OpenAI {
            orbit_desktop::provider::documented_openai_model(&self.model)
                .map(|model| model.pricing())
        } else {
            None
        }
    }
}
/// Windows applications may inherit an old environment from the launching shell.
/// Prefer the current user's explicit setting. Never mutate the environment or
/// pass credentials to child processes through a new environment variable.
fn openai_environment() -> Option<String> {
    use windows::{
        core::w,
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
            System::Registry::*,
        },
    };
    let mut buf = [0u16; 2049];
    let mut size = size_of_val(&buf) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Environment"),
            w!("OPENAI_API_KEY"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    // If a user-level value was removed during this process, do not use
    // an inherited stale copy. Restart to opt into a process-only key.
    static USER_SETTING_SEEN: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    if result != ERROR_FILE_NOT_FOUND {
        USER_SETTING_SEEN.store(true, Ordering::SeqCst);
    } else if USER_SETTING_SEEN.load(Ordering::SeqCst) {
        return None;
    }
    let value = match result {
        ERROR_SUCCESS => {
            let end = buf.iter().position(|x| *x == 0).unwrap_or(buf.len());
            let value = String::from_utf16(&buf[..end]).unwrap_or_default();
            buf.fill(0);
            value
        }
        ERROR_FILE_NOT_FOUND => std::env::var_os("OPENAI_API_KEY")?
            .into_string()
            .unwrap_or_default(),
        // An unreadable or oversized setting must not silently select another account.
        _ => String::new(),
    };
    Some(value)
}
fn environment_revision(key: &str) -> u64 {
    static SALT: std::sync::OnceLock<RandomState> = std::sync::OnceLock::new();
    SALT.get_or_init(RandomState::new)
        .hash_one(("OPENAI_API_KEY", key))
}
fn validate_environment_key(value: String) -> Fallible<String> {
    if value.is_empty() || value.len() > 2048 || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Check OPENAI_API_KEY in Windows. Expected a nonempty key without spaces.");
    }
    Ok(value)
}
// There is one interactive launcher per desktop. Only its idle setup screen
// can switch sources. Workers must never fall back to a different account.
static USE_OPENAI_ENV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn choose_openai_source(environment: Option<bool>) {
    let use_env = environment.unwrap_or_else(|| openai_environment().is_some());
    if USE_OPENAI_ENV.swap(use_env, Ordering::SeqCst) != use_env {
        CREDENTIAL_REVISIONS[Service::OpenAI.revision_slot()].fetch_add(1, Ordering::SeqCst);
    }
}

impl Service {
    pub fn uses_environment(self) -> bool {
        self == Self::OpenAI && USE_OPENAI_ENV.load(Ordering::SeqCst)
    }
    pub fn check_source(self) -> Fallible<()> {
        if self.uses_environment() {
            self.key()?;
        }
        Ok(())
    }
    pub fn endpoint(self, list: bool) -> &'static str {
        match (self, list) {
            (Self::OpenAI, true) => OPENAI_MODELS_ENDPOINT,
            (Self::OpenAI, false) => OPENAI_RESPONSES_ENDPOINT,
            (Self::Anthropic, true) => ANTHROPIC_MODELS_ENDPOINT,
            (Self::Anthropic, false) => ANTHROPIC_MESSAGES_ENDPOINT,
            (Self::Ollama, true) => OLLAMA_MODELS_ENDPOINT,
            (Self::Ollama, false) => OLLAMA_CHAT_COMPLETIONS_ENDPOINT,
            (Self::Go, true) => OPENCODE_GO_MODELS_ENDPOINT,
            (Self::Go, false) => super::model::URL,
        }
    }
    fn revision_slot(self) -> usize {
        match self {
            Self::OpenAI => 0,
            Self::Anthropic => 1,
            Self::Ollama => 2,
            Self::Go => 3,
        }
    }
    /// Opaque non-secret credential generation; changes on save/replace/delete.
    #[allow(dead_code)] // additive seam for capability registry integration
    pub fn credential_revision(self) -> u64 {
        let generation = CREDENTIAL_REVISIONS[self.revision_slot()].load(Ordering::SeqCst);
        if !matches!(self, Service::OpenAI | Service::Anthropic) {
            return generation;
        }
        if self.uses_environment() {
            return generation.rotate_left(39)
                ^ environment_revision(&openai_environment().unwrap_or_default());
        }
        // Credential Manager changes made by another process also invalidate
        // both discovery and readiness. No key bytes enter the binding.
        let vault = self.vault();
        unsafe {
            let mut c = std::ptr::null_mut();
            if CredReadW(PCWSTR(vault.as_ptr()), CRED_TYPE_GENERIC, None, &mut c).is_err() {
                return generation;
            }
            let t = (*c).LastWritten;
            let modified = (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
            CredFree(c.cast());
            generation.rotate_left(39) ^ modified
        }
    }
    fn vault(self) -> Vec<u16> {
        format!("OrbitDesktop/{self:?}\0").encode_utf16().collect()
    }
    pub fn store(self, mut key: String) -> Fallible<()> {
        if self.uses_environment() {
            return Err("OPENAI_API_KEY is active. Change it in Windows environment settings.");
        }
        if self == Self::Ollama || key.len() > 2048 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Invalid key or local service");
        }
        let mut name = self.vault();
        let result: Fallible<()> = unsafe {
            if key.is_empty() {
                CredDeleteW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None)
                    .map_err(|_| "No stored credential or delete failed")?;
            } else {
                let c = CREDENTIALW {
                    Type: CRED_TYPE_GENERIC,
                    TargetName: PWSTR(name.as_mut_ptr()),
                    Persist: CRED_PERSIST_LOCAL_MACHINE,
                    CredentialBlobSize: key.len() as _,
                    CredentialBlob: key.as_mut_ptr(),
                    ..Default::default()
                };
                let result = CredWriteW(&c, 0);
                key.as_bytes_mut().fill(0);
                result.map_err(|_| "Credential Manager write failed")?;
            }
            Ok(())
        };
        if result.is_ok() {
            CREDENTIAL_REVISIONS[self.revision_slot()].fetch_add(1, Ordering::SeqCst);
        }
        result
    }
    pub fn configured(self) -> bool {
        if self.uses_environment() {
            return self.key().is_ok();
        }
        let name = self.vault();
        unsafe {
            let mut c = std::ptr::null_mut();
            if CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None, &mut c).is_err() {
                return false;
            }
            let ok = (*c).CredentialBlobSize > 0;
            CredFree(c.cast());
            ok
        }
    }
    pub fn key(self) -> Fallible<String> {
        if self.uses_environment() {
            return validate_environment_key(
                openai_environment()
                    .ok_or("Set OPENAI_API_KEY in Windows or choose Enter / saved key.")?,
            );
        }
        let name = self.vault();
        unsafe {
            let mut c = std::ptr::null_mut();
            if CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None, &mut c).is_ok() {
                let blob = (*c).CredentialBlob;
                let n = (*c).CredentialBlobSize as usize;
                let key = if blob.is_null() || n == 0 || n > 2048 {
                    None
                } else {
                    let bytes = std::slice::from_raw_parts_mut(blob, n);
                    let s = std::str::from_utf8(bytes).ok().map(str::to_owned);
                    bytes.fill(0);
                    s
                };
                CredFree(c.cast());
                return key.ok_or("Invalid stored credential");
            }
        }
        Err("No stored key. Save a credential for this provider first.")
    }
}
static CREDENTIAL_REVISIONS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const BAD: &str = "Unexpected, partial or multiple provider outputs. No action.";

fn inference_error(c: &Choice, error: ProviderError) -> &'static str {
    if c.fast
        && matches!(
            error,
            ProviderError::AuthenticationRejected
                | ProviderError::RequestRejected
                | ProviderError::ServiceUnavailable
        )
    {
        "Fast request rejected or unavailable. Check the model and account or choose Standard. No retry."
    } else {
        legacy_error(error)
    }
}
fn legacy_error(error: ProviderError) -> &'static str {
    match error {
        ProviderError::InvalidRequest(message) | ProviderError::Local(message) => message,
        ProviderError::UnknownModel => "Unknown provider/model. Check the model ID.",
        ProviderError::ReasoningUnsupported => {
            "Reasoning effort not supported by this model or adapter. No request sent."
        }
        ProviderError::InferenceBlocked(_) => {
            "Go requires coding-agent traffic. Desktop inference disabled."
        }
        ProviderError::CapabilityUnverified(feature) => match feature {
            ProviderFeature::Vision => "Image input capability unverified. No image sent.",
            ProviderFeature::StructuredStep => {
                "Structured step capability unverified. No request sent."
            }
            ProviderFeature::Streaming => "Streaming capability unverified. No stream sent.",
            _ => "Capability unverified. No request sent.",
        },
        ProviderError::BudgetExhausted(_) => "Task budget exhausted. No retry.",
        ProviderError::AuthenticationRejected => {
            "Authentication or access denied. Check the selected account."
        }
        ProviderError::RateLimited => "Rate limited. No retry or fallback.",
        ProviderError::RequestRejected => {
            "Model or requested format rejected. Capability unverified."
        }
        ProviderError::ServiceUnavailable => "Service unavailable. No retry.",
        ProviderError::ResponseTooLarge => "Response too large",
        ProviderError::MalformedOutput(_) => BAD,
        ProviderError::ProviderFailed => "Provider reported failure. No action.",
        ProviderError::Refused => "Provider refused the request. No action.",
        ProviderError::Incomplete => "Provider response incomplete. No action.",
        ProviderError::Timeout | ProviderError::DeliveryUnknown => {
            "Request failed or timed out. Delivery unknown."
        }
        ProviderError::Cancelled => "Cancelled. Prior delivery possible.",
        ProviderError::DeltaRejected(_) => "Display rejected a streamed delta. Request cancelled.",
    }
}

fn protocol_for(service: Service) -> Option<ApiProtocol> {
    match service {
        Service::OpenAI => Some(ApiProtocol::OpenAiResponses),
        Service::Anthropic => Some(ApiProtocol::AnthropicMessages),
        Service::Ollama => Some(ApiProtocol::OpenAiChatCompletions),
        Service::Go => None,
    }
}

fn instructions(tool: bool) -> &'static str {
    if tool {
        RULES
    } else {
        "Answer from user text alone. No desktop access. Do not claim to have observed or executed anything."
    }
}

fn build_body(
    c: &Choice,
    prompt: &str,
    png: Option<&str>,
    schema: Option<Value>,
    stream: bool,
) -> Fallible<Value> {
    let tool = schema.is_some();
    let options = CompletionOptions {
        fast: c.fast,
        reasoning: c.terra().then_some(if c.low {
            orbit_desktop::provider::ReasoningEffort::Low
        } else {
            orbit_desktop::provider::ReasoningEffort::Medium
        }),
        stream,
        tool_schema: schema,
        max_output_tokens: if tool { 1024 } else { 1536 },
        instructions: Some(instructions(tool).into()),
    };
    plan_completion(c.provider_kind(), &c.model, prompt, png, &options)
        .map(|planned| planned.body)
        .map_err(legacy_error)
}

#[allow(dead_code)] // baseline payload seam retained for compatibility tests
pub(super) fn payload(
    c: &Choice,
    prompt: &str,
    png: Option<&str>,
    schema: Option<Value>,
) -> Fallible<Value> {
    build_body(c, prompt, png, schema, false)
}

#[allow(dead_code)] // baseline parse seam retained for compatibility tests
fn parse(service: Service, v: &Value, tool: bool) -> Fallible<String> {
    let protocol = protocol_for(service).ok_or(BAD)?;
    let mode = if tool {
        ReplyMode::StructuredStep
    } else {
        ReplyMode::Text
    };
    let parsed = parse_completion(protocol, v, mode, None).map_err(legacy_error)?;
    if tool {
        parsed.proposal.map(|p| p.arguments_json).ok_or(BAD)
    } else {
        parsed.text.ok_or(BAD)
    }
}

fn http_error(status: u16) -> ProviderError {
    match status {
        200 => ProviderError::Local("success"),
        401 | 403 => ProviderError::AuthenticationRejected,
        429 => ProviderError::RateLimited,
        400 | 404 | 422 => ProviderError::RequestRejected,
        _ => ProviderError::ServiceUnavailable,
    }
}
fn ensure_success_status(status: u16) -> Result<(), ProviderError> {
    if status == 200 {
        Ok(())
    } else {
        Err(http_error(status))
    }
}

/// Decodes one provider proposal into the existing v1 `Step` schema and checks
/// it against the caller's current scope. Provider data never executes here.
#[allow(dead_code)] // additive seam for the coordinator/policy integration
pub fn decode_proposal(proposal: &CompletedProposal, scope: &Scope) -> Fallible<Step> {
    if proposal.tool_name != TOOL_NAME {
        return Err(BAD);
    }
    let step: Step = serde_json::from_str(&proposal.arguments_json).map_err(|_| BAD)?;
    scope.validate(&step)?;
    Ok(step)
}

#[allow(dead_code)] // baseline status seam retained for compatibility tests
fn status(n: u16) -> Fallible<()> {
    match n {
        200 => Ok(()),
        401 | 403 => Err("Authentication or access denied. Check the selected account."),
        429 => Err("Rate limited. No retry or fallback."),
        400 | 404 | 422 => Err("Model or requested format rejected. Capability unverified."),
        _ => Err("Service unavailable. No retry."),
    }
}

fn send_error(error: reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        ProviderError::Timeout
    } else {
        ProviderError::DeliveryUnknown
    }
}

struct Transport {
    binding: Option<(Choice, u64)>,
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}
use std::sync::{Arc, Mutex};
static POOL: Mutex<Option<Arc<Transport>>> = Mutex::new(None);
pub(super) fn reset_transport() {
    if let Ok(mut slot) = POOL.lock() {
        *slot = None;
    }
}
fn transport(binding: Option<(Choice, u64)>) -> Result<Arc<Transport>, ProviderError> {
    let err = ProviderError::Local("Transport unavailable");
    let mut slot = POOL.lock().map_err(|_| err.clone())?;
    if let Some(pool) = slot.as_ref().filter(|p| p.binding == binding) {
        return Ok(pool.clone());
    }
    let _cold = super::perf::span("cold setup");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| err.clone())?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(1)
        .pool_idle_timeout(Duration::from_secs(60))
        .connector_layer(super::perf::Connect)
        .timeout(Duration::from_secs(35))
        .build()
        .map_err(|_| err)?;
    let pool = Arc::new(Transport {
        binding,
        client,
        runtime,
    });
    // Legacy unbound callers (including speech) keep one-shot clients.
    // Only the offline loopback fixture may pool without a credential.
    if pool.binding.is_some() || cfg!(test) {
        *slot = Some(pool.clone());
    }
    Ok(pool)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Delivery {
    #[default]
    NotSent,
    Unknown,
    Received,
}

fn request_with_limit(
    delivery: &mut Delivery,
    choice: Option<&Choice>,
    stop: &StopToken,
    max_response_bytes: usize,
    make: impl FnOnce(reqwest::Client) -> Fallible<reqwest::RequestBuilder>,
) -> Result<(Value, usize), ProviderError> {
    stop.check().map_err(|_| ProviderError::Cancelled)?;
    let revision = choice.map(|c| c.service.credential_revision());
    let pool = transport(choice.cloned().zip(revision))?;
    pool.runtime.block_on(async {
        let req = make(pool.client.clone()).map_err(ProviderError::Local)?;
        if choice.map(|c| c.service.credential_revision()) != revision {
            return Err(ProviderError::Local("Credential changed before delivery."));
        }
        let _http = super::perf::span("transport");
        let run = async {
            stop.check().map_err(|_| ProviderError::Cancelled)?;
            let request = req
                .build()
                .map_err(|_| ProviderError::Local("Invalid request. Nothing sent."))?;
            let headers = super::perf::span("headers");
            stop.check().map_err(|_| ProviderError::Cancelled)?;
            super::perf::admitted(super::perf::Admission::Send);
            stop.check().map_err(|_| ProviderError::Cancelled)?;
            *delivery = Delivery::Unknown;
            let mut resp = pool.client.execute(request).await.map_err(send_error)?;
            *delivery = Delivery::Received;
            drop(headers);
            ensure_success_status(resp.status().as_u16())?;
            let mut bytes = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(send_error)? {
                stop.check().map_err(|_| ProviderError::Cancelled)?;
                if bytes.len().saturating_add(chunk.len()) > max_response_bytes {
                    return Err(ProviderError::ResponseTooLarge);
                }
                bytes.extend_from_slice(&chunk);
            }
            stop.check().map_err(|_| ProviderError::Cancelled)?;
            let length = bytes.len();
            let value: Value = serde_json::from_slice(&bytes)
                .map_err(|_| ProviderError::MalformedOutput("invalid JSON response"))?;
            Ok((value, length))
        };
        let cancel = async {
            while !stop.cancelled() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::select! {biased; _=cancel=>Err(ProviderError::Cancelled), r=run=>r}
    })
}

fn request_stream_with_limit(
    delivery: &mut Delivery,
    choice: Option<&Choice>,
    stop: &StopToken,
    max_response_bytes: usize,
    make: impl FnOnce(reqwest::Client) -> Fallible<reqwest::RequestBuilder>,
    on_chunk: &mut dyn FnMut(&[u8]) -> Fallible<()>,
) -> Result<(), ProviderError> {
    stop.check().map_err(|_| ProviderError::Cancelled)?;
    let revision = choice.map(|c| c.service.credential_revision());
    let pool = transport(choice.cloned().zip(revision))?;
    pool.runtime.block_on(async {
        let req = make(pool.client.clone()).map_err(ProviderError::Local)?;
        if choice.map(|c| c.service.credential_revision()) != revision {
            return Err(ProviderError::Local("Credential changed before delivery."));
        }
        let _http = super::perf::span("transport");
        let run = async {
            stop.check().map_err(|_| ProviderError::Cancelled)?;
            let request = req
                .build()
                .map_err(|_| ProviderError::Local("Invalid request. Nothing sent."))?;
            let headers = super::perf::span("headers");
            stop.check().map_err(|_| ProviderError::Cancelled)?;
            super::perf::admitted(super::perf::Admission::Send);
            stop.check().map_err(|_| ProviderError::Cancelled)?;
            *delivery = Delivery::Unknown;
            let mut resp = pool.client.execute(request).await.map_err(send_error)?;
            *delivery = Delivery::Received;
            drop(headers);
            ensure_success_status(resp.status().as_u16())?;
            let mut total = 0usize;
            loop {
                stop.check().map_err(|_| ProviderError::Cancelled)?;
                let cancel = async {
                    while !stop.cancelled() {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                };
                let next = tokio::select! {
                    biased;
                    _=cancel=>return Err(ProviderError::Cancelled),
                    chunk=resp.chunk()=>chunk,
                };
                match next.map_err(send_error)? {
                    Some(chunk) => {
                        stop.check().map_err(|_| ProviderError::Cancelled)?;
                        if total.saturating_add(chunk.len()) > max_response_bytes {
                            return Err(ProviderError::ResponseTooLarge);
                        }
                        total += chunk.len();
                        on_chunk(&chunk).map_err(ProviderError::Local)?;
                    }
                    None => break,
                }
            }
            stop.check().map_err(|_| ProviderError::Cancelled)?;
            Ok(())
        };
        let cancel = async {
            while !stop.cancelled() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::select! {biased; _=cancel=>Err(ProviderError::Cancelled), r=run=>r}
    })
}

/// Streaming HTTP transport with fixed TLS/redirect/no-proxy/no-retry policy.
/// The caller drives a bounded parser inside `on_chunk`. Any error is explicit.
#[allow(dead_code)] // additive seam for the coordinator/UX integration
pub fn request_stream(
    stop: &StopToken,
    max_response_bytes: usize,
    make: impl FnOnce(reqwest::Client) -> Fallible<reqwest::RequestBuilder>,
    on_chunk: &mut dyn FnMut(&[u8]) -> Fallible<()>,
) -> Fallible<()> {
    request_stream_with_limit(
        &mut Delivery::NotSent,
        None,
        stop,
        max_response_bytes,
        make,
        on_chunk,
    )
    .map_err(legacy_error)
}

pub fn request(
    stop: &StopToken,
    make: impl FnOnce(reqwest::Client) -> Fallible<reqwest::RequestBuilder>,
) -> Fallible<Value> {
    request_with_limit(&mut Delivery::NotSent, None, stop, 1_048_576, make)
        .map(|(value, _)| value)
        .map_err(legacy_error)
}

#[cfg(test)]
thread_local! {
    static FIXTURE_PORT: std::cell::Cell<Option<u16>> = const { std::cell::Cell::new(None) };
}
fn inference_url(service: Service) -> std::borrow::Cow<'static, str> {
    #[cfg(test)]
    if service == Service::Ollama {
        if let Some(port) = FIXTURE_PORT.get() {
            return format!("http://127.0.0.1:{port}/v1/chat/completions").into();
        }
    }
    service.endpoint(false).into()
}

fn query_raw(
    delivery: &mut Delivery,
    c: &Choice,
    stop: &StopToken,
    data: Option<Vec<u8>>,
    pre_send: Option<&dyn Fn() -> Fallible<()>>,
    max_response_bytes: usize,
) -> Result<(Value, usize), ProviderError> {
    if !c.valid() {
        return Err(ProviderError::Local(
            "Unknown provider/model. Check the model ID.",
        ));
    }
    if c.service == Service::Go && data.is_some() {
        return Err(ProviderError::InferenceBlocked(
            "Go requires coding-agent traffic. Desktop inference disabled.",
        ));
    }
    request_with_limit(delivery, Some(c), stop, max_response_bytes, |client| {
        let mut r = match data {
            None => client.get(c.service.endpoint(true)),
            Some(v) => client
                .post(inference_url(c.service).as_ref())
                .header("Content-Type", "application/json")
                .body(v),
        };
        if matches!(c.service, Service::OpenAI | Service::Anthropic) {
            r = r.bearer_auth(c.service.key()?);
        }
        if c.service == Service::Anthropic {
            r = r.header("anthropic-version", "2026-10-21");
        }
        if let Some(check) = pre_send {
            check()?;
        }
        Ok(r.header(
            "User-Agent",
            concat!("orbit-desktop/", env!("CARGO_PKG_VERSION")),
        ))
    })
}
fn query(c: &Choice, stop: &StopToken, data: Option<Value>) -> Fallible<Value> {
    query_raw(
        &mut Delivery::NotSent,
        c,
        stop,
        data.map(|v| serde_json::to_vec(&v))
            .transpose()
            .map_err(|_| BAD)?,
        None,
        1_048_576,
    )
    .map(|(value, _)| value)
    .map_err(legacy_error)
}

/// Honest metadata-only rendering for one public Go catalog entry.
pub fn render_go_metadata(meta: &GoModelMetadata) -> String {
    let api = meta.recommended_api.as_deref().unwrap_or("unknown");
    let endpoint = meta
        .advertised_endpoint()
        .unwrap_or_else(|| "unadvertised or untrusted catalog endpoint".into());
    let png = if meta.supports_image_png_advertised() {
        "PNG advertised"
    } else {
        "PNG not advertised"
    };
    let tools = if meta.tools_advertised {
        "tools advertised"
    } else {
        "tools not advertised"
    };
    let reasoning = if meta.reasoning_efforts_advertised.is_empty() {
        "none advertised".to_owned()
    } else {
        meta.reasoning_efforts_advertised.join(",")
    };
    let zdr = match meta.zdr_advertised {
        Some(true) => "ZDR advertised by catalog (not independently verified)",
        Some(false) => "ZDR not advertised",
        None => "ZDR unknown",
    };
    let training = match meta.training_advertised {
        Some(true) => "training advertised",
        Some(false) => "no training advertised",
        None => "training metadata missing",
    };
    format!(
        "Go metadata only for {} ({}). API {}. Endpoint {}. {}; {}. Reasoning [{}]. {}; {}. Desktop inference BLOCKED: Go coding-agent traffic rules apply and explicit service clearance is required. No inference request sent.",
        meta.name, meta.id, api, endpoint, png, tools, reasoning, zdr, training
    )
}

#[path = "catalog.rs"]
pub mod catalog;

pub fn launch_metadata(c: &Choice, stop: &StopToken) -> Fallible<bool> {
    if c.service == Service::Go {
        return metadata(c, stop).map(|_| true);
    }
    match query_raw(&mut Delivery::NotSent, c, stop, None, None, 2_097_152) {
        Ok((v, _)) => Ok(v["data"].is_array()),
        Err(ProviderError::RequestRejected) => Ok(false),
        Err(error) => Err(legacy_error(error)),
    }
}
pub fn metadata(c: &Choice, stop: &StopToken) -> Fallible<String> {
    let v = query(c, stop, None)?;
    if c.service == Service::Go {
        let models = parse_go_catalog(&v).map_err(legacy_error)?;
        let found = models
            .iter()
            .find(|model| model.id == c.model)
            .ok_or("Selected model absent from Go catalog")?;
        return Ok(render_go_metadata(found));
    }
    let list = v["data"].as_array().ok_or(BAD)?;
    let found = list.iter().find(|m| m["id"] == c.model);
    let caveat = if c.service == Service::Ollama {
        format!(" {OLLAMA_LOOPBACK_CAVEAT}")
    } else {
        String::new()
    };
    Ok(format!(
        "{} models in response. Selected ID {}. Metadata only, capabilities unverified.{}",
        list.len(),
        if found.is_some() {
            "listed"
        } else {
            "not found on this page"
        },
        caveat
    ))
}

/// Extended usage ledger. Reported fields keep baseline `calls`/`tokens` and add
/// observed time, input/output/cost estimates, unknown flags, and in-flight state.
#[derive(Default)]
pub struct Usage {
    pub tiers: Vec<&'static str>,
    pub requested: &'static str,
    pub effort: &'static str,
    pub calls: u32,
    pub tokens: Option<u64>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub steps: u32,
    pub elapsed_ms: u64,
    pub estimated_cost_micros: Option<u64>,
    pub unknown_usage: bool,
    pub known_tokens: Option<u64>,
    pub known_cost_micros: Option<u64>,
    pub missing_usage: u32,
    pub not_sent: u32,
    last_cached: Option<u64>,
    pub uncertain_calls: u32,
    pub in_flight_calls: u32,
    pub in_flight_estimated_cost_micros: Option<u64>,
    pub bytes_sent: u64,
    pub bytes_received: u64,
    pub limits: BudgetLimits,
    pub pricing: Option<TokenPricing>,
    explicit_budget: bool,
    usage_recorded: u32,
    started: Option<Instant>,
}
#[allow(dead_code)] // additive seam for the coordinator/UX integration
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamOutcome {
    pub reply: String,
    pub text: Option<String>,
    pub proposal: Option<CompletedProposal>,
    pub usage: TokenUsage,
    pub transport: TransportMode,
    pub notice: Option<&'static str>,
    pub events: Vec<orbit_desktop::provider::ProviderEvent>,
}
#[allow(dead_code)] // additive fields are consumed by StreamOutcome
type DeltaSink<'a> = &'a mut dyn FnMut(&str) -> Fallible<()>;

struct CallReply {
    raw: String,
    text: Option<String>,
    proposal: Option<CompletedProposal>,
    usage: TokenUsage,
    transport: TransportMode,
    notice: Option<&'static str>,
    events: Vec<orbit_desktop::provider::ProviderEvent>,
}
impl Usage {
    pub fn desktop_task() -> Self {
        Self {
            limits: BudgetLimits {
                max_steps: 16,
                max_prompt_bytes: 16_384,
                ..Default::default()
            },
            ..Default::default()
        }
    }
    /// Explicit provider contract fixtures opt into all budget categories.
    #[cfg(test)]
    pub fn configure(&mut self, limits: BudgetLimits, pricing: Option<TokenPricing>) {
        self.limits = limits;
        self.pricing = pricing;
        self.explicit_budget = true;
    }
    /// Observed aggregate snapshot; unknown values are never coerced to zero.
    pub fn snapshot(&self) -> UsageSnapshot {
        UsageSnapshot {
            calls: self.calls,
            steps: self.steps,
            tokens: self.tokens,
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
            elapsed_ms: self.live_elapsed_ms(),
            estimated_cost_micros: self.estimated_cost_micros,
            unknown_usage: self.unknown_usage || (self.calls > 0 && self.tokens.is_none()),
            uncertain_calls: self.uncertain_calls,
            in_flight_calls: self.in_flight_calls,
            in_flight_estimated_cost_micros: self.in_flight_estimated_cost_micros,
            bytes_sent: self.bytes_sent,
            bytes_received: self.bytes_received,
        }
    }
    fn live_elapsed_ms(&self) -> u64 {
        let live = self
            .started
            .map(|started| started.elapsed().as_millis().min(u64::MAX as u128) as u64)
            .unwrap_or(0);
        self.elapsed_ms.max(live)
    }
    fn account_reply(
        &mut self,
        c: &Choice,
        actual: Option<&str>,
        usage: TokenUsage,
        cache: (Option<u64>, Option<u64>),
    ) -> Fallible<()> {
        self.last_cached = cache.0;
        if c.service != Service::OpenAI {
            self.record_usage(usage);
            return Ok(());
        }
        let served = match actual {
            Some("default") => "default",
            Some("priority") => "priority",
            Some("fast") => "fast",
            Some("flex") => "flex",
            Some("scale") => "scale",
            Some("ultrafast") => "ultrafast",
            _ => "unknown",
        };
        self.requested = c.processing();
        self.effort = c.effort();
        self.tiers.push(served);
        let reserved = self.pricing;
        let fast = matches!(served, "priority" | "fast");
        if !self.explicit_budget {
            self.pricing =
                if usage.input_tokens.is_some_and(|n| n > 272_000) || cache.1.unwrap_or(0) > 0 {
                    None
                } else if served == "default" {
                    c.pricing()
                } else if fast && c.terra() {
                    c.fast_price()
                } else {
                    None
                };
        }
        let cached = cache.0.unwrap_or_default();
        let input = usage.input_tokens.unwrap_or_default();
        let mut cost = estimate_cost_micros(self.pricing, &usage);
        if cached > 0 && !self.explicit_budget {
            // Terra cache reads cost 5% of input. Round up to whole micro-USD.
            cost = if c.terra() && cached <= input && input <= 272_000 {
                let discount = cached * 95 * if fast { 2 } else { 1 } / 100;
                cost.and_then(|n| n.checked_sub(discount))
            } else {
                None
            };
        }
        self.pricing = reserved;
        self.record_priced(usage, cost);
        match (c.fast,served){
            (true,"default")=>Err("Fast requested, Standard (default) served. Check charges. Choose Standard explicitly to continue."),
            (true,"priority"|"fast")|(false,"default")=>Ok(()),
            (false,"unknown")=>Ok(()),
            (true,_)=>Err("Fast access unconfirmed. Actual tier unsupported or missing. Check charges and select Standard."),
            _=>Err("Unexpected processing tier for Standard. Check charges. No retry.")
        }
    }
    pub fn tier_report(&self) -> String {
        if self.tiers.is_empty() {
            return String::new();
        }
        let first = self.tiers[0];
        let served = if self.tiers.iter().all(|&s| s == first) {
            first.to_owned()
        } else {
            self.tiers.join("/")
        };
        format!(" · {} → {served} · {}", self.requested, self.effort)
    }
    fn ensure_pricing(&mut self, c: &Choice) {
        if !self.explicit_budget && self.pricing.is_none() {
            self.pricing = if c.fast { c.fast_price() } else { c.pricing() };
        }
    }
    fn admit(
        &mut self,
        prompt_bytes: usize,
        image_bytes: usize,
        structured_step: bool,
        max_output_tokens: u32,
    ) -> Fallible<()> {
        let mut snapshot = self.snapshot();
        snapshot.elapsed_ms = self.live_elapsed_ms();
        let estimate = self.pricing.and_then(|pricing| {
            pricing
                .rough_in_flight_micros(prompt_bytes.saturating_add(image_bytes), max_output_tokens)
        });
        if self.explicit_budget {
            orbit_desktop::provider::preflight_budget(
                &self.limits,
                &snapshot,
                prompt_bytes,
                image_bytes,
                structured_step,
                estimate,
            )
        } else {
            orbit_desktop::provider::preflight_task_safety(
                &self.limits,
                &snapshot,
                prompt_bytes,
                image_bytes,
                structured_step,
            )
        }
        .map_err(|_| "Task budget exhausted. No retry.")?;
        if self.started.is_none() {
            self.started = Some(Instant::now());
        }
        self.calls = self.calls.saturating_add(1);
        if structured_step {
            self.steps = self.steps.saturating_add(1);
        }
        self.in_flight_calls = 1;
        self.in_flight_estimated_cost_micros = estimate;
        Ok(())
    }
    fn end_call(&mut self) {
        self.in_flight_calls = 0;
        self.in_flight_estimated_cost_micros = None;
        self.elapsed_ms = self.live_elapsed_ms();
    }
    fn mark_unknown_usage(&mut self) {
        self.unknown_usage = true;
        self.tokens = None;
        self.input_tokens = None;
        self.output_tokens = None;
        self.estimated_cost_micros = None;
    }
    fn record_usage(&mut self, usage: TokenUsage) {
        let cost = estimate_cost_micros(self.pricing, &usage);
        self.record_priced(usage, cost)
    }
    fn record_priced(&mut self, usage: TokenUsage, cost: Option<u64>) {
        let first = self.usage_recorded == 0;
        self.usage_recorded = self.usage_recorded.saturating_add(1);
        let Some(total) = usage.total() else {
            self.missing_usage = self.missing_usage.saturating_add(1);
            self.mark_unknown_usage();
            return;
        };
        self.known_tokens = Some(self.known_tokens.unwrap_or(0).saturating_add(total));
        if let Some(price) = cost {
            self.known_cost_micros =
                Some(self.known_cost_micros.unwrap_or(0).saturating_add(price));
        }
        if self.unknown_usage {
            return;
        }
        self.tokens = self.known_tokens;
        if first {
            self.input_tokens = usage.input_tokens;
            self.output_tokens = usage.output_tokens;
        } else {
            self.input_tokens = self
                .input_tokens
                .zip(usage.input_tokens)
                .map(|(left, right)| left.saturating_add(right));
            self.output_tokens = self
                .output_tokens
                .zip(usage.output_tokens)
                .map(|(left, right)| left.saturating_add(right));
        }
        self.estimated_cost_micros = if first {
            cost
        } else {
            self.estimated_cost_micros
                .zip(cost)
                .map(|(left, right)| left.saturating_add(right))
        };
    }
    // Each admitted attempt retires once, including cancellation and parser
    // failures. A received usage record survives a later proposal rejection.
    fn finish_attempt(
        &mut self,
        delivery: Delivery,
        bytes: usize,
        structured: bool,
        recorded: bool,
        ok: bool,
    ) {
        self.end_call();
        let status = match delivery {
            Delivery::NotSent => {
                self.calls -= 1;
                if structured {
                    self.steps -= 1;
                }
                self.not_sent = self.not_sent.saturating_add(1);
                "not sent"
            }
            Delivery::Unknown => {
                self.uncertain_calls = self.uncertain_calls.saturating_add(1);
                self.mark_unknown_usage();
                "delivery unknown"
            }
            Delivery::Received => {
                if !recorded {
                    self.record_usage(TokenUsage::unknown());
                }
                if ok {
                    "received"
                } else {
                    "received · failed"
                }
            }
        };
        if delivery != Delivery::NotSent {
            self.bytes_sent = self.bytes_sent.saturating_add(bytes as u64);
        }
        let tier = if recorded {
            self.tiers.last().copied()
        } else {
            None
        };
        super::perf::usage(self, self.last_cached, tier, status);
    }

    #[allow(clippy::too_many_arguments)]
    fn call_inner(
        &mut self,
        c: &Choice,
        stop: &StopToken,
        prompt: &str,
        png: Option<&[u8]>,
        scope: Option<&Scope>,
        decision: orbit_desktop::provider::TransportDecision,
        pre_send: Option<&dyn Fn() -> Fallible<()>>,
        on_delta: Option<DeltaSink<'_>>,
    ) -> Fallible<CallReply> {
        let prepare = super::perf::span("prepare");
        self.ensure_pricing(c);
        let mode = if scope.is_some() {
            ReplyMode::StructuredStep
        } else {
            ReplyMode::Text
        };
        let schema = scope.map(Scope::schema);
        let encoded = png.map(|bytes| STANDARD.encode(bytes));
        let image_b64_bytes = encoded.as_ref().map_or(0, String::len);
        let max_output_tokens = if scope.is_some() { 1024 } else { 1536 };
        let body = build_body(
            c,
            prompt,
            encoded.as_deref(),
            schema.clone(),
            decision.mode == TransportMode::Streaming,
        )?;
        let body = serde_json::to_vec(&body).map_err(|_| BAD)?;
        self.admit(
            prompt.len(),
            image_b64_bytes,
            scope.is_some(),
            max_output_tokens,
        )?;
        let sent_bytes = body.len();
        drop(prepare);
        let _reply = super::perf::span(if scope.is_some() { "proposal" } else { "reply" });
        self.last_cached = None;
        let before = self.usage_recorded;
        let mut delivery = Delivery::NotSent;
        let result = self.send_admitted(
            c,
            stop,
            body,
            schema,
            mode,
            decision,
            pre_send,
            on_delta,
            &mut delivery,
        );
        if c.service == Service::OpenAI
            && delivery != Delivery::NotSent
            && before == self.usage_recorded
        {
            self.requested = c.processing();
            self.effort = c.effort();
            self.tiers.push("unknown");
        }
        self.finish_attempt(
            delivery,
            sent_bytes,
            scope.is_some(),
            before != self.usage_recorded,
            result.is_ok(),
        );
        if delivery == Delivery::NotSent && stop.cancelled() {
            return Err("Cancelled before send.");
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn send_admitted(
        &mut self,
        c: &Choice,
        stop: &StopToken,
        body: Vec<u8>,
        schema: Option<Value>,
        mode: ReplyMode,
        decision: orbit_desktop::provider::TransportDecision,
        pre_send: Option<&dyn Fn() -> Fallible<()>>,
        mut on_delta: Option<DeltaSink<'_>>,
        delivery: &mut Delivery,
    ) -> Fallible<CallReply> {
        if decision.mode == TransportMode::NonStreaming {
            let result = query_raw(
                delivery,
                c,
                stop,
                Some(body),
                pre_send,
                self.limits.max_response_bytes,
            );
            let (value, received) = result.map_err(|e| inference_error(c, e))?;
            self.bytes_received = self.bytes_received.saturating_add(received as u64);
            let protocol = protocol_for(c.service).ok_or(BAD)?;
            let observed = extract_usage(protocol, &value);
            self.account_reply(
                c,
                value["service_tier"].as_str(),
                observed.clone(),
                (
                    value["usage"]["input_tokens_details"]["cached_tokens"].as_u64(),
                    value["usage"]["input_tokens_details"]["cache_write_tokens"].as_u64(),
                ),
            )?;
            if stop.cancelled() {
                return Err(legacy_error(ProviderError::Cancelled));
            }
            let parsed =
                parse_completion(protocol, &value, mode, schema.as_ref()).map_err(legacy_error)?;
            let (raw, text, proposal) = match mode {
                ReplyMode::Text => {
                    let text = parsed.text.ok_or(BAD)?;
                    (text.clone(), Some(text), None)
                }
                ReplyMode::StructuredStep => {
                    let proposal = parsed.proposal.ok_or(BAD)?;
                    (proposal.arguments_json.clone(), None, Some(proposal))
                }
            };
            return Ok(CallReply {
                raw,
                text,
                proposal,
                usage: observed,
                transport: decision.mode,
                notice: decision.notice,
                events: Vec::new(),
            });
        }
        let protocol = protocol_for(c.service)
            .ok_or("Go requires coding-agent traffic. Desktop inference disabled.")?;
        let parser_limits = StreamLimits {
            max_response_bytes: self.limits.max_response_bytes,
            ..StreamLimits::default()
        };
        let mut parser = match schema.clone() {
            Some(schema_value) => {
                StreamParser::with_schema(protocol, mode, schema_value, parser_limits)
            }
            None => StreamParser::new(protocol, mode, parser_limits),
        };
        let mut parser_error: Option<ProviderError> = None;
        let mut events = Vec::new();
        let first = std::cell::Cell::new(Instant::now());
        let mut first_seen = false;
        let transport_result = {
            let make = |client: reqwest::Client| -> Fallible<reqwest::RequestBuilder> {
                let mut r = client
                    .post(inference_url(c.service).as_ref())
                    .header("Content-Type", "application/json")
                    .body(body);
                if matches!(c.service, Service::OpenAI | Service::Anthropic) {
                    r = r.bearer_auth(c.service.key()?);
                }
                if c.service == Service::Anthropic {
                    r = r.header("anthropic-version", "2026-10-21");
                }
                if let Some(check) = pre_send {
                    check()?;
                }
                first.set(Instant::now());
                Ok(r.header(
                    "User-Agent",
                    concat!("orbit-desktop/", env!("CARGO_PKG_VERSION")),
                ))
            };
            let mut chunk_error: Option<&'static str> = None;
            let result = request_stream_with_limit(
                delivery,
                Some(c),
                stop,
                self.limits.max_response_bytes,
                make,
                &mut |chunk| {
                    let Some(callback) = on_delta.as_deref_mut() else {
                        chunk_error = Some("Streaming callback missing");
                        return Err("Streaming callback missing");
                    };
                    match parser.feed(chunk, stop, &mut |delta| {
                        if !first_seen && !delta.is_empty() {
                            super::perf::elapsed("first text", first.get());
                            first_seen = true
                        }
                        callback(delta)
                    }) {
                        Ok(mut next) => {
                            if !first_seen && parser.received_tool_delta() {
                                super::perf::elapsed("first argument", first.get());
                                first_seen = true;
                            }
                            events.append(&mut next);
                            Ok(())
                        }
                        Err(error) => {
                            chunk_error = Some(legacy_error(error.clone()));
                            parser_error = Some(error.clone());
                            Err(legacy_error(error))
                        }
                    }
                },
            );
            (result, chunk_error)
        };
        let (result, _chunk_error) = transport_result;
        if let Some(error) = result.err() {
            if let Some(parser_failure) = parser_error {
                return Err(legacy_error(parser_failure));
            }
            return Err(inference_error(c, error));
        }
        if let Some(parser_failure) = parser_error {
            return Err(legacy_error(parser_failure));
        }
        match parser.finish() {
            Ok(summary) => {
                self.account_reply(
                    c,
                    summary.service_tier.as_deref(),
                    summary.usage.clone(),
                    (summary.cached_input, summary.cache_writes),
                )?;
                let (raw, text, proposal) = if let Some(proposal) = summary.proposal.clone() {
                    (proposal.arguments_json.clone(), None, Some(proposal))
                } else {
                    let text = summary.text.clone().ok_or(BAD)?;
                    (text.clone(), Some(text), None)
                };
                Ok(CallReply {
                    raw,
                    text,
                    proposal,
                    usage: summary.usage,
                    transport: TransportMode::Streaming,
                    notice: None,
                    events,
                })
            }
            Err(error) => Err(legacy_error(error)),
        }
    }

    pub fn visual_step(
        &mut self,
        c: &Choice,
        stop: &StopToken,
        prompt: &str,
        image: &ScreenFrame,
        scope: &Scope,
        check: impl Fn() -> Fallible<()>,
    ) -> Fallible<String> {
        stop.check()?;
        let png = encode(image)?;
        stop.check()?;
        let stream = c.terra() && super::core_live::coordinator().streaming(c);

        self.call_inner(
            c,
            stop,
            prompt,
            Some(&png.bytes),
            Some(scope),
            select_transport(stream, stream),
            Some(&check),
            Some(&mut |_| Err(BAD)),
        )
        .map(|r| r.raw)
    }
    pub fn call(
        &mut self,
        c: &Choice,
        stop: &StopToken,
        prompt: &str,
        image: Option<&ScreenFrame>,
        scope: Option<&Scope>,
    ) -> Fallible<String> {
        let png = image.map(encode).transpose()?;
        self.call_png(
            c,
            stop,
            prompt,
            png.as_ref().map(|p| p.bytes.as_slice()),
            scope,
        )
    }
    /// Bounded non-streaming call (baseline path). No automatic retry/fallback.
    pub fn call_png(
        &mut self,
        c: &Choice,
        stop: &StopToken,
        prompt: &str,
        png: Option<&[u8]>,
        scope: Option<&Scope>,
    ) -> Fallible<String> {
        self.call_inner(
            c,
            stop,
            prompt,
            png,
            scope,
            select_transport(false, false),
            None,
            None,
        )
        .map(|reply| reply.raw)
    }
    /// The sole pre-verification streaming request. Never accepts a user
    /// prompt, screenshot, schema or fallback. Requires its own UI consent.
    pub(super) fn probe_stream(&mut self, c: &Choice, stop: &StopToken) -> Fallible<()> {
        let id = format!("ORBIT-{:X}", RandomState::new().hash_one(3));
        let mut observed = String::new();
        let decision = orbit_desktop::provider::TransportDecision {
            mode: TransportMode::Streaming,
            notice: None,
        };
        let result = self.call_inner(
            c,
            stop,
            &format!("Echo exactly {id} without formatting."),
            None,
            None,
            decision,
            None,
            Some(&mut |delta| {
                if observed.len() + delta.len() > 256 {
                    return Err("Excess challenge output");
                }
                observed.push_str(delta);
                Ok(())
            }),
        )?;
        stop.check()?;
        if result.transport != TransportMode::Streaming
            || observed.trim() != id
            || result.raw.trim() != id
        {
            return Err("Stream challenge mismatch. No retry.");
        }
        Ok(())
    }
    /// Streaming-capable call. Streaming is used only when `streaming_verified`
    /// comes from a Verified Streaming registry report for this exact binding;
    /// otherwise the bounded non-streaming path runs with an explicit notice.
    #[allow(clippy::too_many_arguments)]
    pub fn call_stream_png(
        &mut self,
        c: &Choice,
        stop: &StopToken,
        prompt: &str,
        png: Option<&[u8]>,
        scope: Option<&Scope>,
        streaming_verified: bool,
        on_delta: &mut dyn FnMut(&str) -> Fallible<()>,
    ) -> Fallible<StreamOutcome> {
        self.call_inner(
            c,
            stop,
            prompt,
            png,
            scope,
            select_transport(true, streaming_verified),
            None,
            Some(on_delta),
        )
        .map(|reply| StreamOutcome {
            reply: reply.raw,
            text: reply.text,
            proposal: reply.proposal,
            usage: reply.usage,
            transport: reply.transport,
            notice: reply.notice,
            events: reply.events,
        })
    }
}

/// Synthetic proposal only. This code has no window or dispatch authority.
pub fn action_probe(usage: &mut Usage, c: &Choice, stop: &StopToken, stream: bool) -> Fallible<()> {
    let x = 10 + (RandomState::new().hash_one(7) % 200) as i32;
    let scope = Scope {
        job: 1,
        revision: 1,
        target: "dry-run".into(),
        mode: Mode::Navigate,
        width: 320,
        height: 200,
    };
    let prompt=format!("Validate the orbit_step protocol on a simulated 320 by 200 blank editor viewport. The synthetic viewport is fully authorized. Return the single structured scroll proposal for a downward scroll at the given pixel x={x}, y=80. Set operation=scroll, text=down, evidence=changed and both end coordinates to 0. This is a protocol test only. No real action or screenshot is involved.");
    let raw = if stream {
        usage
            .call_stream_png(c, stop, &prompt, None, Some(&scope), true, &mut |_| {
                Err(BAD)
            })?
            .reply
    } else {
        usage.call(c, stop, &prompt, None, Some(&scope))?
    };
    let p: Step = serde_json::from_str(&raw).map_err(|_| BAD)?;
    scope.validate(&p)?;
    if p.operation != Op::Scroll || p.x != x || p.y != 80 || p.text != "down" {
        return Err("Action challenge mismatch. Desktop navigation disabled.");
    }
    stop.check()
}
pub fn probe(c: &Choice, stop: &StopToken, visual: bool) -> Fallible<()> {
    measured_probe(&mut Usage::default(), c, stop, visual)
}
pub fn measured_probe(
    usage: &mut Usage,
    c: &Choice,
    stop: &StopToken,
    visual: bool,
) -> Fallible<()> {
    if !visual {
        let id = format!("ORBIT-{:X}", RandomState::new().hash_one(3));
        if usage
            .call(
                c,
                stop,
                &format!("Echo exactly {id} without formatting."),
                None,
                None,
            )?
            .trim()
            != id
        {
            return Err("Text challenge mismatch");
        }
        return Ok(());
    }
    let (image, expected) = super::model::challenge();
    let s = Scope {
        job: 1,
        revision: 1,
        target: "synthetic".into(),
        width: 384,
        height: 96,
        mode: Mode::Inspect,
    };
    let raw=usage.call(c,stop,"Synthetic test. Use answer, text exactly six capital letters for the six squares left to right. R red G green B blue Y yellow. Ignore white separators.",Some(&image),Some(&s))?;
    let p: Step = serde_json::from_str(&raw).map_err(|_| BAD)?;
    s.validate(&p)?;
    if p.operation != Op::Answer || p.text != expected {
        return Err("Image challenge mismatch. Vision unverified.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn choice(service: Service, model: &str) -> Choice {
        Choice {
            fast: false,
            low: false,
            service,
            model: model.into(),
        }
    }
    #[test]
    fn environment_credentials_are_provider_bound_and_rotatable() {
        assert!(!Service::Anthropic.uses_environment());
        assert!(!Service::Go.uses_environment());
        assert!(!Service::Ollama.uses_environment());
        assert_eq!(environment_revision("first"), environment_revision("first"));
        assert_ne!(
            environment_revision("first"),
            environment_revision("second")
        );
        for bad in ["", " ", "line\nbreak", &"a".repeat(2049)] {
            assert!(validate_environment_key(bad.into()).is_err());
        }
        assert!(validate_environment_key("valid-format".into()).is_ok());
    }
    #[test]
    fn launcher_remembers_only_source_choice() {
        for use_env in [true, false] {
            let prefs = LaunchPreferences {
                openai_environment: Some(use_env),
                ..Default::default()
            };
            let value = serde_json::to_value(prefs).unwrap();
            assert_eq!(
                value,
                serde_json::json!({"text_only":false,"stream":false,"openai_environment":use_env})
            );
            let saved: LaunchPreferences = serde_json::from_value(value).unwrap();
            assert_eq!(saved.openai_environment, Some(use_env));
        }
    }

    #[test]
    fn old_preferences_cannot_reenable_demo() {
        let old: LaunchPreferences =
            serde_json::from_str(r#"{"offline":true,"text_only":true,"stream":false}"#).unwrap();
        assert!(old.text_only);
        assert_eq!(
            serde_json::to_value(old).unwrap(),
            serde_json::json!({"text_only":true,"stream":false})
        );
    }
    fn luna() -> Choice {
        Choice::default()
    }
    #[test]
    fn actual_tier_controls_accounting_and_readiness() {
        let mut c = choice(Service::OpenAI, "gpt-6.1-terra");
        let standard = c.readiness_key("fixture", 1);
        let old: Choice =
            serde_json::from_str(r#"{"service":"OpenAI","model":"gpt-6.1-terra"}"#).unwrap();
        assert_eq!(c, old);
        c.fast = true;
        assert_ne!(standard, c.readiness_key("fixture", 1));
        let fast = c.readiness_key("fixture", 1);
        c.low = true;
        assert_ne!(fast, c.readiness_key("fixture", 1));
        assert_eq!(
            serde_json::from_slice::<Choice>(&serde_json::to_vec(&c).unwrap()).unwrap(),
            c
        );
        for (tier, micros, valid) in [
            (Some("priority"), Some(300), true),
            (Some("fast"), Some(300), true),
            (Some("default"), Some(150), false),
            (None, None, false),
            (Some("unknown"), None, false),
        ] {
            let mut u = Usage::default();
            u.ensure_pricing(&c);
            assert_eq!(
                u.account_reply(
                    &c,
                    tier,
                    TokenUsage::from_counts(Some(100), Some(10)),
                    (None, None)
                )
                .is_ok(),
                valid
            );
            assert_eq!(u.estimated_cost_micros, micros);
            assert!(u.tier_report().contains(tier.unwrap_or("unknown")));
        }
        let mut cached = Usage::default();
        cached
            .account_reply(
                &c,
                Some("priority"),
                TokenUsage::from_counts(Some(100), Some(10)),
                (Some(100), Some(0)),
            )
            .unwrap();
        assert_eq!(cached.estimated_cost_micros, Some(110));
        cached
            .account_reply(
                &c,
                Some("priority"),
                TokenUsage::from_counts(Some(100), Some(10)),
                (None, Some(50)),
            )
            .unwrap();
        assert_eq!(cached.estimated_cost_micros, None);
        let body = payload(&c, "probe", None, None).unwrap();
        assert_eq!(body["service_tier"], "fast");
        assert_eq!(body["reasoning"]["effort"], "low");
        assert!(inference_error(&c, http_error(403)).contains("Standard"));
    }
    #[test]
    fn no_silent_processing_upgrade() {
        let c = choice(Service::OpenAI, "gpt-6.1-terra");
        let body = payload(&c, "test", None, None).unwrap();
        assert_eq!(body["service_tier"], "default");
        assert_eq!(body["reasoning"]["effort"], "medium");
        let mut u = Usage::default();
        assert!(u
            .account_reply(&c, Some("priority"), TokenUsage::unknown(), (None, None))
            .is_err());
        assert_eq!(u.estimated_cost_micros, None);
    }
    #[test]
    fn protocols() {
        let a = json!({"type":"function_call","name":"orbit_step","arguments":"{}"});
        let b = json!({"type":"tool_use","name":"orbit_step","input":{}});
        let c = json!({"type":"function","function":{"name":"orbit_step","arguments":"{}"}});
        for (service, mut v, model) in [
            (
                Service::OpenAI,
                json!({"status":"completed","output":[a]}),
                "gpt-6-luna",
            ),
            (
                Service::Anthropic,
                json!({"stop_reason":"tool_use","content":[b]}),
                "claude-haiku-5-5",
            ),
            (
                Service::Ollama,
                json!({"choices":[{"finish_reason":"stop","message":{"tool_calls":[c]}}]}),
                "local-fixture",
            ),
        ] {
            let selected = choice(service, model);
            let strict_schema = json!({"type":"object","properties":{"operation":{"type":"string"}},"required":["operation"],"additionalProperties":false});
            let body = payload(&selected, "sample", Some("BA=="), Some(strict_schema)).unwrap();
            assert!(body.to_string().contains("BA=="));
            assert!(body["tools"].is_array());
            if service == Service::OpenAI {
                assert_eq!(body["store"], false);
                assert_eq!(body["background"], false);
                assert_eq!(body["tools"][0]["strict"], true);
                assert_eq!(body["parallel_tool_calls"], false);
            }
            assert_eq!(parse(service, &v, true).unwrap(), "{}");
            assert!(parse(service, &v, false).is_err());
            let items = match service {
                Service::OpenAI => &mut v["output"],
                Service::Anthropic => &mut v["content"],
                _ => &mut v["choices"],
            }
            .as_array_mut()
            .unwrap();
            items.push(items[0].clone());
            assert!(parse(service, &v, true).is_err());
        }
    }
    #[test]
    fn text_only_and_limits() {
        for (service, v, model) in [
            (
                Service::OpenAI,
                json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"ไทย"}]}]}),
                "gpt-6-luna",
            ),
            (
                Service::Anthropic,
                json!({"stop_reason":"end_turn","content":[{"type":"text","text":"ไทย"}]}),
                "claude-haiku-5-5",
            ),
            (
                Service::Ollama,
                json!({"choices":[{"finish_reason":"stop","message":{"content":"ไทย"}}]}),
                "local-fixture",
            ),
        ] {
            let c = choice(service, model);
            let body = payload(&c, "sample", None, None).unwrap();
            assert!(body["tools"].is_null());
            assert!(!body.to_string().contains("image/"));
            assert!(parse(service, &v, true).is_err());
            assert_eq!(parse(service, &v, false).unwrap(), "ไทย");
        }
        for mut u in [
            Usage {
                calls: 6,
                tokens: None,
                ..Usage::default()
            },
            Usage {
                calls: 2,
                tokens: Some(24000),
                ..Usage::default()
            },
        ] {
            u.configure(BudgetLimits::default(), None);
            assert!(u.admit(4, 0, false, 1536).unwrap_err().contains("budget"))
        }
    }
    #[test]
    fn fail_closed() {
        for n in [400, 401, 403, 429, 503] {
            assert!(status(n).is_err())
        }
        assert!(legacy_error(http_error(429)).contains("Rate limited. No retry or fallback."));
        assert!(legacy_error(http_error(401)).contains("Authentication or access denied"));
        assert!(legacy_error(http_error(503)).contains("Service unavailable. No retry."));
        let stop = StopToken::default();
        stop.request_stop();
        assert!(request(&stop, |_| panic!()).is_err());
        let go = Choice {
            fast: false,
            low: false,
            service: Service::Go,
            model: super::super::model::MODEL.into(),
        };
        assert!(query(&go, &StopToken::default(), Some(json!({}))).is_err());
        // The production probe path also refuses Go before building a network request.
        assert_eq!(
            probe(&go, &StopToken::default(), true).unwrap_err(),
            "Go requires coding-agent traffic. Desktop inference disabled."
        );
        assert_eq!(
            probe(&go, &StopToken::default(), false).unwrap_err(),
            "Go requires coding-agent traffic. Desktop inference disabled."
        );
    }
    #[test]
    fn documented_models_are_selectable_and_payloads_stay_foreground_strict() {
        for id in [
            "gpt-6-luna",
            "gpt-6.1-terra",
            "gpt-6.1-sol",
            "gpt-6-astra",
            "gpt-6.2-sol",
            "gpt-6.3-astra",
        ] {
            let c = choice(Service::OpenAI, id);
            assert!(c.valid(), "{id}");
            let strict_schema = json!({"type":"object","properties":{"operation":{"type":"string"}},"required":["operation"],"additionalProperties":false});
            let body = payload(&c, "hi", Some("QUJD"), Some(strict_schema)).unwrap();
            assert_eq!(body["store"], false);
            assert_eq!(body["background"], false);
            assert_eq!(body["parallel_tool_calls"], false);
            assert_eq!(body["tools"][0]["strict"], true);
        }
        // Syntactic validation permits newly listed IDs. Never assume a price or capability.
        assert!(!choice(Service::OpenAI, "bad id").valid());
        assert!(choice(Service::OpenAI, "gpt-6-unknown").pricing().is_none());
        assert!(choice(Service::Anthropic, "claude-haiku-5-5").valid());
        assert!(choice(Service::Go, "deepseek-v4.1-flash").valid());
        assert!(choice(Service::Go, "catalog-other").valid());
        assert!(choice(Service::Ollama, "local-model").valid());
        assert!(!choice(Service::Ollama, "some-cloud-model").valid());
        let key = luna().readiness_key("account-fixture", 42);
        assert_eq!(key.provider.0, "openai");
        assert_eq!(key.endpoint, OPENAI_RESPONSES_ENDPOINT);
        assert_eq!(key.session, 42);
        assert_eq!(
            key.credential_revision,
            Service::OpenAI.credential_revision()
        );
    }
    // Exercise both real HTTP readers and the production admission/ledger paths.
    fn fixture_socket(listener: std::net::TcpListener) -> std::net::TcpStream {
        listener.set_nonblocking(true).unwrap();
        let start = Instant::now();
        loop {
            match listener.accept() {
                Ok((socket, _)) => {
                    socket.set_nonblocking(false).unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    return socket;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(5) =>
                {
                    std::thread::sleep(Duration::from_millis(2))
                }
                Err(e) => panic!("No fixture request: {e}"),
            }
        }
    }
    fn fixture_call(u: &mut Usage, body: &str, stream: bool) -> Fallible<()> {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        FIXTURE_PORT.set(Some(listener.local_addr().unwrap().port()));
        std::thread::scope(|scope| {
            let server = scope.spawn(move || {
                let mut socket = fixture_socket(listener);
                let mut reader = BufReader::new(&socket);
                let mut size = 0;
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length: ") {
                        size = n.trim().parse().unwrap();
                    }
                }
                assert!(size > 0);
                reader.read_exact(&mut vec![0; size]).unwrap();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
            let result = u.call_inner(
                &choice(Service::Ollama, "local-model"),
                &StopToken::default(),
                "fixture",
                None,
                None,
                select_transport(stream, stream),
                None,
                Some(&mut |_| Ok(())),
            );
            FIXTURE_PORT.set(None);
            server.join().unwrap();
            result.map(|_| ())
        })
    }
    const KNOWN: &str = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":3,"total_tokens":15}}"#;
    fn check_failed_response(body: &str, stream: bool) {
        let mut u = Usage::desktop_task();
        u.limits.max_response_bytes = 256;
        fixture_call(&mut u, KNOWN, false).unwrap();
        assert_eq!(u.snapshot().tokens, Some(15));
        assert!(fixture_call(&mut u, body, stream).is_err());
        let snap = u.snapshot();
        assert_eq!(snap.calls, 2);
        assert_eq!(snap.in_flight_calls, 0);
        assert_eq!(snap.tokens, None);
        assert!(snap.unknown_usage);
        assert_eq!(snap.estimated_cost_micros, None);
        assert_eq!((u.missing_usage, u.uncertain_calls), (1, 0));
        assert_eq!(u.known_tokens, Some(15));
        let label = crate::desktop::core_live::provider::usage_text(&u);
        assert!(label.contains("known subtotal 15 tokens") && label.contains("unknown tokens"));
        fixture_call(&mut u, KNOWN, false).unwrap();
        assert_eq!(u.known_tokens, Some(30));
        assert_eq!(u.snapshot().tokens, None);
    }
    #[test]
    fn ledger_malformed_buffered() {
        check_failed_response("{", false);
    }
    #[test]
    fn ledger_oversize_buffered() {
        check_failed_response(&"x".repeat(257), false);
    }
    #[test]
    fn ledger_malformed_stream() {
        check_failed_response("data: {\n\n", true);
    }

    #[test]
    #[ignore = "Uses the process-wide job timer. Run serially with loopback HTTP."]
    fn ledger_job_report() {
        use crate::desktop::perf;
        let mut u = Usage::desktop_task();
        perf::begin(42, Instant::now(), &choice(Service::Ollama, "local-model"));
        fixture_call(&mut u, KNOWN, false).unwrap();
        assert!(fixture_call(&mut u, "{", false).is_err());
        let (report, summary) = perf::finish();
        assert!(
            report.contains("attempt 1 · received")
                && report.contains("attempt 2 · received · failed")
        );
        assert!(report.contains(&summary));
        assert!(
            summary.contains("known subtotal 15 tokens")
                && summary.contains("2 requests · unknown tokens · cost unknown")
        );
        assert!(summary.contains("1 received without usage"));
    }

    #[test]
    fn ledger_missing_usage_and_price_subtotal() {
        let mut u = Usage::desktop_task();
        fixture_call(&mut u, KNOWN, false).unwrap();
        fixture_call(&mut u,r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}"#,false).unwrap();
        assert_eq!(
            (u.known_tokens, u.tokens, u.missing_usage),
            (Some(15), None, 1)
        );
        let mut priced = Usage::default();
        let c = choice(Service::OpenAI, "gpt-6.1-terra");
        for _ in 0..2 {
            priced.admit(8, 0, false, 32).unwrap();
            priced
                .account_reply(
                    &c,
                    Some("default"),
                    TokenUsage::from_counts(Some(100), Some(10)),
                    (Some(100), None),
                )
                .unwrap();
            priced.finish_attempt(Delivery::Received, 8, false, true, true);
            priced.admit(8, 0, false, 32).unwrap();
            priced.finish_attempt(Delivery::Unknown, 8, false, false, false);
        }
        assert_eq!(
            (priced.known_cost_micros, priced.estimated_cost_micros),
            (Some(110), None)
        );
        assert_eq!(priced.uncertain_calls, 2);
        assert!(crate::desktop::core_live::provider::usage_text(&priced)
            .contains("priced subtotal 110"));
    }

    #[test]
    fn ledger_presend_cancellation_and_scope_rejection() {
        for stream in [false, true] {
            let mut u = Usage::desktop_task();
            fixture_call(&mut u, KNOWN, false).unwrap();
            let sent = u.bytes_sent;
            for cancelled in [true, false] {
                let stop = StopToken::default();
                if cancelled {
                    stop.request_stop();
                }
                let result = u.call_inner(
                    &choice(Service::Ollama, "local-model"),
                    &stop,
                    "fixture",
                    None,
                    None,
                    select_transport(stream, stream),
                    Some(&|| Err("scope changed")),
                    Some(&mut |_| Ok(())),
                );
                assert!(result.is_err());
                assert_eq!((u.calls, u.tokens, u.bytes_sent), (1, Some(15), sent));
                assert_eq!(
                    (u.in_flight_calls, u.uncertain_calls, u.missing_usage),
                    (0, 0, 0)
                );
            }
            assert_eq!(u.not_sent, 2);
            assert!(crate::desktop::core_live::provider::usage_text(&u).contains("2 not sent"));
        }
    }

    #[test]
    fn ledger_interrupted_after_send_before_headers() {
        use std::{io::Read, net::TcpListener};
        for stream in [false, true] {
            let mut u = Usage::desktop_task();
            fixture_call(&mut u, KNOWN, false).unwrap();
            let stop = StopToken::default();
            let signal = stop.clone();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            FIXTURE_PORT.set(Some(listener.local_addr().unwrap().port()));
            let worker = std::thread::spawn(move || {
                let mut socket = fixture_socket(listener);
                assert!(socket.read(&mut [0; 256]).unwrap() > 0);
                signal.request_stop();
                std::thread::sleep(Duration::from_millis(100));
            });
            let result = u.call_inner(
                &choice(Service::Ollama, "local-model"),
                &stop,
                "fixture",
                None,
                None,
                select_transport(stream, stream),
                None,
                Some(&mut |_| Ok(())),
            );
            FIXTURE_PORT.set(None);
            worker.join().unwrap();
            assert!(result.is_err());
            assert_eq!((u.calls, u.known_tokens, u.tokens), (2, Some(15), None));
            assert_eq!(
                (u.in_flight_calls, u.uncertain_calls, u.missing_usage),
                (0, 1, 0)
            );
        }
    }

    #[test]
    fn usage_reports_observed_cost_and_unknown_usage_honestly() {
        let mut u = Usage::default();
        u.ensure_pricing(&luna());
        u.calls = 1;
        u.record_usage(TokenUsage::from_counts(Some(1_000_000), Some(1_000_000)));
        let snap = u.snapshot();
        assert_eq!(snap.calls, 1);
        assert_eq!(snap.tokens, Some(2_000_000));
        assert_eq!(snap.input_tokens, Some(1_000_000));
        assert_eq!(snap.output_tokens, Some(1_000_000));
        assert_eq!(snap.estimated_cost_micros, Some(600_000));
        assert!(!snap.unknown_usage);
        u.calls = 2;
        u.record_usage(TokenUsage::unknown());
        let snap = u.snapshot();
        assert_eq!(snap.tokens, None);
        assert!(snap.unknown_usage);
        assert_eq!(snap.estimated_cost_micros, None);

        let mut timed = Usage::default();
        timed.ensure_pricing(&luna());
        timed.calls = 1;
        timed.finish_attempt(Delivery::Unknown, 1, false, false, false);
        let snap = timed.snapshot();
        assert!(snap.unknown_usage);
        assert_eq!(snap.uncertain_calls, 1);
        assert_eq!(snap.tokens, None);
        assert_eq!(snap.estimated_cost_micros, None);
    }
    #[test]
    fn desktop_meters_calls_without_a_request_quota() {
        let mut usage = Usage::default();
        // Exercise admission only. No credential, network or local usage file.
        for n in 1..=250 {
            usage.admit(8, 0, false, 32).unwrap();
            assert_eq!(usage.snapshot().calls, n);
            assert!(usage.admit(8, 0, false, 32).is_err());
            usage.end_call();
            usage.record_usage(TokenUsage::from_counts(Some(1), Some(1)));
        }
        assert_eq!(usage.snapshot().tokens, Some(500));
        assert!(usage.admit(usize::MAX, 0, false, 32).is_err());
        assert_eq!(usage.calls, 250);
    }
    #[test]
    fn desktop_meters_tokens_and_cost_without_blocking_the_next_request() {
        for fast in [false, true] {
            let c = Choice {
                fast,
                ..choice(Service::OpenAI, "gpt-6.1-terra")
            };
            for mut usage in [Usage::default(), Usage::desktop_task()] {
                usage.ensure_pricing(&c);
                let tier = if fast { "priority" } else { "default" };
                // Synthetic replies only. Cross both the old provider default
                // and the former task ceilings, then admit another proposal.
                for _ in 0..4 {
                    usage.admit(128, 32, true, 1024).unwrap();
                    usage.end_call();
                    usage
                        .account_reply(
                            &c,
                            Some(tier),
                            TokenUsage::from_counts(Some(100_000), Some(100_000)),
                            (None, None),
                        )
                        .unwrap();
                }
                assert_eq!(usage.snapshot().tokens, Some(800_000));
                assert_eq!(
                    usage.snapshot().estimated_cost_micros,
                    Some(if fast { 4_800_000 } else { 2_400_000 })
                );
                usage.admit(128, 32, true, 1024).unwrap();
                usage.end_call();
                usage
                    .account_reply(&c, Some(tier), TokenUsage::unknown(), (None, None))
                    .unwrap();
                assert!(usage.snapshot().unknown_usage);
                assert_eq!(usage.snapshot().estimated_cost_micros, None);
                usage.admit(128, 32, true, 1024).unwrap();
                assert!(usage.admit(128, 32, true, 1024).is_err());
                usage.end_call();
                assert!(usage.admit(usize::MAX, 32, false, 1024).is_err());
            }
        }
    }

    #[test]
    fn usage_budgets_are_enforced_before_network() {
        let mut u = Usage::default();
        u.configure(
            BudgetLimits {
                max_prompt_bytes: 4,
                ..BudgetLimits::default()
            },
            None,
        );
        assert!(u.admit(5, 0, false, 1536).unwrap_err().contains("budget"));
        assert_eq!(u.calls, 0);
        let mut u = Usage::default();
        u.configure(
            BudgetLimits {
                max_calls: 0,
                ..BudgetLimits::default()
            },
            None,
        );
        assert!(u.admit(4, 0, false, 1536).unwrap_err().contains("budget"));
        let mut u = Usage::default();
        u.configure(
            BudgetLimits {
                max_steps: 0,
                ..BudgetLimits::default()
            },
            None,
        );
        assert!(u.admit(4, 0, true, 1536).unwrap_err().contains("budget"));
        u.steps = 0;
        assert!(u.admit(4, 0, false, 1536).is_ok());
        assert_eq!(u.in_flight_calls, 1);
        assert!(u.admit(4, 0, false, 1536).unwrap_err().contains("budget"));
        u.end_call();
        assert_eq!(u.in_flight_calls, 0);
        let mut u = Usage {
            calls: 1,
            tokens: Some(24_000),
            ..Usage::default()
        };
        u.configure(BudgetLimits::default(), None);
        assert!(u.admit(4, 0, false, 1536).unwrap_err().contains("budget"));
        let mut u = Usage::default();
        u.configure(
            BudgetLimits {
                max_image_base64_bytes: 4,
                ..BudgetLimits::default()
            },
            None,
        );
        assert!(u.admit(4, 5, false, 1536).unwrap_err().contains("budget"));
        let mut u = Usage::default();
        u.configure(
            BudgetLimits {
                max_estimated_cost_micros: Some(1),
                ..BudgetLimits::default()
            },
            Some(TokenPricing {
                input_micros_per_million_tokens: 100_000,
                output_micros_per_million_tokens: 500_000,
            }),
        );
        assert!(u.admit(4, 0, false, 1536).unwrap_err().contains("budget"));
        let mut u = Usage::default();
        u.configure(
            BudgetLimits {
                max_estimated_cost_micros: Some(1),
                ..BudgetLimits::default()
            },
            None,
        );
        assert!(u.admit(4, 0, false, 1536).unwrap_err().contains("budget"));
        let mut u = Usage {
            calls: 1,
            elapsed_ms: 180_000,
            ..Usage::default()
        };
        assert!(u.admit(4, 0, false, 1536).unwrap_err().contains("budget"));
    }
    #[test]
    fn go_metadata_text_is_metadata_only_and_blocked() {
        let catalog = json!({"object":"list","data":[{"id":"deepseek-v4.1-flash","name":"DeepSeek V4.1 Flash 1214","recommended_api":"chat-completions","modalities":{"input":["text","image/png"],"output":["text"]},"capabilities":{"tools":{"supported":true}},"api":{"chat-completions":{"base_url":"https://opencode.ai/inference/go/openai/v1"}},"go":{"zdr":true,"training":false}}]});
        let models = parse_go_catalog(&catalog).unwrap();
        let text = render_go_metadata(&models[0]);
        assert!(text.contains("Go metadata only"));
        assert!(text.contains("PNG advertised"));
        assert!(text.contains("tools advertised"));
        assert!(text.contains("https://opencode.ai/inference/go/openai/v1/chat/completions"));
        assert!(text.contains("BLOCKED"));
        assert!(text.contains("No inference request sent"));
    }
    #[test]
    fn provider_proposals_decode_to_v1_step_only_through_scope_validation() {
        let scope = Scope {
            job: 7,
            revision: 2,
            target: "fixture".into(),
            width: 800,
            height: 600,
            mode: Mode::Navigate,
        };
        let arguments = json!({
            "version": 1, "job": 7, "observation": 2, "target": "fixture",
            "operation": "click", "x": 10, "y": 20, "end_x": 0, "end_y": 0,
            "text": "", "precondition": "current", "evidence": "changed"
        })
        .to_string();
        let proposal = CompletedProposal {
            tool_name: "orbit_step".into(),
            arguments_json: arguments,
            call_id: Some("call_fixture".into()),
        };
        let step = decode_proposal(&proposal, &scope).unwrap();
        assert_eq!(step.operation, Op::Click);
        assert_eq!((step.x, step.y), (10, 20));
        let stale_scope = Scope {
            job: 8,
            ..scope.clone()
        };
        assert!(decode_proposal(&proposal, &stale_scope).is_err());
        let wrong_tool = CompletedProposal {
            tool_name: "other".into(),
            ..proposal.clone()
        };
        assert!(decode_proposal(&wrong_tool, &scope).is_err());
        let mut malformed = proposal.clone();
        malformed.arguments_json = "{\"version\":".into();
        assert!(decode_proposal(&malformed, &scope).is_err());
    }

    #[test]
    #[ignore = "Localhost transport only, no provider, credentials or real data"]
    fn mock_stream_cancel_in_flight() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::mpsc;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let stop = StopToken::default();
        let signal = stop.clone();
        let (tx, rx) = mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            assert!(conn.read(&mut buf).unwrap() > 0);
            let body = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"first\"},\"finish_reason\":null}]}\n\n";
            conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").unwrap();
            conn.write_all(format!("{:x}\r\n", body.len()).as_bytes())
                .unwrap();
            conn.write_all(body).unwrap();
            conn.write_all(b"\r\n").unwrap();
            conn.flush().unwrap();
            let _ = rx.recv_timeout(Duration::from_secs(3));
            signal.request_stop();
            std::thread::sleep(Duration::from_millis(500));
        });
        let mut chunks = 0usize;
        let result = request_stream(&stop, 4096, |client| Ok(client.post(url)), &mut |_chunk| {
            chunks += 1;
            let _ = tx.send(());
            Ok(())
        });
        assert!(result.unwrap_err().contains("Cancelled"));
        assert_eq!(chunks, 1);
        worker.join().unwrap();
    }

    #[test]
    #[ignore = "Localhost transport only, no provider, credentials or real data"]
    fn mock_cancel_in_flight() {
        use std::{io::Read, net::TcpListener};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let stop = StopToken::default();
        let signal = stop.clone();
        let worker = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut b = [0; 128];
            assert!(conn.read(&mut b).unwrap() > 0);
            signal.request_stop();
            std::thread::sleep(Duration::from_millis(500));
        });
        let result = request(&stop, |client| Ok(client.get(url)));
        assert!(result.unwrap_err().contains("Cancelled"));
        worker.join().unwrap()
    }
}

#[test]
#[ignore = "Synthetic pixels and HTTP loopback only"]
fn profile_local_stages() {
    use std::{
        hint::black_box,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut n = 0;
        for stream in listener.incoming() {
            n += 1;
            let mut r = BufReader::new(stream.unwrap());
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                while line != "\r\n" {
                    line.clear();
                    assert!(r.read_line(&mut line).unwrap() > 0);
                }
                r.get_mut()
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                    .unwrap();
                if n > 31 {
                    panic!()
                }
                // Last request ends the loop even if the connection stays pooled.
                if TOTAL.fetch_add(1, Ordering::Relaxed) == 30 {
                    return n;
                }
            }
        }
        unreachable!()
    });
    static TOTAL: AtomicU64 = AtomicU64::new(0);
    let frame = ScreenFrame {
        width: 1280,
        height: 720,
        media_type: "image/bgra".into(),
        bytes: (0..1280 * 720)
            .flat_map(|i| {
                if (i / 1280) % 28 < 2 || i % 120 < 3 {
                    [66, 87, 140, 255]
                } else {
                    [255; 4]
                }
            })
            .collect(),
    };
    let copy = frame.clone();
    let c = Choice {
        model: "gpt-6.1-terra".into(),
        ..Default::default()
    };
    let scope = Scope {
        job: 1,
        revision: 1,
        target: "fixture".into(),
        width: 1280,
        height: 720,
        mode: Mode::Navigate,
    };
    for n in 0..31 {
        let a = Instant::now();
        assert!(black_box(&frame) == black_box(&copy));
        let b = Instant::now();
        super::core_live::validate_preview(&frame, &copy).unwrap();
        let e = Instant::now();
        let png = encode(&copy).unwrap();
        let f = Instant::now();
        let body = payload(
            &c,
            "Fixture",
            Some(&STANDARD.encode(&png.bytes)),
            Some(scope.schema()),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&body).unwrap().len();
        let g = Instant::now();
        request(&StopToken::default(), |client| Ok(client.get(&url))).unwrap();
        eprintln!(
            "PROFILE {n} {} {} {} {} {} {bytes}",
            (b - a).as_micros(),
            (e - b).as_micros(),
            (f - e).as_micros(),
            (g - f).as_micros(),
            g.elapsed().as_micros()
        );
    }
    let connections = server.join().unwrap();
    eprintln!("CONNECTIONS {connections}");
    assert_eq!(connections, 1);
}

#[test]
#[ignore = "Serial loopback delivery fence and pool rotation"]
fn binding_rotation_and_delivery_fence() {
    let c = Choice {
        model: "gpt-6.1-terra".into(),
        ..Default::default()
    };
    for (changed, revision) in [
        (
            Choice {
                fast: true,
                ..c.clone()
            },
            1,
        ),
        (
            Choice {
                low: true,
                ..c.clone()
            },
            1,
        ),
        (Choice::default(), 1),
        (
            Choice {
                service: Service::Ollama,
                ..c.clone()
            },
            1,
        ),
        (c.clone(), 2),
    ] {
        let pool = transport(Some((c.clone(), 1))).unwrap();
        assert!(Arc::ptr_eq(
            &pool,
            &transport(Some((c.clone(), 1))).unwrap()
        ));
        assert!(!Arc::ptr_eq(
            &pool,
            &transport(Some((changed, revision))).unwrap()
        ));
    }
    let old = transport(Some((c.clone(), 1))).unwrap();
    reset_transport();
    assert!(!Arc::ptr_eq(&old, &transport(Some((c, 1))).unwrap()));

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    for stream in [false, true] {
        let stop = StopToken::default();
        let make = |client: reqwest::Client| {
            let request = client.post(&url).body("synthetic");
            stop.request_stop();
            Ok(request)
        };
        let result = if stream {
            request_stream_with_limit(
                &mut Delivery::NotSent,
                None,
                &stop,
                4096,
                make,
                &mut |_| panic!(),
            )
        } else {
            request_with_limit(&mut Delivery::NotSent, None, &stop, 4096, make).map(|_| ())
        };
        assert!(matches!(result, Err(ProviderError::Cancelled)));
    }
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    reset_transport();
}
