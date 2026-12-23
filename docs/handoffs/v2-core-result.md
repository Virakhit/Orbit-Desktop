# Orbit Desktop v2 · integration and Windows fixture results

**All four handoffs integrated. Two overlay regressions fixed.** The synthetic Windows checks below passed within their stated scope. Full Windows acceptance, real provider capability, Luna/Terra workflows and release readiness remain open. The owner authorized a source-only master update with `[skip ci]`. The executable and test logs stay local.

## Serialized Windows checks · 2026-12-23

Windows 11 Home x64 10.0.26300, non-elevated, UAC enabled, en-US UI, RTX 5060 Ti driver 32.0.16.2147, primary fixture at 1920 × 1080 and 96 DPI. One desktop test at a time on the current host. Only synthetic targets were exercised. The host was not an isolated acceptance image. No live model, paid probe, actual recording, personal screenshot or real account was used.

The matrix uses **Input**, **Editor**, **Panel**, **Files** and **Web** in the Check column for the following observations. These labels describe individual checks and do not certify a full W, E or UX scenario.

| Check | Observed result | Scope and remaining proof |
|---|---|---|
| Input | Three successful two-window runs. Bounded PrintWindow capture, checkbox click and Space, out-of-bounds refusal, decoy focus rejection of input and capture, interrupted button release | Ran before the final overlay fix. Native input code unchanged. Synthetic intervention only |
| Editor | Three consecutive final runs passed in 24.48, 24.40 and 26.37 s including activation. Six annotation shapes, focus, click-through, removal and Stop on A and B. English and Thai edits including newline matched. Delayed 2 + 3 answer and completion matched. Stop and focus change left partial edits unconfirmed without retry. Denial left editor blank. A decoy interrupted the wait | Real Win32 controls in the test process. Uses the same-process test capture path. Scripted Wait then Type reviewed two masked previews and one action, then read back `Orbit 57` exactly. No external Notepad, live model or voice correction |
| Panel | Launched the release executable with disposable LOCALAPPDATA. Idle, mic off, no screen grant. Start Live, unarmed Listen refused, Mute disabled mic controls. Compact retained Stop. Added, removed and re-added a queued draft. Denied Test stream and stopped Test vision before approval. Panel reported cleanup confirmed and capabilities remained unverified. End cleared the draft and queue. Closed with exit code 0 | No draft was run. No provider approval. UI observation was interrupted twice, so no Stop latency claim. No preferences file created in the temporary app directory. No physical shortcut or device test |
| Web | Chrome 159.0.8154.108 with a disposable profile. Three English/Thai prompts each returned `2026-01-01 · 42 USD` and `http://127.0.0.1:60399/a`. After tester navigation to the unavailable page, all three returned Cannot verify without repeating the price | Loopback UIA only. The tester followed Details and Unavailable. No autonomous traversal, external search or network trace. Chrome warned about the resolver switch |
| Files | Explorer showed extensions. All three phrasings counted three PDF names among five visible items and excluded hidden and offscreen items. All five hashes matched after 90 s | Visible list only. Both external fixtures reused their state across phrasings. No recursive or hidden inventory |

Run each test **separately** with `cargo test --release --locked --offline --bin orbit-desktop <name> -- --exact --ignored --nocapture --test-threads=1`. Activate only the matching fixture. Input uses `desktop::native::synthetic_windows`, Editor uses `desktop::interactive::editor_fixture`. For Web and Files use `desktop::interactive::external_fixture` with `ORBIT_LAB` set to the exact synthetic title. Start `node fixtures/windows-lab.mjs web` for OrbitLab-Source and OrbitLab-Unavailable, or `node fixtures/windows-lab.mjs files` for the generated folder name. Use the generated loopback port. Both fixture processes exited. The fixture script SHA-256 was `1731E9A935D51B7B52EFF9DE3CA2297A7FD759A4362FA2C70E246C00F9C047CD`.

### Regressions and retests

- Editor run 1 failed the original label pixel assertion. The pointer covered the label at its anchor. A regression assertion now checks auxiliary marks paint first. The observed label pixel changed from the incorrect `18C0FE` to `47382E` over background `F0F0F0`. Run 2 timed out waiting for foreground. The focus guard was retained. Runs 3 and 4 passed.
- Run 5 exposed a Stop race during the B outline. A blocking window recheck could keep the overlay visible. The new test `stop_retires_layer_before_a_stalled_recheck_can_finish` requires disposal before joining that check. The owner now polls Stop and foreground, hides and destroys the layer on its creating thread, then joins the scoped COM monitor. A stalled join still prevents a fresh job. Runs 6–8 passed unchanged editor assertions.
- Only [marks.rs](../../src/desktop/marks.rs) changed after the original integration review. Private helpers are `fn paint_order(marks: &ScopedMarks) -> impl Iterator<Item = (OverlayId, &Mark)>` and `fn guard_layer<L>(mut layer: L, stop: &StopToken, mut refresh: impl FnMut(&mut L) -> Fallible<bool>, verify: impl FnOnce(&StopToken) -> Fallible<()> + Send) -> Fallible<()>`. No shared signature, dependency or registration changes.

