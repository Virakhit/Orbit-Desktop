# v2 Windows observation, structured action, and topology handoff

Lane **DEEPSEEK 2 — native Windows observation / general UI control / multi-monitor**.
Worktree `C:/Users/verak/Desktop/orbit-v2-d2-windows`, local branch `orbit/v2-d2-windows`,
common base `a3e2201521d4ae8c7c6306e5f600ad5cc9e3e753` (baseline implementation
`f4e37f1122369abc03e4154d1392888388142435`).
Implementation commit on this branch: `63fccaa` (+ this handoff commit).
Nothing was pushed, merged, installed, uploaded, or exercised on the live desktop from this lane.

## Verification status (honest levels)

| Level | What was done | Result |
|---|---|---|
| Unit/mock offline | Synthetic coordinate/topology, observation session, delivery ledger, intervention, inventory, translation, and UIA action state machine tests using deterministic mocks | **PASS** (counts below) |
| Compile/lint | `cargo check --locked --offline --all-targets`, `cargo clippy --locked --offline --all-targets -- -D warnings`, rustfmt check | **PASS** |
| Real Windows interactive observation/input (new native paths) | `native::observe`, `native::actions`, `Window::inventory`, `Driver::perform` against real HWND/UIA/Notepad/Explorer/Settings/multi-monitor | **NOT RUN by this lane** (compiled only; serialized opt-in steps below). No real-desktop ownership was taken. |
| Existing opt-in interactive tests | `synthetic_windows`, `editor_fixture`, `external_fixture`, `live_display` | **NOT RUN here**; kept ignored. Their historical results remain C1/baseline evidence only. |
| Physical multi-monitor / mixed DPI / hot-plug (ENV-B/C) | Not available or authorized in this lane | **BLOCKED / synthetic only**. Do not read synthetic topology tests as hardware evidence. |
| Live provider / network / audio / Notepad real E2E | Out of this lane | **NOT IMPLEMENTED / NOT RUN here**. |

No real desktop window was opened, captured, focused, or manipulated by these tests; the new
offline desktop tests only call pure helpers, mock state machines, and pre-dispatch guards that
return before any OS dispatch. Existing ignored interactive tests stayed ignored.

## Files changed (only owned paths)

| File | Change |
|---|---|
| `src/screen.rs` | Additive v2 observation metadata, topology revision/diff/tracker, frame validation/change signature, adaptive cadence, bounded live-observation session, redacted Debug, tests |
| `src/input.rs` | Additive v2 `ActionScope`, `DesktopAction` + validation/fingerprint, `DeliveryStatus`/`DispatchBlock`/`DispatchReport`, `DeliveryLedger`, `ActivitySnapshot`/`Intervention`/`InterventionWatch`, tests |
| `src/desktop/native.rs` | Internal typed `focus_issue` / `issue_message` / `capture_window_frame` refactor; existing `Capture` behavior and messages preserved; declares owned submodules `actions` and `observe` |
| `src/desktop/native/observe.rs` (new) | Read-only Windows observation adapter: verified window facts, scoped window/region/display pixels, bounded UIA tree, explicit unsupported/unknown/denied outcomes, activity sampling |
| `src/desktop/native/actions.rs` (new) | Scoped UIA action backend: mock-tested state machine + native UIA environment implementation with point-of-dispatch rechecks and semantic effect polling |
| `src/desktop/control.rs` | Additive `Window::scope`, `Window::inventory` (`Inventory`), `Driver::perform` (`DesktopAction` through the existing verified editor path with ledger), intervention baseline reuse, tests |
| `docs/handoffs/v2-windows-result.md` (new) | This handoff |

Unchanged by this lane: `src/desktop/settings.rs` and `src/desktop/notepad.rs` (audited; existing
Display guard, protected checks, blank-new-Notepad checks, one-tab check and no-save behavior were
left intact). No changes to `Cargo.toml`, `Cargo.lock`, `src/lib.rs`, `src/main.rs`,
`src/desktop/mod.rs`, runtime, authorization, agent schema, session, worker, emergency, UI, marks,
provider, voice, fixtures, `REQUIREMENTS.md`, `docs/TEST_PLAN.md`, `docs/ACCEPTANCE.md`, or
`docs/REQUIREMENT_STATUS.md`. No new dependencies or Cargo features were needed. The two new files
are declared as child modules inside owned `src/desktop/native.rs`, so C1 does not need to register
root modules.

## Audit of the baseline native seams

- **`control::Window` / `settings::Target`**: `Window::bind` already requires foreground focus on
  a non-elevated normal-integrity process, rejects dialogs (`#32770`), password edits, shells/terminals
  and self, records PID + process creation time (`born`) + HWND + monitor + layout + DPI, and
  `Window::current` re-binds and compares full equality. `Target` (Settings) separately verifies
  the Settings host/system-settings executable and rechecks its own identity/layout/rect. Both were
  preserved. New `Window::scope` only projects those already-verified fields into a comparison
  binding.
- **`native::Capture`**: previously window-only via `PrintWindow(`PW_RENDERFULLCONTENT`)` with
  focus/foreground/id/bounds/blank checks around it. Refactored internally to typed
  `capture_window_frame`; `ScreenObserver for Capture` keeps its public signature and maps typed
  issues back to non-sensitive static messages. No desktop `BitBlt` fallback was added to window
  capture. A separate `capture_desktop_rect` exists only for explicitly requested display/region
  observation through `DesktopObserver`.
- **`DisplayTopology` / `Monitors` / `layout` / `topology` / `single`**: already validate unique
  displays, non-overlap, single primary, work area containment, half-open geometry, per-monitor
  effective DPI via `GetDpiForMonitor`, and active-path count mismatch. Existing
  `single(count, paths)` still blocks Display reporting for multiple/mirrored layouts. Added
  revision/diff/tracker without changing those failures.
- **`control::Driver`**: narrow message-only input to the focused blank multiline Edit/Notepad
  (WM_CHAR/WM_KEYDOWN/WM_VSCROLL/mouse messages with bounded `SendMessageTimeoutW`, per-character
  read-back barrier, baseline `GetLastInputInfo` check, idempotent `release`). No global
  `SendInput`, clipboard, shell, or arbitrary foreground keystrokes were added. `Driver::perform`
  reuses the same path, adds scope prechecks and a bounded `DeliveryLedger`; `input` signature and
  behavior are unchanged (internal `input_from_baseline` split only).
