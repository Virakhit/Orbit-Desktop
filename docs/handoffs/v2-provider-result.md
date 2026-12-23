# v2 provider lane result — DeepSeek 1

## Scope and provenance

- Worktree: `C:\Users\verak\Desktop\orbit-v2-d1-provider` (sibling worktree), local branch `orbit/v2-d1-provider`.
- Assigned common base: `a3e2201521d4ae8c7c6306e5f600ad5cc9e3e753` (`Define Orbit Desktop v2 Skydive-inspired live collaboration requirements`); implementation baseline `f4e37f1122369abc03e4154d1392888388142435`.
- I read `docs/handoffs/v2-core-contract.md` from the shared Git object `orbit/v2-c1-core` (`git show orbit/v2-c1-core:docs/handoffs/v2-core-contract.md`); I did not copy or depend on files absent from this branch.
- No edits to `REQUIREMENTS.md`, existing acceptance/ledger/docs, `Cargo.toml`, `Cargo.lock`, `lib.rs`, `main.rs`, `desktop/mod.rs`, UI, session, worker, voice, native, or any other lane's file. No push, merge, installer, account, key, or paid API use.
- All tests below are offline/mock or isolated loopback only. No real provider endpoint was called for inference. During audit I fetched public vendor documentation pages (OpenAI, Anthropic-linked/OpenCode/Ollama docs) and the unauthenticated public Go catalog (`https://opencode.ai/inference/go/v1/models`) for metadata-shape review; no credential, prompt, image or inference request was sent.

## Files changed

| File | Change |
|---|---|
| `src/provider.rs` | +3 lines only: `mod live; pub use live::*;` |
| `src/provider/live.rs` | New provider-specific additive module (wire planning/parsing, bounded streaming parser, capability registry, budgets, Go catalog metadata, delivery stamp, synthetic challenge, session helper). |
| `src/desktop/services.rs` | Hardened adapters/transport/usage integration; preserved baseline public functions and Display strings via a legacy error mapper; added additive seams below. |
| `tests/provider_v2_contract.rs` | New offline provider v2 contract suite (19 tests). |
| `docs/handoffs/v2-provider-result.md` | This handoff. |
| `src/desktop/model.rs` | Intentionally unchanged. The baseline `#[cfg(test)]` `Go` legacy probe and its `#[ignore]` billable test remain isolated; `Planner` still uses `Usage::call_png`/new fields compatibly. |

## Audit summary of baseline and gaps closed

Baseline `Choice`/`Service` had fixed endpoints, a four-model OpenAI allowlist, key storage via Windows Credential Manager, hard-coded budgets (6 calls, 24,000 reported tokens, 8,192 prompt bytes, 5,000,000 base64 image bytes, 1 MiB response), and non-streaming `payload`/`parse`/`query`/`request`. Go inference was refused in `query` and production probe; the legacy Go probe lived only under `#[cfg(test)]` with `#[ignore]`. Baseline `Usage` exposed only `calls`/`tokens`; there was no time/step/cost budget, no capability binding registry, no streaming parser, no per-request foreground/background field, and no per-model Go catalog breakdown.

Implemented now:

