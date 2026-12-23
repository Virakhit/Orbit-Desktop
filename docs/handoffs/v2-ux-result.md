# C2 · Native Live companion and visual guidance

Branch `orbit/v2-c2-ux` · worktree `../orbit-v2-c2-ux` · local implementation `494f327`. Started clean at `a3e2201521d4ae8c7c6306e5f600ad5cc9e3e753` on top of `f4e37f1122369abc03e4154d1392888388142435`. Read the C1 freeze at `4e79303` and examined coordinator source at `9a3f040` via local Git objects. Built independently against the common parent. No merges, root module edits, dependency changes, external calls or interactive trials.

## What's usable on this branch

- `src/desktop/ui.rs` retains the original Win32 entry point, Settings Display sample, JobUi worker, tray, shortcut collision handling, credential adapter, one-clip recording and separate decisions. Left-click tray toggles the view. Right-click requests Stop. Esc stops locally. Global Stop still uses the existing Emergency object.
- `src/desktop/ui/panel.rs` lays out one window in full or compact form. Start Live creates an in-memory session with a clock. Opening the panel, switching text/voice, moving or starting Live starts no capture, inference or mic. End clears session drafts and queue after confirmed cleanup. Mute disarms listening and discards an active clip. It leaves an unrelated worker alone. Settings provides colors, font sizes, marker appearance, action pace preference, provider tests and shortcuts. Move cycles top center, right middle and corners on the current work area. Drag the caption for manual placement.
- `src/desktop/ui/presentation.rs` projects state separately from worker text. One v1 receiver per job, one-shot reply, prompt generation, edited-command checks, stop token, cleanup lock and bounded display deltas. Partial speech never becomes a command. Pause saves a task and last status. Resume, Edit, Switch and Correct load a draft for review. Run explicitly starts again with fresh permissions. Check prior effects first. Voice corrections use Pause to speak, one new approved clip and transcript review. No automatic replay or durable history.
- Initial local capture, remote image, microphone, clip destination and action review stay distinct. Select two preview corners, use thirds or enter two inclusive source-pixel corners as `x1 y1 x2 y2` and choose Mask pixels. Downscaled selections cover both far edges. The UI only replies with the reviewed frame. A pending first corner, unapplied coordinate input or unpainted preview blocks Send once. During a Live image review the separate continuous-sharing review shows destination, scope, masks and cost caveats. The baseline worker has no continuous grant. It remains per frame.
- `src/overlay.rs` adds a physical-pixel collection scoped by job, revision, HWND, display, DPI and bounds. A scope mismatch retires the entire collection. `src/desktop/marks.rs` draws native GDI layers and rechecks window identity, topology, frame equality and cancellation. The panel can cycle the main cue, pointer and badge, hide/show or remove one and clear all without clearing context. Drawing clips around Orbit and the panel tries to move away from a covered marker. Actual hit-through, focus and clipping still need Windows evidence.

## C1 integration requests in order

Keep C1's provider, Windows and voice reconciliation first. Merge C2 last. All new modules are children of the owned UI module. No Cargo features or packages required. All baseline public signatures and v1 enum variants remain intact.

1. Keep `worker::Message::Ask` and the existing per-job reply sender authoritative for review. Continue routing UI decisions to the coordinator for policy, freshness, target, capability, cost and dispatch checks. UI status, acknowledgements, markers and streamed text never authorize anything. `Outcome.safe` is cleanup evidence only. Preserve the root StopToken and the worker join even if a terminal event arrives early. The GUI also requires `Guidance::released()` before admitting a replacement.
2. Register the nonblocking event reader before `ui::run()` using `ui::POLL_LIVE.set(callback)`. No handler is installed on the base. Return one current snapshot stamp, dequeued stamp and projected event per call. Read the snapshot after dequeue. Discard envelopes without a matching current snapshot. UI checks all stamp fields and the active job, at most 32 events per tick. Use the numeric session and job IDs from C1. Do not compare a UI generation to a core epoch. V1 prompts still arrive through the worker. Fold typed target/control and operation into a concise, non-sensitive proposal label. Keep arguments and exact effects in the separate full review. Wire mute, pause, takeover and same-job correction to C1's existing coordinator at integration. Today corrections cancel and switch to review after cleanup. C1 needs to reconcile same-job replan before enabling that behavior.