- **`settings::Automation` / `Windows` guard**: UIA selection/ValuePattern reading for Display and
  its single guarded `Invoke` path are untouched. New UIA code is in `native::observe` and
  `native::actions`; Display's own verified navigation path remains the only caller wired today.
- **`input::InputCoordinator`**: unchanged; still the v1 input gate with idempotent release,
  halt-on-failure and release-pending semantics. v2 ledger/intervention types are additive and do
  not replace or bypass it.

## Additive public interfaces (exact signatures)

All items below are new; no existing public signature, v1 enum variant, or struct literal was
changed. `#[allow(dead_code)]` is placed on the additive desktop seams until C1 wires them, so
Clippy stays warning-free; the library items are naturally public.

### `orbit_desktop::screen`

```rust
pub struct ObservationTime(pub u64);
pub struct ObservationRevision(pub u64);
pub struct TopologyRevision(pub u64);
pub struct WindowIdentity { pub window: WindowId, pub pid: u32, pub created_at: u64 }
impl WindowIdentity {
    pub const fn new(window: WindowId, pid: u32, created_at: u64) -> Self;
    pub const fn matches(&self, window: WindowId, pid: u32, created_at: u64) -> bool;
}
pub struct ObservationClock { /* private */ }
impl ObservationClock { pub fn new() -> Self; pub fn now(&self) -> ObservationTime; }

pub enum DisplayRole { Primary, Secondary }
pub struct TopologyDiff { pub added: Vec<DisplayId>, pub removed: Vec<DisplayId>,
    pub changed: Vec<DisplayId>, pub primary_changed: bool }
impl TopologyDiff { pub fn is_empty(&self) -> bool; pub fn invalidates_observations(&self) -> bool; }
impl DisplayTopology {
    pub fn role(&self, id: DisplayId) -> Option<DisplayRole>;
    pub fn revision(&self) -> TopologyRevision;
    pub fn diff(&self, newer: &DisplayTopology) -> TopologyDiff;
}
pub struct TopologySnapshot { pub topology: DisplayTopology, pub revision: TopologyRevision,
    pub observed_at: ObservationTime }
impl TopologySnapshot { pub fn new(topology: DisplayTopology, observed_at: ObservationTime) -> Self; }
pub enum TopologyUpdate { Initial(TopologyRevision), Unchanged(TopologyRevision),
    Changed { previous: TopologyRevision, current: TopologyRevision, diff: TopologyDiff } }
pub struct TopologyTracker { /* private */ }
impl TopologyTracker {
    pub fn new() -> Self; pub fn current(&self) -> Option<&TopologySnapshot>;
    pub fn update(&mut self, topology: DisplayTopology, observed_at: ObservationTime) -> TopologyUpdate;
}

pub enum ObservationIssue { ProtectedSurface, BlankCapture, Occluded, FocusLost, TargetChanged,
    IdentityReused, TopologyChanged, AmbiguousTopology, OutsideApprovedScope, ScopeRevoked,
    Denied, Unsupported, Unknown, GeometryMismatch }
pub struct ObservationMeta { pub revision: ObservationRevision, pub target: CaptureTarget,
    pub topology_revision: TopologyRevision, pub window: Option<WindowIdentity>,
    pub monitor: Option<DisplayId>, pub bounds: Rect, pub scale: Option<DisplayScale>,
    pub captured_at: ObservationTime }
pub struct ScopedPixels { pub frame: ScreenFrame, pub bounds: Rect }
impl ScopedPixels { pub fn validate(&self) -> Result<FrameSignature, ObservationIssue>; }
pub enum UiRole { Button, CheckBox, RadioButton, TabItem, ListItem, MenuItem, Hyperlink, Edit,
    Document, Text, ComboBox, TreeItem, Slider, Spinner, Window, Pane, Other(u32) }
pub struct UiPatternSet(u32); // INVOKE, SELECTION_ITEM, SELECTION, TOGGLE, EXPAND_COLLAPSE,
    // VALUE, SCROLL, SCROLL_ITEM, TEXT, WINDOW + empty/union/contains/is_empty/bits/from_bits, BitOr
pub struct UiElement { pub role: UiRole, pub name: String, pub bounds: Rect, pub enabled: bool,
    pub offscreen: bool, pub focused: bool, pub password: bool, pub selected: Option<bool>,
    pub toggled: Option<bool>, pub expanded: Option<bool>, pub patterns: UiPatternSet }
pub struct UiObservation { pub elements: Vec<UiElement>, pub truncated: bool }
pub enum ChannelState<T> { NotRequested, Observed(T), Unsupported(ObservationIssue),
    Unavailable(ObservationIssue) }
impl<T> ChannelState<T> { pub fn observed(&self) -> Option<&T>; pub fn is_observed(&self) -> bool;
    pub fn issue(&self) -> Option<ObservationIssue>; }
pub struct ObservationRecord { pub meta: ObservationMeta, pub pixels: ChannelState<ScopedPixels>,
    pub ui: ChannelState<UiObservation> }
pub enum ObservationOutcome { Observed(Box<ObservationRecord>), Unsupported(ObservationIssue),
    Unknown(ObservationIssue), Denied(ObservationIssue) }
impl ObservationOutcome { pub fn record(&self) -> Option<&ObservationRecord>;
    pub fn issue(&self) -> Option<ObservationIssue>; pub fn is_observed(&self) -> bool; }

pub struct FrameSignature { pub width: u32, pub height: u32, pub hash: u64 }
impl ScreenFrame { pub fn signature(&self) -> FrameSignature; }
pub fn validate_frame(frame: &ScreenFrame, bounds: Rect) -> Result<FrameSignature, ObservationIssue>;

pub struct CadencePolicy { pub active_ms: u32, pub idle_ms: u32, pub max_ms: u32,
    pub backoff_step_ms: u32 } // const DEFAULT, const fn is_valid(&self) -> bool
pub struct AdaptiveCadence { /* private */ }
impl AdaptiveCadence {
    pub fn new(policy: CadencePolicy) -> Option<Self>; pub fn policy(&self) -> CadencePolicy;
    pub fn interval_ms(&self) -> u32; pub fn next_due_ms(&self) -> Option<u64>;
    pub fn is_due(&self, now_ms: u64) -> bool; pub fn record(&mut self, now_ms: u64, changed: bool) -> u64;
    pub fn reset(&mut self);
}
pub const MAX_OBSERVATION_RECORDS: usize = 8;
pub enum LiveObservationState { Active, Paused, Invalidated, Revoked, Cancelled }
pub enum ObservationReject { NotActive(LiveObservationState), TargetMismatch, OutsideApprovedScope,
    GeometryMismatch, BlankCapture, StaleTimestamp, IdentityChanged, MonitorChanged,
    TopologyChanged, EmptyObservation, UnknownRevision, Expired }
pub struct NewObservation { pub target: CaptureTarget, pub topology_revision: TopologyRevision,
    pub window: Option<WindowIdentity>, pub monitor: Option<DisplayId>, pub bounds: Rect,
    pub scale: Option<DisplayScale>, pub captured_at: ObservationTime,
    pub pixels: Option<ScopedPixels>, pub ui: Option<UiObservation> }
pub struct ObservationAdvance { pub revision: ObservationRevision, pub epoch: u64, pub changed: bool,
    pub first: bool, pub interval_ms: u32, pub next_due_ms: u64 }
pub struct LiveObservation { /* private, Debug */ }
impl LiveObservation {
    pub fn new(target: CaptureTarget, identity: Option<WindowIdentity>,
        topology_revision: TopologyRevision, monitor: Option<DisplayId>, bounds: Rect,
        allowed: Option<Rect>, policy: CadencePolicy, capacity: usize) -> Option<Self>;
    pub fn target(&self) -> CaptureTarget; pub fn bounds(&self) -> Rect;
    pub fn topology_revision(&self) -> TopologyRevision; pub fn state(&self) -> LiveObservationState;
    pub fn is_active(&self) -> bool; pub fn epoch(&self) -> u64; pub fn capacity(&self) -> usize;
    pub fn len(&self) -> usize; pub fn is_empty(&self) -> bool; pub fn cadence(&self) -> &AdaptiveCadence;
    pub fn is_due(&self, now_ms: u64) -> bool; pub fn latest(&self) -> Option<&ObservationRecord>;
    pub fn records(&self) -> impl Iterator<Item = &ObservationRecord>;
    pub fn accept(&mut self, sample: NewObservation) -> Result<ObservationAdvance, ObservationReject>;
    pub fn pause(&mut self) -> Result<(), ObservationReject>;
    pub fn resume(&mut self) -> Result<(), ObservationReject>;
    pub fn revoke(&mut self); pub fn cancel(&mut self);
    pub fn fresh(&self, revision: ObservationRevision, now_ms: u64, max_age_ms: u64)
        -> Result<&ObservationRecord, ObservationReject>;
}
```