- **OpenAI Responses (PRV-002/PRV-007/PRV-008/PER-011):** fixed `https://api.openai.com/v1/responses`; documented selectable IDs `gpt-6-luna`, `gpt-6.1-terra`, `gpt-6.1-sol`, `gpt-6-astra`, `gpt-6.2-sol`, `gpt-6.3-astra`; per-model documented reasoning-effort profile and price estimate; explicit `store:false`, `background:false`, `stream` flag, and `reasoning:{effort}`; inline `input_image` data URL only (never `/v1/files` or `file_id`); structured `orbit_step` tool with `strict:true`, `parallel_tool_calls:false`, `tool_choice:"required"`; `strict_tool_schema_ready` rejects non-strict caller schemas locally before egress; separate text and structured reply parsing; no partial/schema-invalid JSON accepted. `store:false` is **not** Zero Data Retention; raw payloads are ephemeral in memory only and no raw content is logged.
- **Anthropic Messages (PRV-004):** fixed `https://api.anthropic.com/v1/messages`; exact model ID pattern retained; image base64 block before text; `input_schema`; `tool_choice` with `disable_parallel_tool_use:true`; strict single-block/single-stop-reason parser and SSE text/`input_json_delta` parser.
- **Ollama local OpenAI-compatible adapter (PRV-004):** fixed `http://127.0.0.1:11434/v1/chat/completions`; no key; text/image content parts; tools without unsupported `tool_choice`; streaming sets `stream_options.include_usage`; cloud-named model IDs refused as a heuristic only. Loopback does **not** prove runtime ownership or non-forwarding; `OLLAMA_LOOPBACK_CAVEAT` is included in metadata and must be shown/understood by the user.
- **OpenCode Go (PRV-003):** public catalog `https://opencode.ai/inference/go/v1/models` parsed per model (`id`, name, `recommended_api`, trusted official base URL, exact advertised endpoint for chat-completions/responses/messages, advertised modalities/tools/reasoning, catalog-advertised `go.training`/`go.zdr`/monthly usage). Metadata is rendered honestly as metadata-only and **desktop inference is always blocked** (`ProviderKind::OpenCodeGo.inference_policy()` / `plan_completion` / `query` data / production `probe`), because Go's published rules describe coding-agent traffic and general desktop use requires explicit service clearance. Catalog ZDR/training values are labelled advertisements, not independent verification. The existing ignored legacy `approved_go_probe` was left untouched and unrun.
- **Streaming/cancellation (UX-003, PRV-011, QAL portions):** incremental bounded SSE parser for Responses, Anthropic Messages and Chat Completions; text deltas delivered immediately through `DeltaCallback`; tool argument fragments accumulated; exactly one completed, JSON+optional-schema validated proposal emitted only on terminal success; no proposal after refusal/incomplete/error/cancel/callback rejection/malformed/duplicate/missing/oversized output. `drive_stream` checks stop before pulling each chunk, before feeding, and before SSE dispatch. `request_stream` uses fixed endpoints, no proxy, no redirects, no automatic retry, 35 s request timeout and cancellation polling. For a binding whose `Streaming` capability is not `Verified`, `select_transport`/`CapabilityRegistry::transport_for` select bounded non-streaming with `STREAMING_UNVERIFIED_NOTICE`; it never switches model/provider.
- **Capability registry (PRV-001/005/007):** `CapabilityRegistry` binds `Metadata`, `Text`, `Vision`, `StructuredStep`, `Streaming`, and keeps `AudioInput`, `AudioOutput`, `VideoInput` unknown by default; `ServicePurpose` separates task model from ASR/TTS purposes owned by the voice lane. Keys include provider, model, endpoint, non-secret account label, credential revision, session and purpose. Changing endpoint/account/credential replaces old slot readiness; provider/model/purpose are separate slots; session reports are separate and `invalidate_session` removes them. Missing/conflicting reports are `Unverified`; `gate_completion` refuses image-bearing requests unless `Vision` is `Verified`, structured requests unless `StructuredStep` is `Verified`, and text requests unless `Text` is `Verified`.
- **Usage/budgets (PRV-009/010/011, QAL-006/008):** `Usage` keeps baseline public `calls`/`tokens` and adds observed input/output tokens, steps, elapsed ms, estimated cost in micro-units, `unknown_usage`, `uncertain_calls`, in-flight call count and separate in-flight estimate, bytes sent/received, configurable `BudgetLimits` and pricing. `preflight_budget` enforces calls/steps/prompt bytes/image bytes/known tokens/elapsed/estimated cost/in-flight before the next request; an unknown settled cost fails closed when a cost cap is configured. No automatic retry, credit purchase, or overage code exists. `Service::credential_revision` increments on successful Credential Manager store/replace/delete; `Choice::readiness_key(account, session)` uses it.
- **Transport/auth hardening (PRV-006/011, PER-011):** preserved Windows Credential Manager calls and zeroization; errors are static categories and never include keys, prompts, PNG bytes, or response bodies; clients set `.no_proxy()`, `.redirect(Policy::none())`, `.retry(never())`, `.timeout(35s)`; default native TLS remains enabled; only fixed service endpoints are used. `Accepted`/`Completed` does not imply provider retention is zero.
- **Proposal boundary (ACT-001/002):** provider never executes anything and never calls OS input. `desktop::services::decode_proposal(&CompletedProposal, &Scope)` decodes into existing v1 `Step` and applies existing `Scope::validate`; the coordinator must still do current stamp/target/policy/approval checks.

