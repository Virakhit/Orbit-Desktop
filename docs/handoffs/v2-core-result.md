# Orbit v2 · C1 runtime and integration result

**Waiting for adapter handoffs and integration.** The isolated C1 build is runnable. The baseline GUI still owns one Pending slot and the existing single-utterance voice path. There is no end-to-end live collaboration claim. No real desktop, provider or account access was exercised.

## Source and handoff status

Worktree `C:\Users\verak\Desktop\orbit-v2-c1-core`, local branch `orbit/v2-c1-core`. Verified clean master and its HEAD before creating the sibling. The common base `a3e2201521d4ae8c7c6306e5f600ad5cc9e3e753` directly follows implementation `f4e37f1122369abc03e4154d1392888388142435`. No merges into master, remote operations, uploads or publishing.

| C1 commit | Scope |
|---|---|
| `4e7930371909d1bf3ddbb1fb4abbcca8b32a537f` | [Contract and 122-ID inventory](v2-core-contract.md), frozen before runtime edits |
| `9a3f0401a97d234c3038c01560f928f3fc2f9802` | Coordinator, child cancellation, native target and two production action routes |
| `dc189630e7dc7c2033588b904614135e5f62ebf0` | Tested code, scope and cancellation fixes, 24 new tests |
| This document | Evidence and matrix only |

At the first post-build inspection the three adapter refs still pointed at the common base. UX code arrived as `494f327`. The ancestry and whitespace checks passed and the five changed paths were confined to src/desktop/marks.rs, src/desktop/ui.rs, src/desktop/ui/panel.rs, src/desktop/ui/presentation.rs and src/overlay.rs. This was an ownership check only. No handoff was present on that ref at inspection. The full UX review and merge follow the three adapters. No lane files were copied from another checkout.

| Review order | Ref | Gate before integration |
|---|---|---|
| 1 | `orbit/v2-d1-provider` | Check owned diff, handoff, exact provider/model, capability probes, cancellation, bounded wire parsing, usage and retention |
| 2 | `orbit/v2-d2-windows` | Check owned diff, target lifetime, protected surfaces, hit test, physical intervention, release and independent evidence |
| 3 | `orbit/v2-d3-voice` | Check owned diff, clip ownership, capture and ASR separation, explicit destination consent, playback and positive release |
| 4 | C1 | Review requested dependencies and module registrations, reconcile types on this branch only, rerun G0 |
| 5 | `orbit/v2-c2-ux` | Review owned diff and handoff, connect stamped controls, serialized approvals and cleanup lock, then integration smoke |

For each incoming ref use `git merge-base --is-ancestor a3e2201 <ref>`, `git diff --name-status a3e2201...<ref>`, read its handoff with `git show`, inspect the full diff, then integrate only the reviewed SHA. No new crates, features, Cargo files, library root declarations or other-lane changes required for C1 alone. Incoming requests remain unknown. Historical [plan](../TEST_PLAN.md), [ledger](../REQUIREMENT_STATUS.md), [acceptance](../ACCEPTANCE.md) and [requirements](../../REQUIREMENTS.md) unchanged.

## Exact source diff

Reproduce the source and frozen contract with `git diff --binary a3e2201 dc18963`. The complete lane diff including this file is `git diff --binary a3e2201 orbit/v2-c1-core` at delivery. Source and contract total 1,941 additions and 68 deletions.

| File | + | − | Change |
|---|---:|---:|---|
| docs/handoffs/v2-core-contract.md |108|0| Additive integration interfaces |
| src/desktop/core_live.rs |582|0| Session state, policy, stamps, cleanup and single dispatch |
| src/desktop/core_native.rs |77|0| Process birth and identity checks, worker overlay presence check |
| src/desktop/core_tests.rs |528|0| Offline regression and race tests |
| src/desktop/core_workers.rs |283|0| Bounded worker slots, permissions, progress and preview masks |
| src/desktop/mod.rs |2|0| Register core_live and core_native |
| src/desktop/session.rs |206|45| Guard local and model routes, spawn observation and provider work, read back text |
| src/desktop/worker.rs |147|20| Own job lifecycle, correction, Display and uncertainty |
| src/main.rs |1|1| Expose binary desktop module for additive contract |
| src/runtime.rs |7|2| Parent-linked cancellation token |
| docs/handoffs/v2-core-result.md |new|0| This handoff |