Semantics: capacity is clamped to `1..=8` and never unbounded; `accept` rejects target mismatch,
non-active state, blank/geometry-invalid frames, and older timestamps; identity (HWND+PID+creation
time), monitor, geometry or topology change moves the session to `Invalidated`, clears the ring,
bumps `epoch`, and refuses further samples under the old binding. `pause` keeps buffered records
for inspection; `resume` only resumes `Paused`; `revoke`/`cancel` are terminal and clear frames;
`fresh` rejects expired/revoked/cancelled/invalidated lookups. Change signatures are FNV-1a 64-bit
digests of media type, dimensions and bytes; uniform RGB (alpha ignored) BGRA frames are rejected
as blank. `Debug` for pixels/UI omits bytes and UI names.

### `orbit_desktop::input`

```rust
pub struct ActionScope { pub window: WindowId, pub pid: u32, pub created_at: u64,
    pub focus: WindowId, pub monitor: DisplayId, pub topology: TopologyRevision, pub bounds: Rect }
impl ActionScope { pub const fn identity(&self) -> WindowIdentity; }

pub enum ClickCount { Single, Double }
pub enum ScrollDirection { Up, Down, Left, Right }
pub enum DesktopAction {
    MovePointer { at: Point },
    Click { at: Point, button: MouseButton, count: ClickCount },
    Scroll { at: Point, direction: ScrollDirection },
    Drag { from: Point, to: Point, button: MouseButton },
    PressKey { key: KeyName, modifiers: Vec<Modifier> },
    TypeText { text: String },
}
pub enum DesktopActionError { Invalid(InputValidationError), UnsupportedButton(MouseButton),
    UnsupportedDragButton(MouseButton), UnsupportedScrollDirection(ScrollDirection),
    UnsupportedModifier(Modifier), UnsupportedKey, DegenerateDrag, CarriageReturnNotSupported }
pub fn validate_desktop_action(action: &DesktopAction) -> Result<(), DesktopActionError>;
impl DesktopAction { pub fn fingerprint(&self) -> u64; }

pub enum DeliveryStatus { NotDispatched, Dispatched, Confirmed, Failed, Uncertain }
pub enum DispatchBlock { StopRequested, UserActivity, FocusChanged, TargetChanged, IdentityReused,
    TopologyChanged, OutsideScope, Occluded, Protected, PasswordProtected, Disabled, Unsupported,
    MissingEffectSpec, EffectAlreadySatisfied, Duplicate, StaleObservation, BoundaryReached,
    InvalidAction, LedgerFull, Unknown, EffectNotObserved }
pub struct DispatchReport { pub status: DeliveryStatus, pub block: Option<DispatchBlock>,
    pub observation: ObservationRevision, pub dispatched: bool }
impl DispatchReport {
    pub fn blocked(observation: ObservationRevision, block: DispatchBlock) -> Self;
    pub fn delivered(observation: ObservationRevision) -> Self;
    pub fn confirmed(observation: ObservationRevision) -> Self;
    pub fn uncertain(observation: ObservationRevision, block: DispatchBlock) -> Self;
}
pub struct AttemptId(pub u64);
pub struct AttemptKey { pub observation: ObservationRevision, pub action: u64 }
pub enum LedgerError { Duplicate, Full, UnknownAttempt, AlreadySettled }
pub const DELIVERY_LEDGER_CAPACITY: usize = 64;
pub struct DeliveryLedger { /* private */ }
impl DeliveryLedger {
    pub fn new() -> Self; pub fn with_capacity(capacity: usize) -> Self; // 1..=4096
    pub fn begin(&mut self, key: AttemptKey) -> Result<AttemptId, LedgerError>;
    pub fn settle(&mut self, id: AttemptId, status: DeliveryStatus) -> Result<(), LedgerError>;
    pub fn contains(&self, key: AttemptKey) -> bool;
    pub fn status(&self, id: AttemptId) -> Option<DeliveryStatus>;
    pub fn len(&self) -> usize; pub fn is_empty(&self) -> bool; pub fn capacity(&self) -> usize;
}
pub struct ActivitySnapshot { pub input_tick: u32, pub foreground: WindowId }
pub enum Intervention { None, UserActivity, FocusChanged { expected: WindowId, observed: WindowId } }
pub struct InterventionWatch { /* private */ }
impl InterventionWatch {
    pub const fn arm(expected: WindowId, baseline: ActivitySnapshot) -> Self;
    pub const fn baseline(&self) -> ActivitySnapshot; pub const fn expected(&self) -> WindowId;
    pub fn rearm(&mut self, baseline: ActivitySnapshot);
    pub const fn evaluate(&self, now: ActivitySnapshot) -> Intervention;
    pub const fn is_clear(&self, now: ActivitySnapshot) -> bool;
}
```