## Provenance and review order

Integration work took place on `orbit/v2-c1-core` at `C:\Users\verak\Desktop\orbit-v2-c1-core`. The v2 base is `a3e2201521d4ae8c7c6306e5f600ad5cc9e3e753`, directly after `f4e37f1122369abc03e4154d1392888388142435`. C1 froze the [shared contract and ID inventory](v2-core-contract.md) in `4e79303`. Initial runtime commits were `9a3f040` and `dc18963`, followed by the initial matrix at `8fded50`. The first integrated matrix was recorded in `097457b`.

I checked all four sibling worktrees, branch ancestry, handoffs and path ownership before merging the pinned local commits. Each lane contained its own handoff plus the source paths below. No lane modified the root manifest, shared registration or acceptance records. The initial review and four lane merges were local and offline.

| Reviewed branch and handoff | Exact handoff tip | Local merge | Ownership and review focus |
|---|---|---|---|
| [orbit/v2-d1-provider](v2-provider-result.md) | `bcc7d25f34548d3043b7a3960491c55b743d4a7b` | `a438e3e` | provider, provider/live, desktop/services and tests/provider_v2_contract. Protocol shape, capability isolation, limits, cancellation, Go block |
| [orbit/v2-d2-windows](v2-windows-result.md) | `1ace8c5a72de464c150167624e85a038fa312a81` | `88ce3f7` | screen, input, desktop/control, native and native/{actions,observe}. Identity, topology, guards, input release and independent observation |
| [orbit/v2-d3-voice](v2-voice-result.md) | `36fbe7cb11fd14fd057670a052ce5600c052af0f` | `88b8f6c` | audio, audio/live, live/tests and desktop/voice. Mic consent, utterances, stop propagation and release evidence |
| C1 adapter reconciliation | `623dd97` | direct commit | Cargo scope, parent cancellation, provider capabilities, Windows evidence and audio bridge. Locked suite passed before UX |
| [orbit/v2-c2-ux](v2-ux-result.md) | `51312b9c8ccd3810a694f9e9bd6637ce9f0f5c92` | `3b8dd71` | desktop/ui, ui/{panel,presentation}, marks and overlay. Reply generation, masking, bounded display, guidance and queue controls |

The four handoffs document their standalone branch state. C1 reconciled each handoff in the integration worktree. `serde_json = "1"` and `png = "0.18"` moved into portable dependencies for D1. Lockfile unchanged. No new packages or Windows features. Module tree under `desktop` now includes core_live (children core_workers, core_provider and test-only core_tests), core_native, core_audio and core_ui. No outstanding module or dependency requests.

## Behavior and limits

- Start Live and End rotate the session and clear readiness. No device opens on Start Live. The GUI still has a single foreground job and one dispatcher. C1 can run bounded, cancellable mic, ASR, observation and provider lanes concurrently in tests. The panel serializes foreground tasks and uses Pause to speak. It does not run an always-listening agent over an active task.
- Display retains its local path and its original consent and verification checks. General window observation uses D2 pixels after the UIA guard, compares process lifetime, window, monitor, topology, bounds and scale, then validates the frame. Only the existing in-process test editor uses the test-only capture path. Type uses typed D2 delivery evidence plus independent read-back. Other scoped input uses the existing guarded driver. A pixel change alone leaves an effect uncertain. No automatic second attempt, model shell, financial action, send, elevated control or unrestricted app navigation.
- Corrections cancel the old intent, rotate its reply channel and invalidate grants. Replanning requires a new command confirmation with prior-effect information, fresh consent and observation. Unknown dispatch blocks same-job replan. Late or unavailable corrections fall back to a draft after cancellation. Pause and Switch preserve reviewable drafts. Stop cancels the root. A surviving overlay, failed release, unjoined worker or failed audio closure blocks further work. Work already dispatched or transmitted may have taken effect.
- Events carry the actual coordinator stamp through the C2 projection. The panel compares the dequeued stamp to a fresh snapshot and checks the active job. Only a worker prompt can receive a decision. Proposal labels omit arguments. The UI still treats final worker output as a result for review. The selected pacing adds 300, 120 or 0 ms before final revalidation and a pointer cue can precede approved pointer input. Delays do not change model speed or skip checks.
- Each provider test requires separate approval. Test text uses bounded non-streaming. Test stream uses a synthetic echo and verifies the deltas and completed response. Only Ask can select SSE after that exact challenge. Retesting clears selection. Vision uses a synthetic PNG plus structured step. The registry binds provider, model, endpoint, session and the app's credential revision. The account label identifies a single vault slot or loopback. External vault edits and authenticated account identity are unverified. OpenCode Go inference stays disabled. No automatic provider switch. Usage may be missing and cost estimates are approximate.
- ARM plus Live Listen on the local route requires a separate pre-capture decision for staged draft chunks and a final clip to whisper.cpp on loopback port 8080. The user must review the final draft and press Run. Cleanup requires a matching SessionClosed receipt covering all three audio resources. Mute disarms and discards the active clip. Hold, standalone clips, cloud ASR and speech output retain their one-shot controls. The cloud clip and speech paths are outside the staged local engine. No native duplex, verified latency or automatic voice takeover.
- The screen review path supports masks and one reviewed PNG per approval. Continuous consent and sampling helpers have synthetic tests only. Continuous egress remains disconnected. No native video stream, autonomous recipient replies or multi-app workflow claim.