```rust
// desktop::ui::presentation, visible to desktop
struct Stamp { session:u64, job:u64, intent:u64, observation:u64, epoch:u64 }
enum State { Idle, Listening, Transcribing, Understanding, Observing, Planning,
    Approval, Executing, Verifying, Waiting, Paused, UserTakeover, Stopping,
    Stopped, Failed, Completed, Review }
enum Event { State(State), PartialTranscript(String), FinalTranscript(String),
    TextDelta(String), ObservationReady, ProposalReady(String), ApprovalNeeded,
    UserTakeover, Correction, Pause, StopRequested, CleanupResult(bool) }
// desktop::ui
static POLL_LIVE: std::sync::OnceLock<fn() -> Option<(Stamp, Stamp, Event)>>;
enum ActionSpeed { Deliberate, Balanced, Fast }
fn action_speed() -> ActionSpeed
```

3. Driver should read `desktop::ui::action_speed()` at a safe boundary and map the preference to its checked pacing implementation. Balanced is the initial request. No driver timing, safety policy, provider or reasoning speed changes in this lane. Add a typed acknowledgement when applied. V1 usage remains in the actual worker result, cost unknown. Provide structured usage, evidence and capability classes to remove dependence on v1 status wording. No fabricated counters.
4. Worker-side drawing retains `Layer::draw(&Window, &Step) -> Fallible<Layer>` and `show(&Window, &Step, &ScreenFrame, &StopToken) -> Fallible<()>`. V1 calls show with one main cue plus the independent pointer and label. Route additional validated Draw proposals through show_many, up to six main cues from one observation. Provide a new validated batch for A→B on changed observations. The current worker still ends a single guide after at most eight seconds. The batch and separate action preview adapters need C1 callers. Use preview_action only for approved guidance on the same observed window, before final dispatch checks. It displays a short preview of a validated pointer action and never calls an input port. Key and Type have no trusted point. Keep these in textual review. Revalidate after the preview. Any new worker thread must inherit the same per-job Guidance via install on that worker. Do not share HWND ownership across threads.

```rust
// desktop::marks
fn show_many(window:&Window, steps:&[Step], frame:&ScreenFrame,
    stop:&StopToken) -> Fallible<()>
fn preview_action(window:&Window, scope:&agent::Scope, p:&Step,
    frame:&ScreenFrame, stop:&StopToken) -> Fallible<()>
// orbit_desktop::overlay
struct MarkScope { job:u64, revision:u32, window:WindowId, monitor:DisplayId,
    dpi:u32, bounds:Rect }
enum Mark { Shape(Annotation), Circle(Rect) }
// ScopedMarks methods
fn new(scope:MarkScope) -> Result<Self, OverlayError>
fn put(&mut self, scope:MarkScope, id:OverlayId, mark:Mark) -> Result<(), OverlayError>
fn hide(&mut self, id:OverlayId, hidden:bool)
fn remove(&mut self, id:OverlayId)
fn clear(&mut self)
fn visible(&self) -> impl Iterator<Item=(OverlayId, &Mark)>
```

5. For continuous review, leave this hook unset until C1 can bind a request to the exact active prompt, obtain a separate grant and signal activation, changes and revocation. The second explicit click can submit a review request only. The UI shows a sticky pending indicator when accepted. V1 has no active continuous state, sampling or transport. No grant is inferred from the request or a single-frame reply. The UI stamp on this hook is local, with observation set to the prompt generation. Source and purpose are display descriptions, not trusted identities. Coordinator must bind actual current target, region origin, purpose, model, endpoint, account, session, expiry, frame bounds, masks, cost and limits, enforce new review on any change and handle cancellation from the root token. Require verified active and revoked events and a sticky active disclosure before enabling repeated egress.

```rust
// desktop::ui::presentation
struct ShareScope { stamp:Stamp, source:String, destination:String, purpose:String,
    size:(u32,u32), masks:Vec<[u32;4]> } // left, top, exclusive right, exclusive bottom
// desktop::ui
static SHARE_REQUEST: std::sync::OnceLock<fn(&ShareScope) -> Fallible<()>>;
```

## Local evidence