Rules: v1 `InputAction` is untouched. `DesktopAction` validates allowlisted keys
(Left/Right/Up/Down/Home/End/PageUp/PageDown/Enter/Tab/Backspace/Delete/Space; Shift only with
navigation keys; Alt/Win are rejected; key-name rules reused from v1), Left/Right single or double
clicks (middle rejected), vertical scroll only, left-button drag with distinct endpoints,
1..=4096 UTF-8 bytes of Unicode text with no control characters other than tab/LF and no carriage
returns. `DeliveryLedger::begin` records `Dispatched`; only `Confirmed`, `Failed`, `Uncertain`,
`NotDispatched` are terminal settlements; any later `begin` for the same
(observation revision, action fingerprint) is `Duplicate`, including after `Uncertain` or
`Failed`; entries are never evicted (full ledger refuses new attempts); settling a different
status after settlement is `AlreadySettled`. `InterventionWatch` reports `FocusChanged` before
`UserActivity`; wrap-around of the input tick is detected by inequality; rearming is explicit.

### `desktop::native` (existing module, additive items)

```rust
pub fn focus_issue(w: WindowId) -> Result<(), ObservationIssue>; // typed desktop/focus check
pub fn issue_message(issue: ObservationIssue) -> &'static str;
pub fn capture_window_frame(w: WindowId, stop: &StopToken) -> Result<ScreenFrame, ObservationIssue>;
pub mod observe; // owned child module, path src/desktop/native/observe.rs
pub mod actions; // owned child module, path src/desktop/native/actions.rs
```

`focused`, `Capture` and all other existing functions/types keep their signatures; `focused`
returns the same messages, `Capture::observe` returns equivalent messages mapped from typed issues.

#### `desktop::native::observe`

```rust
pub const MAX_CAPTURE_DIMENSION: u32 = 8192;
pub const MAX_CAPTURE_PIXELS: u32 = 20_000_000;
pub const MAX_UI_ELEMENTS: usize = 512;
pub const MAX_UI_DEPTH: usize = 24;
pub struct ObservationChannels { pub pixels: bool, pub ui: bool } // consts PIXELS, UI, BOTH
pub fn activity() -> Result<ActivitySnapshot, ObservationIssue>; // GetLastInputInfo + foreground
pub fn desktop_is_default() -> Result<(), ObservationIssue>;
pub fn protected_application(path: &str) -> bool; // shared shell/terminal/credential filter
pub struct WindowFacts { pub identity: WindowIdentity, pub bounds: Rect, pub monitor: DisplayId,
    pub scale: DisplayScale, pub topology_revision: TopologyRevision }
pub fn inspect_window(window: WindowId, stop: &StopToken) -> Result<WindowFacts, ObservationIssue>;
pub fn observe_ui_tree(facts: &WindowFacts, stop: &StopToken, max_elements: usize)
    -> Result<UiObservation, ObservationIssue>;
pub fn capture_desktop_rect(bounds: Rect, stop: &StopToken) -> Result<ScreenFrame, ObservationIssue>;
pub fn outcome_for_issue(issue: ObservationIssue) -> ObservationOutcome;
pub struct DesktopObserver { /* private */ }
impl DesktopObserver {
    pub fn new(stop: StopToken) -> Self;
    pub fn observe(&mut self, target: &CaptureTarget, channels: ObservationChannels) -> ObservationOutcome;
}
```

`inspect_window` requires the default input desktop, target window in foreground with focused
visible non-minimized descendant, normal-integrity non-elevated non-self process with verified
creation time, class not `#32770`, executable not in the protected filter, non-empty bounded
geometry entirely inside one validated display; it returns `Denied` for protected/revoked,
`Unknown(FocusLost/TargetChanged/AmbiguousTopology/TopologyChanged/...)`, otherwise a
`WindowFacts`. `observe_ui_tree` walks the UIA control view with a hard element/depth cap, skips
elements owned by another process, aborts with `ProtectedSurface` immediately on any password
element (name never read into the record), and marks `truncated` at either cap.
`capture_desktop_rect` checks the default desktop, uses `BitBlt` into a bounded DIB only for the
requested virtual-screen rectangle, and returns `BlankCapture` for empty/uniform output.
`DesktopObserver::observe` returns a record whose pixels/UI channels are individually
`Observed`/`Unsupported`/`Unavailable`, rechecks window facts and topology before returning, and
never returns a record for a denied/blank/ambiguous observation. `Observed` records are boxed.

#### `desktop::native::actions`