## Interfaces and behavior

The exact shared types, events and coordinator methods are in [the freeze](v2-core-contract.md). The coordinator is a shared static reference. Worker threads clone cancellation tokens. Existing JobUi, Message, Choice, Step, Scope, Driver, Request, Runtime and voice signatures remain intact. Additional methods beyond the freeze follow.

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
```

- One process-local session, one active job, one input owner. One scoped thread per mic, ASR, observation or provider lane at a time. A 32-entry event ring rejects saturated progress. Control state is queried independently. Stop propagates through parent tokens without needing a free queue slot. Scoped joins prevent replacement while a worker stalls.
- Only trusted owner code creates permission receipts after approval. Local binding authorizes rechecks of one target. Existing Display permissions and UIA checks remain additional requirements. A full proposed action binds its current stamp and process identity. The owner consumes one grant, rechecks target and executes one call. Independent Settings page reads or exact editor text are required to confirm. Pixel changes alone terminate as uncertain. There is no automatic retry of an ambiguous action.
- The owner chose conservative defaults of 180 seconds per job and 30 seconds per issued control grant. Speech is display-only pending review. A correction invalidates the old token, advances intent and epoch, carries a prior effect count and possible send warning, asks for confirmation, and requires a fresh target and permissions. Uncertain input blocks automatic replanning. Pause and takeover cancel the current intent. Stop ends admission. Mute cancels audio lanes only. Revoke stops the active job.
- Capture, one-shot remote image, text, microphone, audio destination, annotation and input are distinct. The masked continuous helper only prepares a same-scope frame for review under a current stamp. It requires opt-in and a masked full-window BGRA preview. It sends nothing. Changed observations require new authority. No automatic video, cross-window grants, autonomous external replies, payment, shell, privilege or fallback paths were added.
- Native input release retains the driver’s bounded cleanup attempts. The coordinator locks on unconfirmed release, observed remaining worker overlay, worker panic or mic worker error. The last case is deliberately conservative until the voice adapter supplies explicit release evidence. Already admitted OS and network operations may have taken effect. Stop cannot recall them.

## Verification

23 December 2026, Windows x64 Core 26H2 build 26300.10251, th-TH, Rust 1.100.1 x86_64-pc-windows-msvc. No physical display layout, microphone, account or provider was sampled. Synthetic fixtures are in the pinned source. Test output stays in the isolated ignored target directory. The unsigned executable at `target\release\orbit-desktop.exe` is 2,950,656 bytes. SHA-256 `2727CFF4D0522485331BD2657D043246850EFB6CAD3C9C7B3597B2CB57DADBA0`. It was built without launching the GUI.

```powershell
$env:CARGO_TARGET_DIR = 'C:\Users\verak\Desktop\orbit-v2-c1-core\target'
$env:CARGO_NET_OFFLINE = 'true'
cargo fmt --all -- --check
cargo clippy --offline --locked --release --all-targets -- -D warnings
cargo build --release --locked --offline
cargo test --release --locked --offline
cargo test --release --offline --locked --bin orbit-desktop core_live
cargo test --release --locked --offline --bin orbit-desktop desktop::services::tests::mock_cancel_in_flight -- --ignored --exact
git diff --check a3e2201 HEAD
```

| Check | Result | Evidence boundary |
|---|---|---|
| Common implementation before code edits | PASS | 167 library + 18 binary + 120 integration = 305, plus 1 doctest. 6 ignored |
| Regression-first checks | Expected failures observed | Initially missing coordinator and request APIs. Later red tests caught off-target Display coordinates, superseded transport, speech during dispatch, wrong preview size, read-only promotion and mic cleanup |
| Format, Clippy with warnings denied, locked build | PASS | Only C1-owned Rust files were formatted with skip_children |
| Full offline suite at dc18963 | PASS | 167 library + 42 binary + 120 integration = 329, plus 1 doctest. 6 ignored. Compared all 306 earlier passing test names, none lost |
| Filtered coordinator suite | PASS 24/24 | Included in the 329. Synthetic targets, synthetic transcripts and threads |
| Exact ignored loopback cancellation | PASS 1/1 | Separate mock on 127.0.0.1 port 0, no keys or external service. Excluded from default count |
| Real Windows and live models | NOT RUN | Four interactive ignored tests and the billable Go probe stayed unrun. No Luna, Terra or other live requests, no installer or human trial |

### Core test groups

All names refer to [core_tests.rs](../../src/desktop/core_tests.rs). Existing U/I suites still cover their original assertions. W/E and UX scenario IDs below are targets, not passes.

- **C1** covers reused handles, wrong action, stale stamp, point bounds, read-only promotion, one-shot desktop edit, expiry, restart and lost grants.
- **C2** covers takeover during dispatch, correction with late responses, speech before and during input, stale transport and forged events.
- **C3** covers failed release, Stop during a prompt, Stop over correction, parent cancellation, worker panic, mic errors and stalled queue switching.
- **C4** covers simultaneous worker lanes, saturation, mute, mismatched destination, revocation, masked preview and mismatched continuous source.

## Remaining integration and validation

The legacy UI still uses its original message sender and active-worker slot. It must wire the new control methods and poll the event ring. Production capture and model work use the new slots on the generic path. Display still owns its thread-affine COM runtime. Mic and ASR concurrency has synthetic coverage only. Explicit live controls, final-transcript review in the shared job, TTS interruption, contextual replanning beyond a fresh reviewed goal, actual account identity binding, automatic adaptive sampling, continuous egress and cost ceilings remain gaps. Queue drafts remain in memory. Restart tests use a new coordinator, not a forced OS crash. Polling user activity does not establish a latency guarantee or eliminate a native race after the last check. The core cannot prove device release or the state of a remote service from cancellation alone.

After the listed merges, rerun the locked smoke suite. Serialize opt-in Windows trials, one fixture and one desktop owner at a time. Start with synthetic windows and Stop, then local Display, blank editor and interruption, Explorer and browser fixtures, annotation, queue and voice. Use isolated profiles and independent resets. Record actual evidence, failures and any persistent effects. Separately obtain permission for a chosen provider, destination, data and cost before any probe. Run authorized Luna and Terra probes separately before considering live E2E. No trial or release approval is inferred.

## v2 trace matrix

All 122 IDs and priorities matched the common base. This snapshot counts 80 PARTIAL, 5 MOCK ONLY, 23 BLOCKED, 12 NOT IMPLEMENTED and 2 DEFERRED. None are marked fully verified for this build. Status describes the whole requirement at C1, with partial credit for baseline code and mock coverage. PARTIAL includes untested native code. MOCK ONLY covers synthetic evidence. BLOCKED requires an unavailable integration, environment or authorization. NOT IMPLEMENTED and DEFERRED have no pass claim. See the pinned [requirements](../../REQUIREMENTS.md) for the full criteria and UX/G gates and the [test plan](../TEST_PLAN.md) for U/I/W/E definitions.

| Requirement | Priority | Status | Check | Assertion or remaining proof |
|---|---|---|---|---|
| SES-001 | P0 | PARTIAL | W-UI-01, UX-01 | Start idle and recall panel without capture |
| SES-002 | P0 | PARTIAL | W-LIFE-01, C3 | End one job then quit with workers drained |
| SES-003 | P0 | PARTIAL | UX-05, C3 | Match state and reason to actual pending cleanup |
| SES-004 | P1 | BLOCKED | UX-03, UX-20 | Keep voice and typing in a timed live session |
| SES-005 | P1 | PARTIAL | W-UI-01 | Minimize and restore without losing Stop |
| SES-006 | P0 | PARTIAL | W-LIFE-01, C3 | Quit warning and restart with no old work |
| SES-007 | P1 | PARTIAL | W-CONFIG-01 | Restore preferences without opening media |
| UX-001 | P0 | PARTIAL | W-UI-01 | Run Display and inspect permissions in GUI |
| UX-002 | P1 | PARTIAL | UX-01 | Compact positioning and accessible status |
| UX-003 | P1 | MOCK ONLY | UX-05, C4 | Show incremental text while rejecting partial commands |
| UX-004 | P1 | NOT IMPLEMENTED | W-INPUT-01 | Display independent action cursor and opacity |
| UX-005 | P1 | NOT IMPLEMENTED | W-CONFIG-01 | Adjust action timing independent of inference |
| UX-006 | P1 | NOT IMPLEMENTED | W-UI-01 | Change presentation and clear marks without editing source |
| UX-007 | P0 | PARTIAL | W-UI-01 | Keyboard focus, contrast, shortcut conflicts and reader output |
| UX-008 | P1 | BLOCKED | UX-12 | Reposition across monitors without occlusion |
| UX-009 | P0 | PARTIAL | UX-13 | Separate read-back, interpretation and uncertainty |
| UX-010 | P1 | NOT IMPLEMENTED | W-CONFIG-01 | Delete instructions and reject attempts to expand rights |
| CMD-001 | P0 | BLOCKED | E-DISPLAY-01 | Three Thai and English phrasings against changed facts |
| CMD-002 | P0 | PARTIAL | I-LOOP-03 | Ask on ambiguous target and respect constraints |
| CMD-003 | P0 | PARTIAL | UX-06, C1 | Prevent read-only promotion |
| CMD-004 | P1 | PARTIAL | UX-03 | Repeated follow-ups with target change |
| CMD-005 | P1 | PARTIAL | UX-03, C2 | Correct pending work and re-observe verified effects |
| CMD-006 | P1 | MOCK ONLY | UX-09, C2 | No dispatch before final reviewed speech |
| CMD-007 | P0 | PARTIAL | UX-09 | Reject silence and ambiguous intent |
| CMD-008 | P0 | PARTIAL | I-QUEUE-01 | Clear context without inheriting grants |
| CMD-009 | P1 | PARTIAL | UX-06, C1 | Require new target consent before second phase |
| VIS-001 | P0 | PARTIAL | W-CAP-01, C1 | Detect HWND reuse, process birth and DPI changes |
| VIS-002 | P0 | PARTIAL | W-FLOW-01 | Compare visible value with independent UIA evidence |
| VIS-003 | P1 | NOT IMPLEMENTED | UX-14 | Apply adaptive cadence and frame byte limits |
| VIS-004 | P1 | PARTIAL | UX-14 | Label sampled transport and verify bounds |
| VIS-005 | P0 | PARTIAL | UX-12, C1 | Expire observations and reject late frames |
| VIS-006 | P0 | PARTIAL | W-FLOW-01 | Refuse ambiguous monitor selection |
| VIS-007 | P1 | BLOCKED | W-DISP-02, W-DISP-03 | Negative coordinates, DPI and hot plug |
| VIS-008 | P0 | PARTIAL | W-UAC-01 | Block protected capture, elevation and occlusion |
| VIS-009 | P1 | PARTIAL | W-FOCUS-01, C2 | Drop proposal on intervention and rebind |
| VIS-010 | P0 | PARTIAL | UX-14, C4 | Indicate capture and immediately revoke |
| ACT-001 | P0 | PARTIAL | I-LOOP-01, C1 | Run one proposal through policy and verification |
| ACT-002 | P0 | PARTIAL | U-INPUT-01, C1 | Malformed step, target, stamp and coordinates |
| ACT-003 | P0 | PARTIAL | W-INPUT-01 | Verify mouse, key, drag and Unicode against fixture |
| ACT-004 | P0 | PARTIAL | W-FOCUS-01, C1 | Recheck focus, hit and monitor before dispatch |
| ACT-005 | P1 | BLOCKED | W-STEP-01 | Navigate an unfamiliar workflow with semantic checks |
| ACT-006 | P0 | PARTIAL | UX-13, C1 | Reject animation-only evidence |
| ACT-007 | P0 | PARTIAL | I-STEP-01, C3 | Bound waits and avoid duplicate uncertain actions |
| ACT-008 | P1 | BLOCKED | UX-06 | Rebind across authorized apps |
| ACT-009 | P0 | PARTIAL | U-INPUT-01 | Unsupported shell and script actions must fail |
| ACT-010 | P1 | PARTIAL | UX-06, C1 | Guide requires new authorization before Act |
| ACT-011 | P0 | PARTIAL | UX-13, C3 | Report verified and uncertain effects separately |
| VOI-001 | P0 | PARTIAL | W-AUDIO-01 | Default mic off and explicit toggle only |
| VOI-002 | P0 | PARTIAL | I-AUDIO-01, C3 | Bound capture and confirm cleanup |
| VOI-003 | P0 | BLOCKED | W-AUDIO-01 | Verify local ASR device, endpoint and language |
| VOI-004 | P0 | BLOCKED | W-AUDIO-02, C4 | Confirm exact cloud audio destination and cost |
| VOI-005 | P1 | MOCK ONLY | UX-20, C4 | Mute active audio lanes independently |
| VOI-006 | P1 | MOCK ONLY | UX-15, C2 | Barge in with partial and final speech |
| VOI-007 | P1 | BLOCKED | UX-15 | Verify interruptible playback and matching text |
| VOI-008 | P1 | NOT IMPLEMENTED | UX-20 | Test duplex capability or disclose staged pipeline |
| VOI-009 | P0 | PARTIAL | UX-09 | Review uncertain transcript without saving raw audio |
| OVR-001 | P0 | PARTIAL | W-OVERLAY-01 | Check six primitives without document edits |
| OVR-002 | P1 | NOT IMPLEMENTED | W-OVERLAY-01 | Tie action explanation to live marker |
| OVR-003 | P1 | NOT IMPLEMENTED | W-OVERLAY-01 | Edit several marks and remove one |
| OVR-004 | P0 | PARTIAL | W-OVERLAY-01 | Clear stale layer after move or focus loss |
| OVR-005 | P1 | BLOCKED | W-FLOW-08 | Correct A to B by voice |
| OVR-006 | P0 | PARTIAL | W-OVERLAY-01 | Confirm click-through, Stop and layer removal |
| PRV-001 | P0 | PARTIAL | W-CONFIG-01 | Verify model, account and endpoint labels |
| PRV-002 | P0 | BLOCKED | UX-19, E-GATE-01 | Strict Responses contract and model-specific probe |
| PRV-003 | P0 | BLOCKED | E-GATE-01 | Verify service permission before Go inference |
| PRV-004 | P1 | BLOCKED | E-GATE-01 | Distinguish local and Anthropic protocols |
| PRV-005 | P0 | PARTIAL | UX-08 | Separate readiness by capability and destination |
| PRV-006 | P0 | PARTIAL | W-CONFIG-01 | Replace or delete vault entry, check persistence |
| PRV-007 | P0 | PARTIAL | UX-08 | Reject unverified vision without fallback |
| PRV-008 | P1 | NOT IMPLEMENTED | W-CONFIG-01 | Verify model speed independently |
| PRV-009 | P0 | PARTIAL | UX-16 | Validate usage and spending limits including missing data |
| PRV-010 | P1 | PARTIAL | E-FAIL-01 | Fail closed on provider errors and resume explicitly |
| PRV-011 | P0 | PARTIAL | I-PROV-01 | Cancel bounded response and reject redirects or bad schema |
| PER-001 | P0 | PARTIAL | I-PERM-01, C4 | Deny each capability independently |
| PER-002 | P0 | PARTIAL | I-PERM-02, C1 | Bind proposal, purpose, destination, target and expiry |
| PER-003 | P0 | PARTIAL | UX-07, C4 | Validate redaction and one-shot preview |
| PER-004 | P1 | MOCK ONLY | UX-14, C4 | Opt in to masked continuous scope and revoke |
| PER-005 | P0 | PARTIAL | I-PRIV-01 | Block protected content and test synthetic secrets |
| PER-006 | P0 | PARTIAL | UX-17, C1 | Manual handoff for unsupported consequences |
| PER-007 | P0 | PARTIAL | W-UAC-01 | Refuse finance, credentials and elevation |
| PER-008 | P0 | NOT IMPLEMENTED | E-COORD-01 | Bind external recipient, scope and exact reply |
| PER-009 | P0 | PARTIAL | UX-11, C2 | Reject forged approval from provider or page |
| PER-010 | P0 | PARTIAL | I-PRIV-01 | Inspect memory lifecycle and disk canaries |
| PER-011 | P0 | BLOCKED | UX-19 | Check store policy, foreground and retention disclosure |
| PER-012 | P1 | DEFERRED | W-LIFE-01 | Persistent replay remains outside enabled scope |
| SAF-001 | P0 | PARTIAL | I-STOP-01, C3 | Close capture and action admission on Stop |
| SAF-002 | P0 | PARTIAL | W-STOP-01, C3 | Stop during a stalled GUI or request |
| SAF-003 | P1 | PARTIAL | UX-04, C2 | Check physical interruption during held input |
| SAF-004 | P0 | PARTIAL | W-FOCUS-01, C1 | Invalidate stale approvals on focus change |
| SAF-005 | P0 | PARTIAL | I-STUCK-01, C3 | Refuse replacement before cleanup proof |
| SAF-006 | P1 | PARTIAL | UX-10, C2 | Distinguish pause, mute, Stop and correction |
| SAF-007 | P0 | PARTIAL | UX-05, C3 | Retain delivery uncertainty after Stop |
| JOB-001 | P0 | PARTIAL | I-QUEUE-01, C1 | Enforce single dispatcher with ephemeral queue |
| JOB-002 | P1 | PARTIAL | UX-10, C3 | Delay switch while previous worker is stalled |
| JOB-003 | P1 | PARTIAL | W-STEP-01 | Bound wait without focus theft |
| JOB-004 | P1 | PARTIAL | W-FLOW-07 | Verify delayed synthetic coordination |
| JOB-005 | P0 | PARTIAL | UX-17, C1 | Deny unsupported external communication |
| JOB-006 | P1 | PARTIAL | UX-03, C2 | Keep verified progress when intent changes |
| JOB-007 | P0 | PARTIAL | W-LIFE-01, C3 | Restart idle with no active grants or replay |
| WEB-001 | P0 | PARTIAL | W-FLOW-01, E-DISPLAY-01 | Verify Settings read-only against actual display |
| WEB-002 | P0 | BLOCKED | UX-18, W-FLOW-04 | Fresh blank editor only, exact unsaved text |
| WEB-003 | P0 | PARTIAL | W-FLOW-05 | Visible PDF inventory and unchanged files |
| WEB-004 | P1 | PARTIAL | W-FLOW-06, E-WEB-01 | Compare fixture facts, then primary source traversal |
| WEB-005 | P1 | NOT IMPLEMENTED | E-WEB-01 | Require separate search capability and query consent |
| WEB-006 | P1 | PARTIAL | W-FLOW-08 | Guide corrections followed by authorized action |
| WEB-007 | P1 | BLOCKED | G5 | Owner-authorized research, coordination and spoken guidance |
| QAL-001 | P0 | NOT IMPLEMENTED | G3 | Instrument separate stage timings |
| QAL-002 | P1 | BLOCKED | G3 | Measure panel, acknowledgement and transcript latency |
| QAL-003 | P1 | BLOCKED | G3 | Measure first useful feedback and vision step latency |
| QAL-004 | P0 | BLOCKED | W-STOP-01, C3 | Measure admission and confirmed release separately |
| QAL-005 | P1 | BLOCKED | UX-04 | Measure intervention delay from independent trace |
| QAL-006 | P0 | PARTIAL | UX-16, C4 | Check request, queue, time and payload limits |
| QAL-007 | P1 | BLOCKED | G3 | Run 30-minute mixed-session stability exercise |
| QAL-008 | P0 | PARTIAL | UX-13 | Verify actionable errors without leaking payloads |
| QAL-009 | P1 | BLOCKED | G2 | Compare authorized Luna and Terra workflows |
| REL-001 | P0 | PARTIAL | G0, W-ENV-01 | Locked x64 build and standard-user execution |
| REL-002 | P0 | PARTIAL | W-ENV-01 | Record tested environment and compatibility limits |
| REL-003 | P1 | DEFERRED | G6 | Distribution withheld pending owner decision |
| REL-004 | P0 | PARTIAL | G0, C1 | Exercise shared policy and actual adapter integration |
| REL-005 | P0 | BLOCKED | G6 | Inventory dependencies, advisories, secrets and consent storage |
| REL-006 | P1 | PARTIAL | G6 | Validate Thai and English instructions with fresh setup |
| REL-007 | P0 | PARTIAL | G0, G6 | Keep offline, Windows, provider and human evidence distinct |