## Exact additive API contributed (all reachable as `orbit_desktop::provider::*` unless noted)

```rust
// Existing provider API is unchanged. New exports from src/provider/live.rs:
pub enum ProviderKind { OpenAi, Anthropic, Ollama, OpenCodeGo }
pub enum InferencePolicy { AvailableWithConsent, MetadataOnlyBlocked(&'static str) }
pub enum ApiProtocol { OpenAiResponses, AnthropicMessages, OpenAiChatCompletions }
pub enum ReasoningEffort { None, Minimal, Low, Medium, High, XHigh, Max }
pub struct TokenPricing { pub input_micros_per_million_tokens: u64, pub output_micros_per_million_tokens: u64 }
pub struct DocumentedModel { pub id, name, provider, protocol, endpoint, input_modalities, output_modalities, documented_tools, documented_streaming, reasoning_efforts, default_reasoning_effort, standard_input_micros_per_million_tokens, standard_output_micros_per_million_tokens, price_note, source }
pub static DOCUMENTED_OPENAI_MODELS: [DocumentedModel; 6];
pub const OPENAI_MODEL_IDS: [&str; 6];
pub fn documented_openai_model(id: &str) -> Option<&'static DocumentedModel>;
pub fn openai_offering(provider: ProviderId) -> ProviderOffering; // capabilities remain Unverified

pub struct CompletionOptions { pub reasoning: Option<ReasoningEffort>, pub stream: bool, pub tool_schema: Option<serde_json::Value>, pub max_output_tokens: u32, pub instructions: Option<String> }
impl CompletionOptions { pub fn text() -> Self; }
pub struct PlannedRequest { pub provider, protocol, endpoint, body, stream_requested, includes_image, includes_tool }
pub fn plan_completion(provider: ProviderKind, model: &str, prompt: &str, image_png_base64: Option<&str>, options: &CompletionOptions) -> Result<PlannedRequest, ProviderError>;
pub fn strict_tool_schema_ready(schema: &serde_json::Value) -> bool; // strict OpenAI object schema check

pub enum ReplyMode { Text, StructuredStep }
pub struct CompletedProposal { pub tool_name: String, pub arguments_json: String, pub call_id: Option<String> }
pub struct ParsedCompletion { pub text: Option<String>, pub proposal: Option<CompletedProposal>, pub usage: TokenUsage }
pub fn parse_completion(protocol: ApiProtocol, body: &serde_json::Value, mode: ReplyMode, schema: Option<&serde_json::Value>) -> Result<ParsedCompletion, ProviderError>;
pub fn extract_usage(protocol: ApiProtocol, body: &serde_json::Value) -> TokenUsage;
pub enum ProviderError { InvalidRequest(&'static str), UnknownModel, ReasoningUnsupported, InferenceBlocked(&'static str), CapabilityUnverified(ProviderFeature), BudgetExhausted(BudgetKind), Local(&'static str), AuthenticationRejected, RateLimited, RequestRejected, ServiceUnavailable, ResponseTooLarge, MalformedOutput(&'static str), ProviderFailed, Refused, Incomplete, Timeout, DeliveryUnknown, Cancelled, DeltaRejected(&'static str) }
impl ProviderError { pub fn code(&self) -> &'static str; }

// Events and incremental parser
pub type DeltaCallback<'a> = &'a mut dyn FnMut(&str) -> Result<(), &'static str>; // matches binary Fallible<()>
pub enum ProviderEvent { TextDelta(String), CompletedProposal(CompletedProposal), Capability(FeatureReport), Usage(TokenUsage) }
pub enum FinishReason { EndTurn, ToolCall }
pub struct StreamSummary { pub text: Option<String>, pub proposal: Option<CompletedProposal>, pub usage: TokenUsage, pub finish: FinishReason }
pub struct StreamLimits { pub max_sse_line_bytes, max_event_bytes, max_text_bytes, max_tool_arguments_bytes, max_response_bytes, max_events }
impl StreamParser {
  pub fn new(protocol: ApiProtocol, mode: ReplyMode, limits: StreamLimits) -> Self;
  pub fn with_schema(protocol: ApiProtocol, mode: ReplyMode, schema: serde_json::Value, limits: StreamLimits) -> Self;
  pub fn feed(&mut self, chunk: &[u8], stop: &StopToken, on_delta: DeltaCallback<'_>) -> Result<Vec<ProviderEvent>, ProviderError>; // returned events exclude TextDelta
  pub fn feed_events(&mut self, chunk: &[u8], stop: &StopToken) -> Result<Vec<ProviderEvent>, ProviderError>; // includes TextDelta
  pub fn finish(&mut self) -> Result<StreamSummary, ProviderError>;
}
pub struct StreamDriveOutcome { pub events: Vec<ProviderEvent>, pub summary: StreamSummary }
pub fn drive_stream<I: IntoIterator<Item = Result<Vec<u8>, ProviderError>>>(parser: &mut StreamParser, chunks: I, stop: &StopToken, on_delta: DeltaCallback<'_>) -> Result<StreamDriveOutcome, ProviderError>;

// Capability registry
pub enum ProviderFeature { Metadata, Text, Vision, StructuredStep, Streaming, AudioInput, AudioOutput, VideoInput }
pub struct FeatureReport { pub feature: ProviderFeature, pub status: CapabilityStatus, pub detail: Option<String> }
pub enum ServicePurpose { TaskModel, SpeechToText, TextToSpeech }
pub struct ReadinessKey { pub provider: ProviderId, pub model: ModelId, pub endpoint: String, pub account: String, pub credential_revision: u64, pub session: u64, pub purpose: ServicePurpose }
impl ReadinessKey { pub fn new(provider: &str, model: &str, endpoint: &str, account: &str, credential_revision: u64, session: u64) -> Self; pub fn with_purpose(&self, purpose: ServicePurpose) -> Self; }
pub struct FeatureCheck { pub outcome: CapabilityOutcome, pub findings: Vec<FeatureReport> }
pub enum TransportMode { Streaming, NonStreaming }
pub struct TransportDecision { pub mode: TransportMode, pub notice: Option<&'static str> }
pub fn select_transport(requested_stream: bool, streaming_verified: bool) -> TransportDecision;
impl CapabilityRegistry {
  pub fn new() -> Self;
  pub fn record(&mut self, key: &ReadinessKey, feature: ProviderFeature, status: CapabilityStatus, detail: Option<&str>) -> FeatureReport;
  pub fn report(&self, key: &ReadinessKey, feature: ProviderFeature) -> FeatureReport;
  pub fn check(&self, key: &ReadinessKey, required: &[ProviderFeature]) -> FeatureCheck;
  pub fn gate_completion(&self, key: &ReadinessKey, mode: ReplyMode, includes_image: bool, tool_schema_present: bool) -> Result<(), ProviderError>;
  pub fn transport_for(&self, key: &ReadinessKey, requested_stream: bool) -> TransportDecision;
  pub fn invalidate_provider(&mut self, provider: &ProviderId); pub fn invalidate_session(&mut self, session: u64); pub fn clear(&mut self);
}

// Budgets / usage
pub struct TokenUsage { pub input_tokens: Option<u64>, pub output_tokens: Option<u64>, pub total_tokens: Option<u64> }
pub fn estimate_cost_micros(pricing: Option<TokenPricing>, usage: &TokenUsage) -> Option<u64>;
pub struct BudgetLimits { pub max_calls: u32, pub max_steps: u32, pub max_tokens: u64, pub max_elapsed_ms: u64, pub max_prompt_bytes: usize, pub max_image_base64_bytes: usize, pub max_response_bytes: usize, pub max_estimated_cost_micros: Option<u64> } // Default preserves baseline caps + 180_000 ms
pub enum BudgetKind { Calls, Steps, Tokens, Elapsed, PromptBytes, ImageBytes, Cost, InFlight }
pub struct UsageSnapshot { pub calls: u32, pub steps: u32, pub tokens: Option<u64>, pub input_tokens: Option<u64>, pub output_tokens: Option<u64>, pub elapsed_ms: u64, pub estimated_cost_micros: Option<u64>, pub unknown_usage: bool, pub uncertain_calls: u32, pub in_flight_calls: u32, pub in_flight_estimated_cost_micros: Option<u64>, pub bytes_sent: u64, pub bytes_received: u64 }
pub fn preflight_budget(limits: &BudgetLimits, used: &UsageSnapshot, prompt_bytes: usize, image_base64_bytes: usize, structured_step: bool, in_flight_estimate_micros: Option<u64>) -> Result<(), BudgetKind>;

// Go metadata, stamp, session, synthetic challenge
pub struct GoModelMetadata { pub id, name, recommended_api, base_url, input_modalities, output_modalities, tools_advertised, reasoning_efforts_advertised, training_advertised, zdr_advertised, monthly_usage_go, exact_endpoint_trusted }
pub fn parse_go_model_metadata(model: &serde_json::Value) -> Result<GoModelMetadata, ProviderError>;
pub fn parse_go_catalog(body: &serde_json::Value) -> Result<Vec<GoModelMetadata>, ProviderError>;
pub struct DeliveryStamp { pub session: u64, pub job: u64, pub intent: u64, pub observation: u64, pub epoch: u64 }
pub struct Tagged<T> { pub stamp: DeliveryStamp, pub value: T }
pub fn accept_if_current<'a, T>(expected: &DeliveryStamp, delivered: &'a Tagged<T>) -> Option<&'a T>;
pub fn new_provider_session(provider: ProviderKind, job: u64) -> String;
pub struct SyntheticVisionChallenge { pub png: Vec<u8>, pub expected: String, pub prompt: &'static str }
pub fn synthetic_png_challenge(seed: u64) -> SyntheticVisionChallenge;
```