```rust
pub enum UiaAction { Invoke, Select, Toggle, Expand, Collapse, Scroll(ScrollDirection) }
pub enum ExpandState { Collapsed, Expanded, PartiallyExpanded, LeafNode }
pub struct ElementState { pub process_id: u32, pub enabled: bool, pub offscreen: bool,
    pub password: bool, pub bounds: Rect, pub patterns: UiPatternSet,
    pub selected: Option<bool>, pub toggled: Option<bool>, pub expand_state: Option<ExpandState>,
    pub scroll: Option<ScrollInfo> }
pub struct ScrollInfo { pub vertically_scrollable: bool, pub horizontally_scrollable: bool,
    pub vertical_percent: f64, pub horizontal_percent: f64 }
pub enum EffectTarget { Selected { at: Point, expected: bool },
    Toggled { at: Point, expected: bool }, Expanded { at: Point, expected: bool } }
pub struct VerifyPolicy { pub poll_interval_ms: u64, pub timeout_ms: u64 } // const DEFAULT = 40/1200
pub trait DispatchEnvironment {
    fn confirm(&mut self, scope: &ActionScope) -> Result<(), DispatchBlock>;
    fn activity_tick(&mut self) -> Result<u32, DispatchBlock>;
    fn now_ms(&mut self) -> u64;
    fn sleep_ms(&mut self, milliseconds: u64);
}
pub trait UiaBackend {
    type Element;
    fn resolve_at(&mut self, at: Point) -> Result<Self::Element, DispatchBlock>;
    fn state(&mut self, element: &Self::Element) -> Result<ElementState, DispatchBlock>;
    fn parent(&mut self, element: &Self::Element) -> Result<Option<Self::Element>, DispatchBlock>;
    fn confirm_hit(&mut self, at: Point, scope: &ActionScope) -> Result<(), DispatchBlock>;
    fn invoke(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    fn select(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    fn toggle(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    fn expand(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    fn collapse(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    fn scroll(&mut self, element: &Self::Element, direction: ScrollDirection) -> Result<(), DispatchBlock>;
}
pub fn uia_fingerprint(at: Point, action: UiaAction, expected: Option<&EffectTarget>) -> u64;
pub struct ScopedUia<B: UiaBackend, E: DispatchEnvironment> { /* private */ }
impl<B: UiaBackend, E: DispatchEnvironment> ScopedUia<B, E> {
    pub fn new(scope: ActionScope, backend: B, env: E, stop: StopToken) -> Self;
    pub fn with_policy(self, policy: VerifyPolicy) -> Self;
    pub fn scope(&self) -> &ActionScope; pub fn backend(&self) -> &B;
    pub fn arm(&mut self) -> Result<(), DispatchBlock>;
    pub fn perform(&mut self, observation: ObservationRevision, at: Point,
        action: UiaAction, expected: Option<EffectTarget>) -> DispatchReport;
}
pub struct NativeEnvironment; // implements DispatchEnvironment with real Win32 rechecks
pub struct NativeUia { /* private */ } // implements UiaBackend with IUIAutomation
pub fn scoped_uia(scope: ActionScope, stop: StopToken)
    -> Result<ScopedUia<NativeUia, NativeEnvironment>, &'static str>;
pub fn describe(issue: ObservationIssue) -> &'static str;
```

Behavior of `ScopedUia::perform` (mock-verified):
`arm` captures the `GetLastInputInfo` tick through the environment; every before-dispatch and
in-verification check calls `confirm(scope)`, compares the live tick with that baseline, checks the
stop token, and hit-tests the physical point (`backend.confirm_hit`). Before dispatch it resolves
the element at the point, requires same PID, enabled, on-screen, non-password, non-empty bounds
inside `scope.bounds` and containing the point, and the required UIA pattern. `Select` refuses an
already-selected item; `Toggle` expects the flipped state; `Expand`/`Collapse` expect the target
state (leaf/unknown refused); `Scroll` walks up to 10 ancestors for a scrollable `ScrollPattern`,
refuses at-boundary/no-pattern, then verifies strict percent movement; `Invoke` requires an
explicit `EffectTarget` and refuses when already satisfied. Immediately before the call the
ledger reserves `(observation, uia_fingerprint)` (duplicate/full refuses with zero dispatch). A
pattern call error or stop/focus/activity/target change during verification settles `Uncertain`;
success is reported `Confirmed` only after the semantic state/percent is read back within the
bounded poll policy. Returns are `ObservationRevision`-bound; no pixel changes are consulted.
`NativeUia` additionally requires `WindowFromPoint(at)` to root at `scope.window`, the hit
window's process to be `scope.pid`, and `ElementFromPoint` element process to be `scope.pid`;
`NativeEnvironment::confirm` rechecks focus/desktop via `focus_issue`, owner PID, process
creation time, protected path, exact window rectangle, topology revision, containing monitor and
approved focus HWND. It never moves the pointer or restores focus.

### `desktop::control`

```rust
impl Window {
    pub fn scope(&self) -> ActionScope; // projection of already verified Window fields
    pub fn inventory(&self, stop: &StopToken, materialize: bool, max_items: usize)
        -> Fallible<Inventory>;
}
pub const MAX_INVENTORY_ITEMS: usize = 4096;
pub struct InventoryItem { pub name: String, pub bounds: Rect, pub offscreen: bool }
pub struct Inventory { pub items: Vec<InventoryItem>, pub complete: bool, pub materialized: usize }
impl Inventory { pub fn count_extension(&self, extension: &str) -> Option<usize>; }
impl<'a> Driver<'a> {
    pub fn perform(&mut self, observation: ObservationRevision, action: &DesktopAction)
        -> DispatchReport;
}
```

`Window::scope` maps `root/pid/born/edit/monitor/layout.revision()/rect` into `ActionScope`.
It is only as fresh as the `Window`; call `Window::bind` or `current` immediately before use.
`Window::inventory` is limited to `explorer.exe` windows, keeps offscreen items, optionally calls
`IUIAutomationScrollItemPattern::ScrollIntoView` on nameless items (bounded, default caller
bound up to 4096), returns `complete = false` if truncated or any item remains unreadable, and
`Inventory::count_extension` returns `None` for incomplete inventories so partial views cannot be
reported as totals. `Driver::perform` accepts only the existing eligible blank multiline
Edit/Notepad scope (pre-dispatch refusals: invalid, stop, outside window rect, unsupported
translation); it shares the existing `input` dispatch path via a baseline captured before the
first dispatch, records `(observation, DesktopAction::fingerprint)` in its ledger, returns
`Confirmed` only for exact text readback/verified Shift+Left/Right selection/scroll line movement
(`EM_GETFIRSTVISIBLELINE`), reports `Dispatched` for pointer/move/other allowlisted key
deliveries, and `Uncertain` (never auto-retried) for timeouts/readback mismatch/stop/activity/focus
loss. Right-click, middle-click, `Enter`/`Tab`/`Backspace`/`Delete`/`Space`, and shifted non-Left/Right
keys are refused by this editor path.

## Integration notes for C1 (do not edit other lanes from here)

1. **No manifest/root changes needed**: `native::observe` and `native::actions` are declared in
   owned `src/desktop/native.rs`. Features used are already in the existing `windows` feature set
   (`Win32_UI_Accessibility`, `Win32_Graphics_Gdi`, `Win32_UI_HiDpi`, `Win32_System_StationsAndDesktops`,
   `Win32_System_Threading`, `Win32_UI_Input_KeyboardAndMouse`, `Win32_UI_WindowsAndMessaging`,
   `Win32_System_Com`). No new crate, lockfile entry, or feature is requested.
2. **Mapping to your frozen additive types**:
   - `core_live::Stamp.observation` (u64) → `ObservationRevision(stamp.observation)`.
   - `core_live::TargetIdentity` → `ActionScope { window: target.root, pid: target.pid,
     created_at: target.born, focus: target.focus, monitor: target.monitor,
     topology: target.layout.revision(), bounds: target.rect }` (equivalently `Window::scope()`
     after a fresh `bind`/`current` check, or `native::observe::inspect_window` facts).
   - `core_live::TargetIdentity` built by `core_native::desktop` already verifies creation time;
     keep that check. My adapters re-verify independently at each dispatch.