PowerShell in the assigned worktree. `$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target/c2-ux'`, `$env:CARGO_NET_OFFLINE = 'true'`. No test ports or desktop fixtures. Regression tests preceded implementation. Initial compilations failed on missing scope, reducer, geometry and mask functions. The final voice-to-stream regression failed on a retained transcript before the fix.

| Command | Result |
|---|---|
| `cargo test --locked --offline --lib overlay::` | 28 passed, included in library total |
| `cargo test --lib --locked --offline` | 169 passed |
| `cargo test --locked --offline --bin orbit-desktop -- desktop::marks:: desktop::ui::` | 19 passed, 22 filtered out |
| `cargo fmt --all -- --check` | Passed. Applied rustfmt only to owned Rust files |
| `cargo clippy --all-targets --locked --offline -- -D warnings` | Passed |
| `cargo build --locked --offline` | Passed, debug binary only |
| `git diff --cached --check` | Passed for implementation |

Key offline tests include `stale_epoch_target_and_late_stream_cannot_mutate_next_task`, `coordinator_events_must_match_both_snapshot_and_active_job`, `single_pending_decision_cannot_cross_correction_or_repeat`, `queue_switch_requires_proof_and_new_stamp`, `voice_partials_are_replaceable_and_never_commands`, `final_voice_yields_to_text_and_worker_success_waits_for_cleanup`, `scope_expansion_or_mask_edit_cancels_continuous_request`, `stale_prompt_controls_do_not_authorize_another_frame`, `keyboard_masks_reject_partial_or_unbounded_coordinates`, `one_preview_pixel_masks_all_source_pixels_it_covers`, `preview_redaction_removes_pixels_from_encoded_payload`, `multiple_marks_share_one_observation_and_reject_mixed_revisions`, `move_dpi_revision_job_or_monitor_change_retires_every_id`, `replace_a_with_b_hide_remove_and_clear_independently`, `action_preview_is_draw_only_and_cannot_reuse_a_stale_point`, `transparent_layer_never_activates_or_receives_hits` and `keep_stop_visible_and_move_only_if_marker_is_obscured`. Style flags and geometry tests establish intent only.

## Traceability and open evidence

| Requirements | Status in C2 |
|---|---|
| SES-001–007 | Partial native lifecycle, session clock, idle entry, keyboard/tray, in-memory drafts, quit warning and cleanup. No persistent session defaults or automatic recovery. |
| UX-001–009 | Partial native UI. Streaming and takeover projection tested with synthetic events only. Action pacing, motion preview callers and structured evidence need C1. Windows accessibility, DPI and placement unverified. UX-010 custom instructions unimplemented. |
| OVR-001–006 | Collection and geometry unit verified. Native six shapes, marker, hide/remove/clear and stale checks compiled. Multi-step worker routing and spoken A→B pending. Blocking capture can delay cleanup. |
| PER-001–005, PER-010, PER-012 | Separate prompts, scoped review request, keyboard and arbitrary masks, no new persistence. Continuous authorization blocked. No automatic secret detection, storage audit or retention guarantee. PER-006–009 and PER-011 remain core/provider responsibilities. |
| SAF-001–007 | One-shot UI responses, emergency route, mute, pause, explicit draft review, interruption, partial effect warning and cleanup lock. Physical takeover, release, exact effects and dispatch exclusion require merged evidence. |
| JOB-001–003, JOB-006–007 | Queue, edit, reorder, manual switch and pause in RAM. No automatic checkpoint replay. Last status is not evidence of effects. |
| QAL-001–009 | Partial QAL-004, 006 and 008 through lockout, bounded projection and diagnostics. No latency, load, intervention, soak, cost or accuracy measurements. No performance claims. |

**Awaiting serialized opt-in Windows testing by C1.** No GUI launch, screenshots, global hotkey tests, capture, physical input, audio, live provider, credential access or account work in this lane. Re-run W-UI-01, W-CONFIG-01, W-LIFE-01, W-DISP-01 and W-FLOW-01, W-CAP-01/02, W-STOP-01, W-FOCUS-01, W-OVERLAY-01 and W-FLOW-08 on approved synthetic fixtures. Check tab order, Thai labels, large fonts, dark palette, collision warning, panel restoration, mark occlusion, click-through, target movement, dual DPI, preview edges, cleanup stalls and stale clicks. Voice and all E cases require separate approval.