### Additive seam inside the Windows binary (`desktop::services`)

```rust
impl Choice { pub fn provider_kind(&self) -> ProviderKind; pub fn readiness_key(&self, account: &str, session: u64) -> ReadinessKey; pub fn pricing(&self) -> Option<TokenPricing>; }
impl Service { pub fn credential_revision(self) -> u64; }
pub fn render_go_metadata(meta: &GoModelMetadata) -> String;
pub fn decode_proposal(proposal: &CompletedProposal, scope: &Scope) -> Fallible<Step>; // schema+scope only; never executes
pub fn request_stream(stop: &StopToken, max_response_bytes: usize, make: impl FnOnce(reqwest::Client) -> Fallible<reqwest::RequestBuilder>, on_chunk: &mut dyn FnMut(&[u8]) -> Fallible<()>) -> Fallible<()>;
pub struct Usage {
  pub calls: u32, pub tokens: Option<u64>, pub input_tokens: Option<u64>, pub output_tokens: Option<u64>, pub steps: u32, pub elapsed_ms: u64, pub estimated_cost_micros: Option<u64>, pub unknown_usage: bool, pub uncertain_calls: u32, pub in_flight_calls: u32, pub in_flight_estimated_cost_micros: Option<u64>, pub bytes_sent: u64, pub bytes_received: u64, pub limits: BudgetLimits, pub pricing: Option<TokenPricing> }
pub struct StreamOutcome { pub reply: String, pub text: Option<String>, pub proposal: Option<CompletedProposal>, pub usage: TokenUsage, pub transport: TransportMode, pub notice: Option<&'static str>, pub events: Vec<ProviderEvent> }
impl Usage {
  pub fn configure(&mut self, limits: BudgetLimits, pricing: Option<TokenPricing>);
  pub fn snapshot(&self) -> UsageSnapshot;
  pub fn call(&mut self, c: &Choice, stop: &StopToken, prompt: &str, image: Option<&ScreenFrame>, scope: Option<&Scope>) -> Fallible<String>; // baseline signature preserved
  pub fn call_png(&mut self, c: &Choice, stop: &StopToken, prompt: &str, png: Option<&[u8]>, scope: Option<&Scope>) -> Fallible<String>; // baseline non-streaming preserved
  pub fn call_stream_png(&mut self, c: &Choice, stop: &StopToken, prompt: &str, png: Option<&[u8]>, scope: Option<&Scope>, streaming_verified: bool, on_delta: &mut dyn FnMut(&str) -> Fallible<()>) -> Fallible<StreamOutcome>;
}
// Existing metadata/probe/request signatures and Display strings retained.
```