3. **Observation path**: create `let mut observer = native::observe::DesktopObserver::new(stop.clone());`
   per job/session observation lane; call `observer.observe(&target, ObservationChannels::BOTH)` or
   `PIXELS` after your own consent; map `Observed(record)` metadata (`window: WindowIdentity`,
   `monitor`, `bounds`, `scale`, `topology_revision`, `captured_at`, `revision`) and
   `pixels` / `ui` channel availability into your event/preview structures, and feed pixel records
   into `LiveObservation::accept` if you want bounded change detection/adaptive cadence.
   `LiveObservation` does local RAM bookkeeping only; your `Sharing` / consent / redaction /
   network destination binding and `Event::ObservationReady` remain yours. Do not transmit on
   `Unknown`/`Unsupported`/`Denied` or `Unavailable` channels; treat `Paused/Invalidated/Revoked/Cancelled`
   as stops requiring fresh authority.
4. **Action path**: after your `review` / approval, obtain `let mut ui = native::actions::scoped_uia(scope, stop.clone())?;`
   on the COM-initialized worker thread, call `ui.arm()?` once (and again only after an explicit
   user decision), then `ui.perform(ObservationRevision(stamp.observation), point, UiaAction::…,
   expected)`. Move `Confirmed` → `State::Verifying`/`Completed` evidence; `Dispatched` → effect
   unverified (keep waiting/re-observe, never imply success); `Uncertain` → `Waiting`/`Failed`
   with the block code, no automatic retry; `NotDispatched` → denial/wait. Only
   `DeliveryStatus::Confirmed` with semantic evidence may support a success report; never derive
   success from pixels or `dispatched`.
5. **Existing editor path**: `Driver::input` and `Session::visual` are unchanged. To use the new
   structured vocabulary on the same verified blank editor, call `driver.perform(observation, &action)`
   instead of manually assembling `Step`; keep your existing approval/prompt loop and Stop.
   `Driver::perform` reports `Dispatched` honestly for pointer moves/clicks; if your Step policy
   needs semantic proof, restrict to `TypeText` / scroll / selection where `Confirmed` is available.
6. **Intervention / cleanup**: poll `native::observe::activity()` into `InterventionWatch` (or use
   `InterventionWatch::arm(expected, baseline)` / `evaluate(now)`) around waits and before passing
   a proposal to an adapter. On `Intervention::UserActivity` or `FocusChanged` emit your
   `Event::UserTakeover` / `StopRequested`, call `StopToken::request_stop()` on the lane tokens,
   let `InputCoordinator` / `Driver::release` / `ButtonInput::release_all` release tracked input
   idempotently (existing `release_pending` semantics), and do not auto-resume or move focus/pointer.
   `ScopedUia` already checks the same signals; your coordinator remains the only session/emergency
   controller. `DesktopObserver::observe` returns `Denied(ProtectedSurface|ScopeRevoked)` so your
   logic can stop without inferring hidden pixels.
7. **Step schema proposal (not changed here)**: v1 `Step` is frozen and unchanged. For v2
   structured actions, if you extend the shared step schema, please consider adding observation
   binding fields: `observation_revision/timestamp`, `target { root, pid, created_at, focus,
   monitor, topology_revision, rect }`, `effect_expected` (for Invoke/undefined effects), and
   `delivery_expected` (only confirmed semantic evidence counts). My `ActionScope`,
   `ObservationRevision`, `EffectTarget` and `DispatchReport` are ready stand-ins; C1 owns any
   shared schema change and all callers. Do not pass `Step` values into `ScopedUia` directly.

## Tests added (all offline, no OS input/capture)

Commands run from the worktree with `$env:CARGO_TARGET_DIR='C:/Users/verak/Desktop/orbit-v2-d2-target'`
and `$env:Path="C:/Users/verak/.cargo/bin;$env:Path"` (unique target dir for this lane):

```powershell
cargo check --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo fmt --all -- --check
cargo test --locked --offline
cargo build --locked --offline
```

Latest results at code commit `63fccaa`: check PASS; Clippy with `-D warnings` PASS; fmt check
PASS; `cargo test --locked --offline`: library **186 passed**; desktop binary **40 passed,
6 ignored** (pre-existing opt-in interactive tests remain ignored); integration suites **120
passed** (9 audio + 27 authorization + 8 input_contract + 3 input_safety + 23 overlay + 15 provider
+ 6 queue + 5 quiescence + 24 runtime); doctest **1 passed**; **0 failed**. The PowerShell host
prints a non-terminating `NativeCommandError` line for Cargo's stderr progress; Cargo exited 0.
(Historical baseline counts were 167 library / 6 binary / 120 integration + 1 doctest; new totals
above include the added tests.)

New test names by location:

- `src/screen.rs` (`observation_v2_tests`): `identity_requires_every_component`;
  `topology_revision_is_stable_and_sensitive_to_layout_and_scale`;
  `topology_role_and_diff_report_membership_geometry_and_primary`;
  `topology_tracker_reports_initial_unchanged_changed_and_hotplug`;
  `frame_validation_rejects_geometry_mismatch_and_blank_captures`;
  `debug_output_never_contains_pixels_or_ui_text`;
  `cadence_validates_bounds_and_backs_off_to_maximum`;
  `live_session_assigns_revisions_detects_changes_and_bounds_buffer`;
  `live_session_rejects_stale_blank_scope_and_target_mismatches`;
  `live_session_rejects_outside_scope_without_invalidating`;
  `identity_reuse_geometry_topology_and_monitor_changes_invalidate_mapping`;
  `pause_resume_revoke_cancel_close_admission_and_clear_frames`; `clock_is_monotonic`.
  Covers synthetic coordinate transforms (existing + revision/diff), negative virtual coordinates
  and mixed DPI (existing), change detection, bounded buffer, stale timestamps, blank/geometry
  rejection, identity reuse, topology/monitor/geometry invalidation, pause/revoke/cancel.
- `src/input.rs` (`structured_v2_tests`): `desktop_actions_accept_only_the_scoped_vocabulary`;
  `v1_schema_is_preserved_for_existing_callers`; `fingerprints_cover_every_behavioral_field`;
  `delivery_ledger_refuses_duplicates_and_bounds_memory`;
  `intervention_watch_detects_activity_focus_loss_and_rearm`;
  `dispatch_reports_are_truthful_about_dispatch_and_confirmation`.