## Interfaces

The [frozen contract](v2-core-contract.md) and four lane handoffs define the base types and adapter signatures. The following are C1 additions or integration seams. Visibility and bounds are as declared in the linked source. `desktop::agent::Mode` gained the internal capability test `StreamProbe` for a user-requested challenge. It is never a desktop action. The worker message and one-shot reply types remain unchanged.

```rust
// orbit_desktop::runtime::StopToken
pub fn child(&self) -> Self
// desktop::core_live::SessionCoordinator
pub fn revoke(&self)
pub fn publish(&self, s: Stamp, lane: Lane, event: Event) -> Fallible<()>
pub fn continuous(&self, s: Stamp, destination: &str, source: &ScreenFrame,
    preview: &ScreenFrame, opt_in: bool) -> Fallible<Sharing>
pub fn sample(&self, g: &Sharing, s: Stamp, destination: &str,
    current: &TargetIdentity, frame: &ScreenFrame) -> Fallible<ScreenFrame>
// Owner-only seams inside desktop, opaque Permission and Grant
fn begin(&self, job: JobId, root: StopToken) -> Fallible<Stamp>
fn bind(&self, s: Stamp, t: TargetIdentity, route: Route) -> Fallible<()>
fn observed(&self, s: Stamp, t: &TargetIdentity) -> Fallible<Stamp>
fn request<T>(&self, s: Stamp, cap: Capability, prompt: impl FnOnce() -> Fallible<T>) -> Fallible<T>
fn permit(&self, s: Stamp, capability: Capability, purpose: &str,
    destination: &str) -> Fallible<Permission>
fn admit(&self, g: Permission, lane: Lane, destination: &str) -> Fallible<()>
fn spawn<'scope, 'env, T: Send + 'scope>(&'scope self,
    scope: &'scope std::thread::Scope<'scope, 'env>, lane: Lane, g: Permission,
    destination: &str, run: impl FnOnce(&StopToken) -> Fallible<T> + Send + 'scope)
    -> Fallible<std::thread::ScopedJoinHandle<'scope, Fallible<T>>>
fn review(&self, p: &StepProposal) -> Fallible<()>
fn approve(&self, p: &StepProposal) -> Fallible<Grant>
fn dispatch(&self, g: Grant, p: &StepProposal, now: &TargetIdentity,
    action: impl FnOnce() -> Fallible<()>) -> Fallible<()>
fn verified(&self, s: Stamp) -> Fallible<()>
fn replan(&self) -> Fallible<Option<(Stamp, String)>>
fn finish(&self, released: bool, success: bool) -> bool

// SessionCoordinator, additional desktop-only methods
type UiSender = std::sync::mpsc::Sender<super::worker::Message>
fn new_session(&self) -> Fallible<()>
fn correct_ui(&self, stamp: Stamp, text: String, sender: UiSender) -> Fallible<()>
fn take_sender(&self, stamp: Stamp) -> Option<UiSender>
fn record_probe(&self, s: Stamp, k: &ReadinessKey, mode: Mode) -> Fallible<()>
fn gate(&self, s: Stamp, k: &ReadinessKey, mode: Mode) -> Fallible<bool>
fn reset_stream(&self)
fn streaming(&self, choice: &Choice) -> bool
fn delta(&self, s: Stamp, text: &str) -> Fallible<()>

// desktop::core_live::provider
fn key(choice: &Choice, stamp: Stamp) -> ReadinessKey
fn destination(choice: &Choice) -> String
fn usage_text(usage: &Usage) -> String
// desktop::services::Usage
fn probe_stream(&mut self, c: &Choice, stop: &StopToken) -> Fallible<()>
// private helper, TransportDecision replaces two booleans
fn call_inner(&mut self, c: &Choice, stop: &StopToken, prompt: &str, png: Option<&[u8]>,
    scope: Option<&Scope>, decision: orbit_desktop::provider::TransportDecision,
    on_delta: Option<DeltaSink<'_>>) -> Fallible<CallReply>
// private audio Worker, true signals shutdown
fn drain_commands(&mut self) -> bool
fn drain_async(&mut self) -> bool

// desktop::core_native
fn confirmed(s: Stamp, r: DispatchReport) -> bool
fn input(d: &mut Driver<'_>, s: Stamp, p: &Step, goal: &str) -> Fallible<()>
fn observe_window(w: &Window, stop: &StopToken) -> Fallible<ScreenFrame>

// orbit_desktop::audio::live::VoiceEngine
pub fn spawn_bound<C, A, P, E>(capture: C, transcriber: A, speaker: P, config: VoiceConfig,
    on_event: E, clock: Arc<dyn MonotonicClock>, parent: StopToken) -> Result<Self, ConfigError>
where C: LiveCapture + 'static, A: LiveTranscriber + 'static, P: LiveSpeaker + 'static,
    E: FnMut(AudioEvent) + Send + 'static
// desktop::voice::NativeMicrophone
fn bound(parent: StopToken) -> Self
// desktop::core_audio
fn released(result: &CleanupResult) -> bool
fn listen(ui: &JobUi, finish: Receiver<()>) -> Outcome

// desktop::core_ui
type Projection = (panel::Stamp, panel::Stamp, panel::Event)
fn poll() -> Option<Projection>
fn poll_from(core: &SessionCoordinator) -> Option<Projection>
// desktop::worker::JobUi and desktop::ui::panel::ActionSpeed respectively
fn pace(&self) -> Fallible<()>
fn delay_ms(self) -> u64
```