Constants also exported: `OPENAI_RESPONSES_ENDPOINT`, `OPENAI_MODELS_ENDPOINT`, `ANTHROPIC_MESSAGES_ENDPOINT`, `ANTHROPIC_MODELS_ENDPOINT`, `OLLAMA_CHAT_COMPLETIONS_ENDPOINT`, `OLLAMA_MODELS_ENDPOINT`, `OPENCODE_GO_MODELS_ENDPOINT`, `OPENCODE_GO_INFERENCE_BASE_URL`, `OPENCODE_GO_CHAT_COMPLETIONS_ENDPOINT`, `TOOL_NAME`, `GO_INFERENCE_BLOCKED_REASON`, `OLLAMA_LOOPBACK_CAVEAT`, `STREAMING_UNVERIFIED_NOTICE`, `DEFAULT_TEXT_INSTRUCTIONS`, `DEFAULT_TOOL_INSTRUCTIONS`, `SYNTHETIC_VISION_PROMPT`.

## Requested central integration (Codex 1 / UX / coordinator)

No Cargo, dependency, module-registration or shared-schema edit is requested from the provider lane: `provider.rs` registers its own `live` submodule and re-exports it; `desktop::services` is already registered. Baseline `Provider`, `ModelInfo`, `ProviderChoices`, `ModelRequest`, `ModelReply`, `Step`, `Scope`, `JobUi`, `StopToken` are untouched.