- `src/desktop/native/actions.rs` (`tests`, 13): `select_confirms_semantically_and_duplicate_is_never_redispatched`;
  `unarmed_or_stopped_sessions_never_dispatch`;
  `human_activity_after_baseline_blocks_dispatch_until_explicit_rearm`;
  `occluded_focus_lost_topology_and_out_of_scope_targets_are_refused`;
  `password_disabled_and_missing_patterns_block_before_any_dispatch`;
  `delayed_toggle_effect_is_polled_until_confirmed`;
  `unobserved_effect_times_out_uncertain_and_requires_a_fresh_observation`;
  `mismatched_or_wrong_effect_is_never_reported_confirmed`;
  `invoke_requires_and_confirms_an_explicit_effect_target`;
  `scroll_verifies_percent_movement_and_blocks_boundaries`;
  `user_activity_or_focus_change_during_verification_is_uncertain`;
  `stop_or_dispatch_error_is_uncertain_and_never_retried_in_place`;
  `expand_and_collapse_verify_states_and_fingerprints_bind_expected_effect`.
  Covers occluded target, wrong focus, missing scroll pattern, at-boundary scroll, delayed effect,
  readback mismatch, intervention during verification, stop during verification, duplicate
  refusal, and out-of-scope target using mocks.
- `src/desktop/native/observe.rs` (`tests`, 4): `control_type_mapping_covers_common_roles_and_preserves_unknown_ids`;
  `protected_app_filter_blocks_shells_terminals_and_credential_surfaces`;
  `denied_protected_and_ambiguous_observations_never_carry_records`;
  `channel_request_constants_and_caps_are_bounded`.
- `src/desktop/control.rs` (`v2_control_tests`, 5): `scope_binding_carries_identity_focus_geometry_and_topology_revision`;
  `inventory_counts_only_complete_lists_and_ignores_extension_case`;
  `translate_maps_supported_editor_actions_relative_to_the_window`;
  `translate_refuses_right_click_editing_keys_and_unsupported_directions`;
  `perform_refuses_before_os_dispatch_and_leaves_ledger_untouched`.
- Existing `input_contract` / `input_safety` / `runtime_contract` tests still pass unchanged
  (including stuck-release/cleanup-retry and v1 cooperative-string cases). Baseline opt-in
  fixtures were not rerun by this lane.

## Serialized real-Windows verification plan (for C1/integrator, NOT executed here)

Prerequisites for every step: dedicated interactive test desktop/VM with explicit owner consent;
disposable standard-user test profile with Notepad session restore disabled; no personal tabs,
files, accounts, secrets or provider keys; Orbit built from the reviewed merge SHA; only one
owner of the physical desktop at a time; no other desktop UI test, global hotkey test, capture,
mic or agent run concurrently; reviewer watches and stops on any unexpected effect. Never attempt
UAC/secure desktop/elevated targets from Orbit. Record build SHA, Windows build/locale, monitors/
DPI/positions, fixture revisions/hashes, and outcomes without storing raw screenshots/audio/typed
private text.

1. **Offline gate after merge**: rerun `cargo fmt --all -- --check`, `cargo clippy --locked --offline --all-targets -- -D warnings`,
   `cargo test --locked --offline` and `cargo build --release --locked --offline` on the merged SHA.
2. **Synthetic windows / baseline regression** (existing, ignored):
   `cargo test --release --locked --offline --bin orbit-desktop synthetic_windows -- --ignored --nocapture`.
   Keep both synthetic windows visible/focused; confirms real capture, scoped button click/Space,
   decoy focus rejection and interrupted mouse release.
3. **Display, no setting change**: `$env:ORBIT_LOCAL_DISPLAY_TEST='allow'` then
   `cargo test --release --locked --offline --bin orbit-desktop live_display -- --ignored --nocapture`
   (clear the env var after). Requires the unlocked test desktop, one primary display for this
   baseline path; Settings is only observed/navigated to Display, values compared with an
   independent OS reading; no resolution/scaling change. Run only on a disposable profile.
4. **New native observation adapter (first interactive run)**: on a disposable test app window
   (for example the synthetic harness window or `fixtures` lab), in a serialized opt-in test call
   `DesktopObserver::new(stop)` `observe(CaptureTarget::Window(hwnd), ObservationChannels::BOTH)`:
   check record has HWND/PID/creation time/monitor/bounds/scale/timestamp/revision, pixel frame is
   scoped to the window and non-blank, UIA elements map to the fixture, and switching foreground
   to a decoy yields `Unknown(FocusLost)` / `Denied` with no record. Then background it and
   confirm refusal. Repeat with an elevated/protected surface only as a manual handoff test (Orbit
   must refuse, no automation of UAC). Compare against synthetic topology only as a smoke check;
   physical ENV-B/C remains required for monitor/DPI claims.
5. **Blank Notepad flow (WEB-002 / W-FLOW-04 subset)**: start with no `notepad.exe` process and
   restore off; launch via the app's clean launch path (existing `notepad::launch` checks absence,
   user approval, blank/new single tab, title `Untitled - Notepad` or Thai equivalent). Confirm
   blank; type synthetic `F-TEXT-TH` (ทดสอบ Orbit ไทย 123), `F-TEXT-EN` (Orbit Test 123) and the
   two-line text (`Orbit line 1` + newline + `Orbit line 2`) through approved steps; verify exact
   independent readback and that the document remains unsaved (no Save/submit). Exercise focus
   switch and Stop mid-typing (prefix must remain without further characters; no decoy input).
   Close/discard only the disposable profile afterward. Note: this lane did not run it; existing
   `editor_fixture` uses a synthetic EDIT, not real Notepad.
6. **Explorer fixture (WEB-003 / W-FLOW-05 subset)**: `node fixtures/windows-lab.mjs files` creates
   a disposable `OrbitLab-*` folder with alpha.pdf, beta.pdf, gamma.pdf, note.txt, image.png.
   Focus it; set `ORBIT_LAB` to that folder basename; run existing
   `cargo test --release --locked --offline --bin orbit-desktop external_fixture -- --ignored --nocapture`.
   For full inventory, call `Window::inventory(stop, true, 4096)` under an approved observation
   scope: expect 5 items, complete==true, `count_extension("pdf")==Some(3)`, and unchanged
   SHA-256 inventory. Re-run with a larger synthetic folder (more rows than the visible viewport)
   to test virtualization/ScrollIntoView materialization; if `complete==false`, report partial
   and never claim the total.