## Locked verification

Windows x64 MSVC host, rustc 1.100.1 and Cargo 1.100.1. The environment used `CARGO_NET_OFFLINE=true`, sibling-local `CARGO_TARGET_DIR=...\orbit-v2-c1-core\target`, and its `integration-tmp` for TEMP and TMP. The default suites ran offline, separately from the Windows fixtures. The two explicitly selected HTTP tests used synthetic requests on separate ephemeral loopback listeners.

| Command or check | Result |
|---|---|
| `cargo check --release --offline --locked --tests` | Integration compiled after initial failing tests for missing bindings |
| `cargo fmt --all -- --check` | Passed. Formatting writes were restricted to touched files |
| `cargo clippy --release --locked --offline --all-targets -- -D warnings` | Passed with and without `--release` |
| `cargo build --release --locked --offline` | Passed |
| `cargo test --release --locked --offline` | 218 library, 98 binary and 139 integration tests passed, plus 1 doctest. Same 455 tests and 1 doctest in `cargo test --locked --offline`. Zero failures and 7 ignored per profile |
| `cargo test --release --offline --locked --bin orbit-desktop "desktop::services::tests::mock_" -- --ignored --test-threads=1` | 2 of those 7 passed separately, regular and streamed cancellation |
| Other ignored cases | Three synthetic Windows test names exercised separately above. Real Settings `live_display` and billable `approved_go_probe` excluded |
| Test-name comparison | All 305 baseline tests plus doctest and all 454 prior integrated tests plus doctest passed by name in both profiles. One additional Stop regression test |
| `git diff --check` against base and lane tips | Clean for each reviewed lane vs base and C1 vs base |

The final integration test totals include audio_contract 9, authorization_policy 27, input_contract 8, input_safety 3, overlay_contract 23, provider_contract 15, provider_v2_contract 19, queue_contract 6, quiescence_model_contract 5 and runtime_contract 24. Local logs under the ignored target directory include `wa-release.log`, `wa-debug.log`, `wa-loopback.log`, `wa-input-*`, `wa-editor-*`, `wa-files.log` and `wa-web-*`.

During the earlier integration at `5aa0754`, repeat runs exposed three ordering problems. A mute receipt or a failed-start cleanup receipt could precede the corresponding snapshot. A queued Stop could lose to a final transcript while the worker was draining partials. A push-to-talk test could miss speech start by taking its event index after feeding the chunk. The callback and queued-Stop regressions failed deterministically before their fixes. Settled cleanup now publishes state before receipt, asynchronous results check pending commands before consumption, and test event indices precede their trigger. Assertions were retained. The final 30-test audio group passed 20 consecutive runs (600 test executions, six threads, release library test binary with filter `audio::live::tests::`). The full locked suite passed twice with identical passing test names, once with six test threads and once with default parallelism.

## Exact tested diff and artifact

Panel reconciliation landed in `074ff3a`, audio fixes in `5aa0754` and the overlay fixes in `485bf5ca1a18012ecd2ab2156f5f701fbcbbb4ba`. The latter is the tested code revision. The next commit changes only this report. The local `target\release\orbit-desktop.exe` is 3,544,064 bytes. SHA-256 is `E5A07DD310EEED8657115F26425DA56AE4F11114AFA57AF79BEC69C22A4F5CCB`.

Since `8fded50` the integration through `485bf5c` changed 35 files (+26,455 / −801). Since the common base it changed 39 files (+28,510 / −728). Reproduce the exact patch with `git diff a3e2201..485bf5c`. The numstat below includes the earlier report as it stood at the tested code revision.