1. **Readiness: replace/augment baseline `Ready` checks with `CapabilityRegistry`.** Before sending, build `key = choice.readiness_key(account_label, session_id)`. The account label must be a non-secret stable context from the authenticated provider account (never a key); increment via `Service::credential_revision` automatically happens on store/delete. Record `Metadata` from catalog checks and `Text`/`Vision`/`StructuredStep`/`Streaming` only from the corresponding exact probe evidence. Call `gate_completion` before any adapter call and `transport_for` for transport choice. Old baseline `Ready { text, visual }` keyed only by `Choice` does not distinguish account/credential revision; C1 should not treat it as v2 readiness once registry is wired.
2. **Streaming display/proposals.** Integrate `Usage::call_stream_png` (or `request_stream` + `StreamParser`) with `streaming_verified = registry.report(&key, Streaming).status == Verified`. Map `DeltaCallback` text to display-only C1 `Event::TextDelta`; callbacks must be cheap/non-blocking and must never treat partial text as authority. On success, if `proposal` exists call `decode_proposal(&proposal, scope)`, then perform current stamp/target/policy/approval checks before C1 emits/proposes an action. On non-streaming fallback show `outcome.notice` (`STREAMING_UNVERIFIED_NOTICE`) and the final text normally; never change model/provider automatically.
3. **Stale/cancel/late results.** Pass the same `StopToken` into provider calls; cancellation is checked before send, per chunk and per SSE event. Attach/compare the coordinator's current `Stamp` with a mapped `DeliveryStamp` (`session = stamp.session.0`, `job = stamp.job.0`, `intent`, `observation`, `epoch`) using `accept_if_current`; drop any event/result whose stamp is not the current one. Unknown delivery (`Timeout`, `DeliveryUnknown`, `Cancelled`) is not success and must not trigger automatic retry; resumption requires user action and re-observation. Text already delivered remains display-only/incomplete on error.
4. **Usage and budgets.** Use `Usage::snapshot()` to display observed calls/steps/tokens/time/cost and explicit unknown/in-flight fields. Call `Usage::configure(limits, pricing)` for session/job budgets instead of editing defaults. Cost estimates are arithmetic from configured/documented rates, not a provider bill and not a currency ceiling; `None` means unknown. Unknown settled cost fails closed when `max_estimated_cost_micros` is set. No credits/overage/auto-reload are implemented.
5. **Provider metadata/UI copy.** Show `OLLAMA_LOOPBACK_CAVEAT` beside Ollama selections and `store:false` + foreground disclosure for OpenAI while stating it is not ZDR. Go metadata can use `metadata(&choice, &stop)` output (now per-model metadata-only/BLOCKED). Go inference must stay disabled unless the owner obtains explicit service clearance; do not call the legacy probe.
6. **Voice boundary.** Voice lane keeps its own ASR/TTS selection and must use `ServicePurpose::SpeechToText`/`TextToSpeech` bindings; no audio/video capability is inferred from task-model probes (`AudioInput`/`AudioOutput`/`VideoInput` stay `Unverified`). Native video streaming is not implemented (VIS-004: bounded PNG snapshots only).

## Verification commands and results

Environment: Windows host, Rust 1.100.1 (rustc 20dd0171), locked/offline Cargo, unique target dir outside the worktree (`%TEMP%\orbit-v2-d1-provider-target`), sibling branch `orbit/v2-d1-provider`. No UI/mic/screen/hotkey interactive runs and no live provider calls were made.