7. **New scoped UIA actions**: on a disposable Win32/WPF/WinForms test dialog (not personal apps,
   not Settings security pages), obtain a fresh `Window::bind()` after explicitly focusing the
   fixture, construct `scoped_uia(window.scope(), stop)`, `arm()`, and test Select on a list item,
   Toggle on a checkbox, Expand/Collapse on a tree node, Scroll on a list (including boundary),
   and Invoke on a harmless button only with a verifiable `EffectTarget` on another harmless
   control. Confirm semantic state readback and `Confirmed`; test an already-satisfied state
   (`NotDispatched/EffectAlreadySatisfied`), a click over an occluding test window (`Occluded`),
   focus stealing and real mouse/key movement during a delayed effect (must yield `Uncertain` with
   `UserActivity`/`FocusChanged` and no further input), Stop during wait (`Uncertain`,
   `StopRequested`), and duplicate `(revision, action)` (`Duplicate`, no second UI change).
8. **Editor structured path**: with a blank disposable Edit/Notepad fixture, `Window::bind()`,
   run `Driver::perform` for TypeText (Thai/English/newline) and confirm exact readback; scroll
   lines confirm; Move/Click/DoubleClick/Drag only report `Dispatched` (verify actual fixture
   event trace independently); Right-click/Enter are refused. Test human activity during typing
   and Stop; release remains idempotent and no further characters appear after Stop.
9. **Mixed DPI / multi-monitor / hot-plug (ENV-B/C)**: requires real second display or EDID
   simulator and changing scaling in a disposable VM. Compare `layout()` / `Monitors` facts with
   independent OS values; test window on secondary with negative virtual coordinates, per-monitor
   DPI conversions to/from local DIPs, moving the target across monitors or changing scale between
   approval and action (stale scope/observation must be refused: `TopologyChanged` /
   `TopologyChanged` / `GeometryMismatch`), hot-unplug/replug updating `TopologyTracker` and
   invalidating old records. Not run and not claimed here; synthetic topology tests alone are not
   hardware evidence.
10. **Live provider E2E / voice / installer** remain separate gates owned by C1/other lanes and
    require new explicit consent; nothing here authorizes network egress or account interaction.

## Limitations and explicit non-claims

- **No real-desktop verification of new native adapters**: `observe.rs`, `actions.rs`,
  `Window::inventory`, `Driver::perform` compile and their platform-neutral logic is covered by
  mocks/pure tests, but real UIA/BitBlt/ScrollIntoView/Notepad behavior is unverified until the
  serialized tests above are run on a disposable desktop. Do not claim VIS-001..010, ACT-001..011,
  WEB-001..003, SAF upgrades, QAL Windows subsets or REL as passed from this lane.
- **Editor vocabulary is deliberately narrower than `DesktopAction`**: right-click, middle-click,
  `Enter`/`Tab`/`Backspace`/`Delete`/`Space`, shifted non-Left/Right navigation and horizontal
  scroll are rejected on the Win32 message editor path; only blank multiline Edit/Notepad can be
  targeted there. Pointer moves/clicks/drags are delivered but only reported `Dispatched`, never
  semantically `Confirmed`. Text readback, Shift+Left/Right selection and scroll line movement are
  the only Confirmed cases in that path.
- **UIA backend scope**: `ScopedUia` supports Invoke (only with explicit verifiable effect),
  Select, Toggle, Expand/Collapse and Scroll patterns. It does not implement ValuePattern
  `SetValue`, RangeValue, TextPattern editing, drag/drop, right-click, arbitrary keystrokes; apps
  without reliable UIA patterns (custom canvas/games/Electron quirks) are unsupported and must be
  refused/manual handoff. It does not implement physical pointer input. `NativeUia` requires an
  on-screen enabled non-password element inside the approved window rectangle and a foreground
  focused target at every check. It is compile-only in this lane.
- **UIA observation limits**: tree walk is capped at 512 elements / depth 24 and skips elements
  whose UIA `CurrentProcessId` differs from the root window's process (hosted/UWP apps such as
  Settings may therefore return limited UIA through `observe_window`; the existing
  `settings::Target` core-process route is untouched). Names are truncated to 512 chars; any
  password element aborts the whole window observation with `ProtectedSurface`. Region/Display
  observations report UI as `Unsupported`. `BitBlt` display/region capture is compiled but not
  interactively verified; occlusion of a display rectangle can capture covering windows (scope is
  the region, not ownership), whereas window capture uses `PrintWindow` and requires foreground
  focus. No OCR, no hidden-pixel inference, no persistence.
- **Live observation is only local bookkeeping**: no capture loop/thread, no network, no
  destination consent, no redaction/masks, no persistence, no encryption claims; sampling is
  discrete screenshots at adaptive intervals, not video streaming. Core must do its own consent,
  mask/preview, scope and egress checks and must not pass an old record/destination/revision after
  invalidation. The returned record is in RAM only; OS crash dumps/provider retention are outside
  this lane and unverified.
- **Native action rechecks cannot close the time-of-check/time-of-use window** between the final
  hit/focus/activity check and the OS call or during a call; a user action in that window remains
  a race, as in the baseline. Uncertain delivery is never automatically retried. `NativeEnvironment`
  uses per-process monotonic time and bounded polling; a stalled COM call blocks its worker
  thread, so Stop cannot preempt an in-flight UIA call (it is checked before dispatch and between
  polls). Cleanup/release evidence for `Driver::perform` inherits existing bounded-release
  semantics.
- **Inventory**: full-inventory enumeration is compile-only and restricted to `explorer.exe`;
  `materialize` relies on UIA `ScrollItemPattern` and may leave `complete=false` when items stay
  unnamed or the cap is hit; `count_extension` only counts names ending with ".<extension>" and
  returns `None` for incomplete lists. Existing `session.rs` visible-count wording remains
  unchanged in this lane (core/UI must adopt `Inventory` to report full totals).
- **Notepad/Explorer/Settings baseline interactive evidence is not rerun**; `settings.rs` and
  `notepad.rs` are untouched. Existing Display route remains Display-specialized and single-display
  for its trusted association; multi-monitor Settings selection matching is not implemented in
  this lane. Real mixed-DPI/multi-monitor/hot-plug behavior is BLOCKED here.
- **Diagnostics/logging**: new `Debug` impls redact pixel bytes and UI names; reports are numeric/
  issue codes. No logging was added; no raw media or sensitive text should be logged by callers.
- No live provider/model/network/audio/mic work, no packaging/signing/installer, no changes to
  shared ledger/acceptance/requirements, no push/PR. All commits are local on `orbit/v2-d2-windows`.