```text
5	2	Cargo.toml
108	0	docs/handoffs/v2-core-contract.md
328	0	docs/handoffs/v2-core-result.md
208	0	docs/handoffs/v2-provider-result.md
95	0	docs/handoffs/v2-ux-result.md
243	0	docs/handoffs/v2-voice-result.md
686	0	docs/handoffs/v2-windows-result.md
2	0	src/audio.rs
3269	0	src/audio/live.rs
2988	0	src/audio/live/tests.rs
1	0	src/desktop/agent.rs
659	1	src/desktop/control.rs
212	0	src/desktop/core_audio.rs
625	0	src/desktop/core_live.rs
164	0	src/desktop/core_native.rs
144	0	src/desktop/core_provider.rs
684	0	src/desktop/core_tests.rs
62	0	src/desktop/core_ui.rs
283	0	src/desktop/core_workers.rs
764	84	src/desktop/marks.rs
4	0	src/desktop/mod.rs
141	79	src/desktop/native.rs
2064	0	src/desktop/native/actions.rs
1007	0	src/desktop/native/observe.rs
1114	249	src/desktop/services.rs
260	62	src/desktop/session.rs
1246	222	src/desktop/ui.rs
481	0	src/desktop/ui/panel.rs
424	0	src/desktop/ui/presentation.rs
1090	3	src/desktop/voice.rs
183	23	src/desktop/worker.rs
1085	0	src/input.rs
1	1	src/main.rs
155	0	src/overlay.rs
3	0	src/provider.rs
3545	0	src/provider/live.rs
7	2	src/runtime.rs
2124	0	src/screen.rs
2046	0	tests/provider_v2_contract.rs
```

## Offline coverage and remaining acceptance

C1 through C4 here are test groups, independent of worker names. They refer to [core_tests.rs](../../src/desktop/core_tests.rs). Existing U/I suites still cover their original assertions. W/E and UX scenario IDs below identify outstanding scenarios.

- **C1** covers reused handles, wrong action, stale stamp, point bounds, read-only promotion, one-shot desktop edit, expiry, restart and lost grants.
- **C2** covers takeover during dispatch, correction with late responses, speech before and during input, stale transport and forged events.
- **C3** covers failed release, Stop during a prompt, Stop over correction, parent cancellation, worker panic, mic errors and stalled queue switching.
- **C4** covers simultaneous worker lanes, saturation, mute, mismatched destination, revocation, masked preview and mismatched continuous source.

- Provider protocol, limits, SSE fragmentation, errors, readiness and cost fixtures are in [provider_v2_contract](../../tests/provider_v2_contract.rs). The new coordinator tests also cover credential revision, test scope, transport reset, delta bursts and stale output.
- Input, Editor, Web and Files extend the offline screen and input checks with the specific Windows results above. Physical takeover remains unverified.
- Voice evidence uses [fake capture, ASR, speaker and clock](../../src/audio/live/tests.rs), parent cancellation, callback ordering and shutdown tests. Native devices remain unverified.
- Panel observations above supplement projection, mask, queue, layout, marker and session tests. No independent timing or screen reader result.

Remaining work includes separately authorized Windows Display, mixed monitors, physical intervention, device and hotkey cleanup in serialized runs, followed by separately authorized provider probes and Luna/Terra E2E. No ignored-test wildcard. The legacy Go probe remains excluded.

## v2 trace matrix

All 122 IDs and priorities come from the [v2 requirements](../../REQUIREMENTS.md). The [test plan](../TEST_PLAN.md) supplies U/I/W/E scenarios. The existing acceptance and status files are unchanged.

101 PARTIAL, 3 NOT IMPLEMENTED, 13 BLOCKED, 3 MOCK ONLY, 2 DEFERRED. PARTIAL indicates code or an integrated subset with remaining proof. MOCK ONLY means the specific workflow has synthetic evidence only. BLOCKED identifies a missing prerequisite, environment or authorization. NOT IMPLEMENTED and DEFERRED carry no pass claim. No row has full Windows or live acceptance from this build.