- `cargo fmt --all -- --check` — exit 0.
- `cargo clippy --locked --offline --all-targets -- -D warnings` — exit 0.
- `cargo build --locked --offline` — exit 0 (debug).
- `cargo build --release --locked --offline` — exit 0 (optimized; required dependency compile 1m29s).
- `cargo test --release --locked --offline` — exit 0: 167 library tests passed; 23 binary unit tests passed + 7 ignored; 139 integration tests passed (9 audio + 27 authorization + 8 input contract + 3 input safety + 23 overlay + 15 baseline provider + **19 provider v2** + 6 queue + 5 quiescence + 24 runtime); 1 doctest passed; 0 failed.
- `cargo test --locked --offline --bin orbit-desktop 'desktop::services::tests::mock_' -- --ignored --nocapture --test-threads=1` — exit 0: 2 passed (`mock_cancel_in_flight`, `mock_stream_cancel_in_flight`), localhost loopback only, no credential/provider/internet.
- `cargo test --locked --offline` (debug, final edits) — exit 0: 167 library + 30 binary tests (23 passed, 7 ignored) + 139 integration + 1 doctest = 330 passed, 0 failed. No live or ignored billable test was run.

### Requirement-focused test map (all in `tests/provider_v2_contract.rs` unless noted)

| Required check | Test(s) |
|---|---|
| Native Responses `store:false` + foreground `background:false` + strict schema + inline image (no Files) | `openai_image_payload_is_responses_foreground_store_false_strict_inline`; services `documented_models_are_selectable_and_payloads_stay_foreground_strict` |
| Luna medium uses OpenAI Responses, not Go Chat Completions | `luna_medium_uses_openai_responses_not_go_chat_completions` |
| Text-only sends no image/tools for every adapter | `text_only_requests_send_no_image_and_no_tools_on_every_adapter`; services `text_only_and_limits` |
| Model selection/capabilities stay unverified until probes; docs-only offering | `documented_openai_models_are_selectable_but_capabilities_stay_unverified`; `capability_registry_separates_features_and_invalidates_on_binding_changes` |
| Unsupported reasoning/model rejected before request; no silent fallback | `unsupported_reasoning_and_unknown_models_fail_before_any_request`; `capability_registry_...`; services `fail_closed` (Go probe blocked) |
| Text vs structured non-streaming responses, strict rejections/refusal | `non_streaming_responses_parse_text_and_structured_output_separately`; `anthropic_messages_and_ollama_chat_parse_strictly` |
| Fragmented SSE, early text deltas, event boundaries, CRLF, UTF-8 splits | `streaming_text_deltas_are_emitted_promptly_across_fragmented_sse`; `anthropic_and_ollama_streaming_emit_deltas_and_single_tool_proposal` |
| Accumulate tool args; single completed validated proposal only at terminal | `streaming_tool_arguments_accumulate_then_emit_one_completed_proposal`; `anthropic_and_ollama_streaming_...`; services `provider_proposals_decode_to_v1_step_only_through_scope_validation` |
| Duplicate/missing/malformed/unexpected/oversized/refusal/incomplete/failed/rate-limit/trailing events | `streaming_rejects_malformed_duplicate_missing_unexpected_oversized_and_refused_data`; `non_streaming_responses_parse...`; services `fail_closed` (429 mapping) |
| Cancel before send, cancel during pending stream, late result, callback rejection, unknown delivery | `cancel_before_send_during_stream_and_callback_rejection_drop_late_results`; ignored loopback `mock_stream_cancel_in_flight` and `mock_cancel_in_flight` |
| Stale response dropped by contract | `stale_delivery_stamp_is_dropped_by_contract` (exact-match; changed intent/epoch/observation/session/job dropped) |
| Budgets: calls/steps/tokens/time/prompt/image/cost/in-flight; unknown usage/cost | `budgets_cover_calls_steps_tokens_time_bytes_cost_and_unknown_usage`; services `usage_budgets_are_enforced_before_network`; `usage_reports_observed_cost_and_unknown_usage_honestly` |
| Unique opaque session per job attempt | `each_job_attempt_gets_a_unique_opaque_provider_session_id` |
| OpenCode Go per-model public catalog metadata, exact advertised endpoint, honest blocked inference | `go_public_catalog_metadata_is_per_model_and_inference_stays_blocked`; services `go_metadata_text_is_metadata_only_and_blocked`; `fail_closed` |
| Randomized synthetic PNG challenge with expected absent from prompt; response fixtures | `synthetic_vision_challenge_uses_random_png_with_expected_absent_from_prompt` |
| Local synthetic/offline only; no paid endpoint | All 19 new tests + 8 non-ignored service tests are pure in-memory; loopback tests bind `127.0.0.1:0` only. |

## Status by requirement / honesty boundaries

- **PRV-001, PRV-002, PRV-003, PRV-004, PRV-005, PRV-007, PRV-008, PRV-009, PRV-011; PER-011; UX-003 parser/event portion; VIS-004 sampling boundary; QAL-006 bounds/cancel portion:** IMPLEMENTED and unit/mock verified offline as described above. Live account availability, real model vision/tool/streaming capability and real UI behavior remain UNVERIFIED; no live provider checks were authorized or run.
- **PRV-006:** existing Windows Credential Manager set/replace/delete preserved; no secrets in code/log/errors; no real credential create/read/replace/delete test run in this lane (requires disposable profile). `Service::credential_revision` is implementation-only; OS-level vault behavior not independently verified here.
- **PRV-010:** explicit rate-limit/timeout/disconnect failures preserved as typed errors/static UI messages; no auto-retry/fallback; coordinator Resume/choose-provider UI flow still requires C1/UX integration and live validation. NOT IMPLEMENTED by this lane at UI/session level.
- **VIS-004:** static PNG snapshot adapter only; no native live image/video stream. Audio/video capabilities stay `Unverified`; no claim of streaming video.
- **QAL-001..005, QAL-007, QAL-009:** latency measurements, 30-minute stability trial, cost/accuracy comparison not run; only structural bounds/cancel/cost-estimate helpers are unit/mock tested. QAL-008 messages are static actionable strings for provider errors but full UI end-to-end not exercised.
- **Live provider checks:** NONE. OpenAI/Anthropic/Ollama/Go endpoints were not called for inference. Only public vendor documentation and the unauthenticated public Go model catalog GET were fetched for metadata shape; no key, account, purchase, or overage. `store:false`/`background:false` are request-shape facts verified against synthetic payloads, not proof of provider-side retention; OpenAI abuse-monitoring/retention can exceed `store:false` and `store:false` is not ZDR. Go's catalog `zdr`/`training` flags are advertisements only.
- **Windows UI/mic/screen/hotkey interactive tests:** NOT RUN by this lane (not concurrently and no UI edits); all interactive/visual acceptance remains for C1's serialized opt-in runs after merge.

## Limitations / follow-ups

- No live verification of `stream:true` HTTP against any provider; parser/transport are tested with in-process fixtures and loopback cancellation only. Real provider event-name/shape drift must be validated with owner-approved synthetic probes.
- `request_stream`/`Usage::call_stream_png` are additive and currently not wired to UI; `call_stream_png` requires the caller to pass `streaming_verified` from the registry. Until C1/UX wires it, users get the baseline non-streaming path with no incremental display.
- Cost estimates use standard short-context list prices from public OpenAI model cards checked 2026-12-23; they exclude long-context/cache/fast/flex/batch/tax changes. Anthropic/Ollama/Go have `pricing: None` (unknown) unless configured. No currency ceiling is claimed.
- Go `Choice::valid` now accepts any safe catalog-like ID so metadata can be inspected; membership is checked by the catalog call and inference is always blocked. Go base URLs other than official `https://opencode.ai/inference/go/...` are flagged untrusted/not used. Only chat-completions/responses/messages exact paths are derived for metadata; other Go protocols remain metadata-only.
- Ollama model-name cloud heuristic is not proof of locality or privacy; loopback runtime ownership/model forwarding must be independently verified by the user. Ollama real endpoint was not tested.
- `new_provider_session` allocates unique opaque IDs for protocols that accept session headers (e.g. legacy Go transport), but main task transport does not send that header for OpenAI/Anthropic/Ollama; legacy `Go::configured` still owns its isolated session until Go inference is cleared.
- No merge into master and no push. This handoff is local to branch `orbit/v2-d1-provider`.