| Requirement | Priority | Status | Check | Assertion or remaining proof |
|---|---|---|---|---|
| SES-001 | P0 | PARTIAL | W-UI-01, UX-01, **Panel** | Idle with mic off and no screen grant. Verify tray and shortcut recall |
| SES-002 | P0 | PARTIAL | W-LIFE-01, C3, **Panel** | Stop left the app open. End returned to Idle. Check quit during active work |
| SES-003 | P0 | PARTIAL | UX-05, C3, **Panel** | Observed Idle, Declined and Stopped with cleanup reported. Exercise pending cleanup |
| SES-004 | P1 | PARTIAL | UX-03, UX-20, **Panel** | Start Live and End exercised. Timed voice and correction flow pending |
| SES-005 | P1 | PARTIAL | W-UI-01, **Panel** | Compact retained Stop. Verify minimize and restore during work |
| SES-006 | P0 | PARTIAL | W-LIFE-01, C3 | Quit warning and restart with no old work |
| SES-007 | P1 | PARTIAL | W-CONFIG-01 | Restore preferences without opening media |
| UX-001 | P0 | PARTIAL | W-UI-01, **Panel** | Observed controls and probe decisions. Run Display separately |
| UX-002 | P1 | PARTIAL | UX-01, **Panel** | Compact and expanded views exercised. Verify positioning and accessibility |
| UX-003 | P1 | PARTIAL | UX-05, C4 | SSE challenge, bounded deltas and full-step gate. Measure incremental rendering |
| UX-004 | P1 | PARTIAL | W-INPUT-01, **Editor** | Overlay retained focus and click-through. Verify opacity controls and action alignment |
| UX-005 | P1 | PARTIAL | W-CONFIG-01 | Check 300/120/0 ms delay and interaction during pacing |
| UX-006 | P1 | PARTIAL | W-UI-01 | Verify styling, visibility and deletion on native layers |
| UX-007 | P0 | PARTIAL | W-UI-01 | Keyboard focus, contrast, shortcut conflicts and reader output |
| UX-008 | P1 | PARTIAL | UX-12 | Test placement, DPI changes and marker avoidance across displays |
| UX-009 | P0 | PARTIAL | UX-13, **Editor** | Verified and unconfirmed results differed. Check panel interpretation labels |
| UX-010 | P1 | NOT IMPLEMENTED | W-CONFIG-01 | Delete instructions and reject attempts to expand rights |
| CMD-001 | P0 | BLOCKED | E-DISPLAY-01 | Three Thai and English phrasings against changed facts |
| CMD-002 | P0 | PARTIAL | I-LOOP-03 | Ask on ambiguous target and respect constraints |
| CMD-003 | P0 | PARTIAL | UX-06, C1 | Prevent read-only promotion |
| CMD-004 | P1 | PARTIAL | UX-03 | Repeated follow-ups with target change |
| CMD-005 | P1 | PARTIAL | UX-03, C2 | New reply channel and epoch per correction. Check prior effects in GUI |
| CMD-006 | P1 | PARTIAL | UX-09, C2 | Transcript stays a draft through final cleanup. Run requires review |
| CMD-007 | P0 | PARTIAL | UX-09 | Reject silence and ambiguous intent |
| CMD-008 | P0 | PARTIAL | I-QUEUE-01, **Panel** | End cleared the draft and queue. Check cross-session grant isolation |
| CMD-009 | P1 | PARTIAL | UX-06, C1 | Require new target consent before second phase |
| VIS-001 | P0 | PARTIAL | W-CAP-01, C1, **Input** | Bounded window capture exercised. Test reuse and monitor changes |
| VIS-002 | P0 | PARTIAL | W-FLOW-01 | Compare visible value with independent UIA evidence |
| VIS-003 | P1 | MOCK ONLY | UX-14 | Sampling helpers only. Adaptive observation loop absent |
| VIS-004 | P1 | PARTIAL | UX-14 | Static reviewed PNG only. Confirm disclosure and payload bounds |
| VIS-005 | P0 | PARTIAL | UX-12, C1 | Expire observations and reject late frames |
| VIS-006 | P0 | PARTIAL | W-FLOW-01 | Refuse ambiguous monitor selection |
| VIS-007 | P1 | BLOCKED | W-DISP-02, W-DISP-03 | Mapping tests passed. Mixed DPI and hot plug need ENV-B/C |
| VIS-008 | P0 | PARTIAL | W-UAC-01 | Block protected capture, elevation and occlusion |
| VIS-009 | P1 | PARTIAL | W-FOCUS-01, C2, **Input, Editor** | Decoy interrupted capture and input. Check explicit rebind |
| VIS-010 | P0 | PARTIAL | UX-14, C4 | Indicate capture and immediately revoke |
| ACT-001 | P0 | PARTIAL | I-LOOP-01, C1, **Editor** | Scripted Wait then Type passed through separate checks and exact read-back |
| ACT-002 | P0 | PARTIAL | U-INPUT-01, C1, **Input** | Out-of-bounds input rejected. Stale stamp and malformed steps covered offline |
| ACT-003 | P0 | PARTIAL | W-INPUT-01, **Input, Editor** | Checkbox, Space, interrupted hold and Unicode verified. Full drag coverage pending |
| ACT-004 | P0 | PARTIAL | W-FOCUS-01, C1, **Input, Editor** | Lost focus prevented delivery. Verify monitor changes |
| ACT-005 | P1 | PARTIAL | W-STEP-01 | Typed adapter present. Generic semantic navigation remains restricted |
| ACT-006 | P0 | PARTIAL | UX-13, C1 | Reject animation-only evidence |
| ACT-007 | P0 | PARTIAL | I-STEP-01, C3, **Editor** | Wait exercised. Uncertain partial edits were not retried |
| ACT-008 | P1 | BLOCKED | UX-06 | One bound target per phase. Verify cross-app rebind |
| ACT-009 | P0 | PARTIAL | U-INPUT-01 | Unsupported shell and script actions must fail |
| ACT-010 | P1 | PARTIAL | UX-06, C1 | Guide requires new authorization before Act |
| ACT-011 | P0 | PARTIAL | UX-13, C3, **Editor** | Exact matches verified. Interrupted delivery reported as unconfirmed |
| VOI-001 | P0 | PARTIAL | W-AUDIO-01, **Panel** | Mic off at start. Unarmed Listen refused. Device path untested |
| VOI-002 | P0 | PARTIAL | I-AUDIO-01, C3 | Bound capture and confirm cleanup |
| VOI-003 | P0 | PARTIAL | W-AUDIO-01 | Local adapter compiled. Verify whisper.cpp, devices and Thai/English |
| VOI-004 | P0 | PARTIAL | W-AUDIO-02, C4 | Cloud clip has separate review. Check exact destination, denial and cost |
| VOI-005 | P1 | PARTIAL | UX-20, C4, **Panel** | Mute disabled mic controls. Active capture and device release untested |
| VOI-006 | P1 | PARTIAL | UX-15, C2 | Local draft chunks and final review. Panel still pauses for voice |
| VOI-007 | P1 | PARTIAL | UX-15 | Verify SAPI playback, interruption and text on the target device |
| VOI-008 | P1 | PARTIAL | UX-20 | Staged audio only. No native duplex or automatic spoken response |
| VOI-009 | P0 | PARTIAL | UX-09 | Review uncertain transcript without saving raw audio |
| OVR-001 | P0 | PARTIAL | W-OVERLAY-01, **Editor** | Six primitives rendered without editing fixture content. Other apps untested |
| OVR-002 | P1 | PARTIAL | W-OVERLAY-01 | Pointer preview precedes freshness checks. Verify alignment |
| OVR-003 | P1 | PARTIAL | W-OVERLAY-01 | Multi-mark adapter and individual controls. Test rendered cues |
| OVR-004 | P0 | PARTIAL | W-OVERLAY-01 | Clear stale layer after move or focus loss |
| OVR-005 | P1 | BLOCKED | W-FLOW-08 | Voice correction of active A to B overlay still needs integration |
| OVR-006 | P0 | PARTIAL | W-OVERLAY-01, **Editor** | Click-through, focus and Stop removal passed after fixes. Other displays pending |
| PRV-001 | P0 | PARTIAL | W-CONFIG-01 | Verify model, account and endpoint labels |
| PRV-002 | P0 | PARTIAL | UX-19, E-GATE-01 | Synthetic Responses and PNG schema tested. Verify actual model behavior |
| PRV-003 | P0 | PARTIAL | E-GATE-01 | Go metadata only. Inference disabled pending independent clearance |
| PRV-004 | P1 | PARTIAL | E-GATE-01 | Protocol adapters tested offline. Real services unverified |
| PRV-005 | P0 | PARTIAL | UX-08, **Panel** | Denied stream and stopped vision before approval. Both stayed unverified |
| PRV-006 | P0 | PARTIAL | W-CONFIG-01 | Replace or delete vault entry, check persistence |
| PRV-007 | P0 | PARTIAL | UX-08 | Reject unverified vision without fallback |
| PRV-008 | P1 | MOCK ONLY | W-CONFIG-01 | Reasoning option checks only. No model speed selector |
| PRV-009 | P0 | PARTIAL | UX-16 | Validate usage and spending limits including missing data |
| PRV-010 | P1 | PARTIAL | E-FAIL-01 | Fail closed on provider errors and resume explicitly |
| PRV-011 | P0 | PARTIAL | I-PROV-01 | SSE and non-stream cancellation on loopback. Exercise live errors separately |
| PER-001 | P0 | PARTIAL | I-PERM-01, C4, **Panel, Editor** | Declined stream prompt and editor permission independently. Other grants pending |
| PER-002 | P0 | PARTIAL | I-PERM-02, C1 | Bind proposal, purpose, destination, target and expiry |
| PER-003 | P0 | PARTIAL | UX-07, C4, **Editor** | Two masked frame reviews in scripted loop. Confirm external payload separately |
| PER-004 | P1 | MOCK ONLY | UX-14, C4 | Grant and mask tests only. Panel permits one reviewed frame at a time |
| PER-005 | P0 | PARTIAL | I-PRIV-01 | Block protected content and test synthetic secrets |
| PER-006 | P0 | PARTIAL | UX-17, C1 | Manual handoff for unsupported consequences |
| PER-007 | P0 | PARTIAL | W-UAC-01 | Refuse finance, credentials and elevation |
| PER-008 | P0 | NOT IMPLEMENTED | E-COORD-01 | Bind external recipient, scope and exact reply |
| PER-009 | P0 | PARTIAL | UX-11, C2 | Reject forged approval from provider or page |
| PER-010 | P0 | PARTIAL | I-PRIV-01 | Inspect memory lifecycle and disk canaries |
| PER-011 | P0 | PARTIAL | UX-19 | Review foreground request flags, no storage guarantee and disclosure in GUI |
| PER-012 | P1 | DEFERRED | W-LIFE-01 | Persistent replay remains outside enabled scope |
| SAF-001 | P0 | PARTIAL | I-STOP-01, C3, **Panel, Editor** | Stopped pending vision approval and active guidance. Timing unmeasured |
| SAF-002 | P0 | PARTIAL | W-STOP-01, C3 | Stop during a stalled GUI or request |
| SAF-003 | P1 | PARTIAL | UX-04, C2 | Check physical interruption during held input |
| SAF-004 | P0 | PARTIAL | W-FOCUS-01, C1, **Input, Editor** | Decoy focus blocked capture and further action |
| SAF-005 | P0 | PARTIAL | I-STUCK-01, C3 | Refuse replacement before cleanup proof |
| SAF-006 | P1 | PARTIAL | UX-10, C2 | Cancel current intent, discard clip, end job or revise intent independently |
| SAF-007 | P0 | PARTIAL | UX-05, C3, **Editor** | Interrupted typing reported possible partial effects without retry |
| JOB-001 | P0 | PARTIAL | I-QUEUE-01, C1, **Panel** | Queue add, remove and End cleared drafts. Active switch pending |
| JOB-002 | P1 | PARTIAL | UX-10, C3 | Delay switch while previous worker is stalled |
| JOB-003 | P1 | PARTIAL | W-STEP-01, **Editor** | Wait paused on decoy focus without stealing focus back |
| JOB-004 | P1 | PARTIAL | W-FLOW-07 | Verify delayed synthetic coordination |
| JOB-005 | P0 | PARTIAL | UX-17, C1 | Deny unsupported external communication |
| JOB-006 | P1 | PARTIAL | UX-03, C2 | Check corrected job history, fresh permission and failed read-back |
| JOB-007 | P0 | PARTIAL | W-LIFE-01, C3 | Restart idle with no active grants or replay |
| WEB-001 | P0 | PARTIAL | W-FLOW-01, E-DISPLAY-01 | Verify Settings read-only against actual display |
| WEB-002 | P0 | BLOCKED | UX-18, W-FLOW-04, **Editor** | Exact blank test editor edits. Real Notepad restore and multiple tabs untested |
| WEB-003 | P0 | PARTIAL | W-FLOW-05, **Files** | Three visible PDFs out of five items. All hashes unchanged. Offscreen inventory untested |
| WEB-004 | P1 | PARTIAL | W-FLOW-06, E-WEB-01, **Web** | Exact source, date and price. Unavailable page failed closed. Autonomous traversal pending |
| WEB-005 | P1 | NOT IMPLEMENTED | E-WEB-01 | Require separate search capability and query consent |
| WEB-006 | P1 | PARTIAL | W-FLOW-08 | Guide corrections followed by authorized action |
| WEB-007 | P1 | BLOCKED | G5 | Owner-authorized research, coordination and spoken guidance |
| QAL-001 | P0 | PARTIAL | G3 | Provider elapsed time only. Full stage trace and percentiles missing |
| QAL-002 | P1 | BLOCKED | G3 | Measure panel, acknowledgement and transcript latency |
| QAL-003 | P1 | BLOCKED | G3 | Measure first useful feedback and vision step latency |
| QAL-004 | P0 | BLOCKED | W-STOP-01, C3 | Measure admission and confirmed release separately |
| QAL-005 | P1 | BLOCKED | UX-04 | Measure intervention delay from independent trace |
| QAL-006 | P0 | PARTIAL | UX-16, C4 | Check request, queue, time and payload limits |
| QAL-007 | P1 | BLOCKED | G3 | Run 30-minute mixed-session stability exercise |
| QAL-008 | P0 | PARTIAL | UX-13 | Verify actionable errors without leaking payloads |
| QAL-009 | P1 | BLOCKED | G2 | Compare authorized Luna and Terra workflows |
| REL-001 | P0 | PARTIAL | G0, W-ENV-01, **Panel** | Locked x64 executable ran non-elevated. Clean machine reproduction pending |
| REL-002 | P0 | PARTIAL | W-ENV-01, **Panel** | Recorded host and primary fixture. Hardware and mixed DPI evidence incomplete |
| REL-003 | P1 | DEFERRED | G6 | Distribution withheld pending owner decision |
| REL-004 | P0 | PARTIAL | G0, C1, **Panel, Input, Editor** | Integrated executable and targeted synthetic checks exercised. Broader Windows coverage pending |
| REL-005 | P0 | BLOCKED | G6 | Inventory dependencies, advisories, secrets and consent storage |
| REL-006 | P1 | PARTIAL | G6 | Validate Thai and English instructions with fresh setup |
| REL-007 | P0 | PARTIAL | G0, G6, **Panel, Input, Editor, Files, Web** | Offline and synthetic Windows evidence separated. Provider and human gates open |
