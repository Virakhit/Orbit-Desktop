//! Scoped UI Automation action backend with semantic effect verification.
//!
//! v2 additive module beneath `desktop::native`. The platform-neutral state
//! machine below (traits `UiaBackend` / `DispatchEnvironment`) is tested with
//! deterministic mocks. The `NativeUia` / `NativeEnvironment` implementations
//! call real UI Automation and Win32 read-only checks; they are compiled here
//! but require a serialized opt-in Windows run to be verified interactively.
//!
//! Safety model:
//! * Only an already-approved `ActionScope` is accepted; every dispatch
//!   rechecks identity (HWND+PID+creation time), focus, topology, bounds, hit
//!   target, human activity, and stop state immediately before dispatch.
//! * Only UIA Invoke, SelectionItem.Select, Toggle, Expand, Collapse, and
//!   vertical/horizontal Scroll are issued. No global SendInput/keybd_event,
//!   no clipboard, no shell, no SetValue, no privilege/UAC surface.
//! * Success is reported only after the required semantic effect is observed
//!   (selected/toggled/expanded state, scroll percentage movement, or an
//!   explicitly expected state change after Invoke). Pixel change is never
//!   used as proof.
//! * Every attempt is recorded in a bounded `DeliveryLedger` keyed by the
//!   caller's observation revision and the exact action; a duplicate proposal
//!   under the same observation is refused, never re-dispatched.
//! * A dispatch error, timeout, focus change, intervention, or stop during
//!   verification yields `DeliveryStatus::Uncertain` so the core must observe
//!   again before any retry.

use super::super::control::interaction;
use super::{
    bounds as window_rect, focus_issue, id, issue_message, layout, owner, process_integrity,
};
use orbit_desktop::{
    input::{
        ActionScope, AttemptKey, DeliveryLedger, DeliveryStatus, DispatchBlock, DispatchReport,
        LedgerError, ScrollDirection,
    },
    runtime::StopToken,
    screen::{ObservationIssue, ObservationRevision, Point, Rect, UiPatternSet, WindowId},
};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::*,
        System::Threading::*,
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

/// Supported semantic UIA actions. Value-setting, destructive, and raw key
/// injection are deliberately absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiaAction {
    /// Invoke the element's Invoke pattern. Requires an explicit [`EffectTarget`].
    Invoke,
    /// Select the element through SelectionItemPattern.
    Select,
    /// Toggle the element through TogglePattern.
    Toggle,
    /// Expand the element through ExpandCollapsePattern.
    Expand,
    /// Collapse the element through ExpandCollapsePattern.
    Collapse,
    /// Scroll one large increment/decrement at the element or nearest
    /// scrollable UIA ancestor.
    Scroll(ScrollDirection),
}

/// UIA ExpandCollapseState mapped without losing the partial state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExpandState {
    /// Collapsed.
    Collapsed,
    /// Expanded.
    Expanded,
    /// Partially expanded.
    PartiallyExpanded,
    /// Leaf node (cannot expand or collapse).
    LeafNode,
}

/// Snapshot of a UIA element's observable, verifiable state.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementState {
    /// UIA-reported process identifier.
    pub process_id: u32,
    /// Whether the element reports enabled.
    pub enabled: bool,
    /// Whether UIA flags the element offscreen.
    pub offscreen: bool,
    /// Whether UIA flags a password control.
    pub password: bool,
    /// Bounding rectangle in virtual-screen physical pixels.
    pub bounds: Rect,
    /// Patterns currently supported by the element.
    pub patterns: UiPatternSet,
    /// SelectionItem state when readable.
    pub selected: Option<bool>,
    /// Toggle state when readable.
    pub toggled: Option<bool>,
    /// Expand/collapse state when readable.
    pub expand_state: Option<ExpandState>,
    /// Scroll state when readable.
    pub scroll: Option<ScrollInfo>,
}

/// Percent and scrollability read from ScrollPattern. Values are percentages
/// in `0.0..=100.0`; out-of-range values are treated as not scrollable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollInfo {
    /// Vertical scrollability.
    pub vertically_scrollable: bool,
    /// Horizontal scrollability.
    pub horizontally_scrollable: bool,
    /// Current vertical scroll percent.
    pub vertical_percent: f64,
    /// Current horizontal scroll percent.
    pub horizontal_percent: f64,
}

/// Independently observable state expected after an action.
///
/// Invoke has no queryable "invoked" state, so callers must supply one of
/// these verifiable postconditions or the backend refuses to dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectTarget {
    /// The element at `at` becomes selected (or unselected).
    Selected {
        /// Virtual-screen physical point inside the effect element.
        at: Point,
        /// Expected selection state.
        expected: bool,
    },
    /// The element at `at` reaches the expected toggle state.
    Toggled {
        /// Virtual-screen physical point inside the effect element.
        at: Point,
        /// Expected toggle state (`true` = On).
        expected: bool,
    },
    /// The element at `at` reaches the expected expand/collapse state.
    Expanded {
        /// Virtual-screen physical point inside the effect element.
        at: Point,
        /// `true` = Expanded, `false` = Collapsed or PartiallyExpanded.
        expected: bool,
    },
}

impl EffectTarget {
    fn at(&self) -> Point {
        match self {
            Self::Selected { at, .. } | Self::Toggled { at, .. } | Self::Expanded { at, .. } => *at,
        }
    }

    fn matches(&self, state: &ElementState) -> bool {
        match self {
            Self::Selected { expected, .. } => state.selected == Some(*expected),
            Self::Toggled { expected, .. } => state.toggled == Some(*expected),
            Self::Expanded { expected, .. } => {
                if *expected {
                    state.expand_state == Some(ExpandState::Expanded)
                } else {
                    matches!(
                        state.expand_state,
                        Some(ExpandState::Collapsed) | Some(ExpandState::PartiallyExpanded)
                    )
                }
            }
        }
    }
}

/// Bounded polling policy used to verify a delayed effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifyPolicy {
    /// Delay between effect observations in milliseconds.
    pub poll_interval_ms: u64,
    /// Total time after dispatch before the result is reported uncertain.
    pub timeout_ms: u64,
}

impl VerifyPolicy {
    /// Default: poll every 40 ms for up to 1200 ms.
    pub const DEFAULT: Self = Self {
        poll_interval_ms: 40,
        timeout_ms: 1_200,
    };
}

/// Operating-system revalidation needed before and during a dispatch.
///
/// `NativeEnvironment` implements this with real Win32 queries. Tests provide
/// deterministic mocks that model focus loss, occlusion, identity reuse, or
/// user activity.
pub trait DispatchEnvironment {
    /// Rechecks foreground/focus, identity, geometry, topology, and monitor.
    fn confirm(&mut self, scope: &ActionScope) -> Result<(), DispatchBlock>;
    /// Returns the last-user-input tick (for example `GetLastInputInfo`).
    fn activity_tick(&mut self) -> Result<u32, DispatchBlock>;
    /// Monotonic milliseconds used only for the verification timeout.
    fn now_ms(&mut self) -> u64;
    /// Bounded sleep between effect observations.
    fn sleep_ms(&mut self, milliseconds: u64);
}

/// UIA operations needed by [`ScopedUia`].
///
/// `resolve_at` must perform the physical hit test and element lookup. The
/// implementation must not mutate UI state in read methods.
pub trait UiaBackend {
    /// Adapter element handle.
    type Element;

    /// Resolves the UIA element at a virtual-screen physical point.
    fn resolve_at(&mut self, at: Point) -> Result<Self::Element, DispatchBlock>;
    /// Reads the verifiable state of an element.
    fn state(&mut self, element: &Self::Element) -> Result<ElementState, DispatchBlock>;
    /// Returns the UIA control-view parent, when any.
    fn parent(&mut self, element: &Self::Element) -> Result<Option<Self::Element>, DispatchBlock>;
    /// Re-runs the physical hit test immediately before dispatch.
    fn confirm_hit(&mut self, at: Point, scope: &ActionScope) -> Result<(), DispatchBlock>;
    /// Invokes the element.
    fn invoke(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    /// Selects the element through SelectionItemPattern.
    fn select(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    /// Toggles the element through TogglePattern.
    fn toggle(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    /// Expands the element through ExpandCollapsePattern.
    fn expand(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    /// Collapses the element through ExpandCollapsePattern.
    fn collapse(&mut self, element: &Self::Element) -> Result<(), DispatchBlock>;
    /// Scrolls the element with ScrollPattern in the given direction.
    fn scroll(
        &mut self,
        element: &Self::Element,
        direction: ScrollDirection,
    ) -> Result<(), DispatchBlock>;
}

fn fnv(mut state: u64, bytes: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    for &byte in bytes {
        state ^= u64::from(byte);
        state = state.wrapping_mul(PRIME);
    }
    state
}

/// Stable fingerprint of one UIA request, used as the ledger action key.
pub fn uia_fingerprint(at: Point, action: UiaAction, expected: Option<&EffectTarget>) -> u64 {
    let mut state = fnv(0xcbf2_9ce4_8422_2325, b"orbit-uia-v1");
    state = fnv(state, &i64::from(at.x).to_le_bytes());
    state = fnv(state, &i64::from(at.y).to_le_bytes());
    let tag: i64 = match action {
        UiaAction::Invoke => 1,
        UiaAction::Select => 2,
        UiaAction::Toggle => 3,
        UiaAction::Expand => 4,
        UiaAction::Collapse => 5,
        UiaAction::Scroll(ScrollDirection::Up) => 6,
        UiaAction::Scroll(ScrollDirection::Down) => 7,
        UiaAction::Scroll(ScrollDirection::Left) => 8,
        UiaAction::Scroll(ScrollDirection::Right) => 9,
    };
    state = fnv(state, &tag.to_le_bytes());
    if let Some(expected) = expected {
        let point = expected.at();
        state = fnv(state, &[1]);
        let (kind, flag) = match expected {
            EffectTarget::Selected { expected, .. } => (1i64, *expected),
            EffectTarget::Toggled { expected, .. } => (2i64, *expected),
            EffectTarget::Expanded { expected, .. } => (3i64, *expected),
        };
        state = fnv(state, &kind.to_le_bytes());
        state = fnv(state, &i64::from(point.x).to_le_bytes());
        state = fnv(state, &i64::from(point.y).to_le_bytes());
        state = fnv(state, &[u8::from(flag)]);
    } else {
        state = fnv(state, &[0]);
    }
    state
}

enum Plan<E> {
    Select,
    Toggle(bool),
    Expand,
    Collapse,
    Invoke {
        effect: EffectTarget,
        effect_element: E,
    },
    Scroll {
        direction: ScrollDirection,
        before: f64,
    },
}

fn target_ok(
    state: &ElementState,
    scope: &ActionScope,
    at: Point,
    require_enabled: bool,
) -> Result<(), DispatchBlock> {
    if state.password {
        return Err(DispatchBlock::PasswordProtected);
    }
    if state.process_id != scope.pid {
        return Err(DispatchBlock::TargetChanged);
    }
    if state.offscreen {
        return Err(DispatchBlock::Occluded);
    }
    if state.bounds.is_empty()
        || !scope.bounds.contains_rect(state.bounds)
        || !state.bounds.contains(at)
    {
        return Err(DispatchBlock::OutsideScope);
    }
    if require_enabled && !state.enabled {
        return Err(DispatchBlock::Disabled);
    }
    Ok(())
}

fn container_ok(state: &ElementState, scope: &ActionScope) -> Result<(), DispatchBlock> {
    if state.password {
        return Err(DispatchBlock::PasswordProtected);
    }
    if state.process_id != scope.pid {
        return Err(DispatchBlock::TargetChanged);
    }
    if state.bounds.is_empty() || !scope.bounds.contains_rect(state.bounds) {
        return Err(DispatchBlock::TargetChanged);
    }
    Ok(())
}

/// Scoped UIA action machine. Construct once per approved target/observation
/// session, call [`ScopedUia::arm`] before the first dispatch, and drop it when
/// the target, topology, or authority changes.
pub struct ScopedUia<B: UiaBackend, E: DispatchEnvironment> {
    scope: ActionScope,
    backend: B,
    env: E,
    stop: StopToken,
    ledger: DeliveryLedger,
    policy: VerifyPolicy,
    baseline_tick: Option<u32>,
}

impl<B: UiaBackend, E: DispatchEnvironment> ScopedUia<B, E> {
    /// Creates a session with the default verification policy. It is unarmed
    /// until [`ScopedUia::arm`] captures the human-activity baseline.
    pub fn new(scope: ActionScope, backend: B, env: E, stop: StopToken) -> Self {
        Self {
            scope,
            backend,
            env,
            stop,
            ledger: DeliveryLedger::new(),
            policy: VerifyPolicy::DEFAULT,
            baseline_tick: None,
        }
    }

    /// Replaces the verification polling policy (bounded: interval 1..=500 ms,
    /// timeout 1..=10_000 ms).
    pub fn with_policy(mut self, policy: VerifyPolicy) -> Self {
        self.policy = VerifyPolicy {
            poll_interval_ms: policy.poll_interval_ms.clamp(1, 500),
            timeout_ms: policy.timeout_ms.clamp(1, 10_000),
        };
        self
    }

    /// Returns the bound scope.
    pub fn scope(&self) -> &ActionScope {
        &self.scope
    }

    /// Borrows the wrapped backend (read-only inspection in tests/diagnostics).
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Captures the human-activity baseline after confirming scope and stop.
    ///
    /// Must be called again (explicitly by the core) after any user decision
    /// to continue; it never re-arms automatically.
    pub fn arm(&mut self) -> Result<(), DispatchBlock> {
        if self.stop.cancelled() {
            return Err(DispatchBlock::StopRequested);
        }
        self.env.confirm(&self.scope)?;
        self.baseline_tick = Some(self.env.activity_tick()?);
        Ok(())
    }

    fn quiet(&mut self, at: Point) -> Result<(), DispatchBlock> {
        if self.stop.cancelled() {
            return Err(DispatchBlock::StopRequested);
        }
        let Some(baseline) = self.baseline_tick else {
            return Err(DispatchBlock::StaleObservation);
        };
        self.env.confirm(&self.scope)?;
        if self.env.activity_tick()? != baseline {
            return Err(DispatchBlock::UserActivity);
        }
        self.backend.confirm_hit(at, &self.scope)?;
        if self.stop.cancelled() {
            return Err(DispatchBlock::StopRequested);
        }
        Ok(())
    }

    /// Executes one scoped UIA action bound to `observation`.
    ///
    /// The action is refused before any dispatch when unarmed, halted, outside
    /// scope, occluded, on a password/disabled/offscreen element, already
    /// satisfied, missing the required UIA pattern, or duplicated for the same
    /// observation revision. After dispatch the semantic effect is polled; see
    /// the module notes for the status meanings.
    pub fn perform(
        &mut self,
        observation: ObservationRevision,
        at: Point,
        action: UiaAction,
        expected: Option<EffectTarget>,
    ) -> DispatchReport {
        if self.stop.cancelled() {
            return DispatchReport::blocked(observation, DispatchBlock::StopRequested);
        }
        if let Err(block) = self.quiet(at) {
            return DispatchReport::blocked(observation, block);
        }
        if !self.scope.bounds.contains(at) {
            return DispatchReport::blocked(observation, DispatchBlock::OutsideScope);
        }
        let key = AttemptKey {
            observation,
            action: uia_fingerprint(at, action, expected.as_ref()),
        };
        if self.ledger.contains(key) {
            return DispatchReport::blocked(observation, DispatchBlock::Duplicate);
        }
        match action {
            UiaAction::Invoke => {
                let Some(effect) = expected else {
                    return DispatchReport::blocked(observation, DispatchBlock::MissingEffectSpec);
                };
                self.perform_invoke(observation, at, effect, key)
            }
            UiaAction::Scroll(direction) => self.perform_scroll(observation, at, direction, key),
            direct => self.perform_direct(observation, at, direct, key),
        }
    }

    fn perform_direct(
        &mut self,
        observation: ObservationRevision,
        at: Point,
        action: UiaAction,
        key: AttemptKey,
    ) -> DispatchReport {
        let element = match self.backend.resolve_at(at) {
            Ok(element) => element,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        let before = match self.backend.state(&element) {
            Ok(state) => state,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        if let Err(block) = target_ok(&before, &self.scope, at, true) {
            return DispatchReport::blocked(observation, block);
        }
        let plan = match action {
            UiaAction::Select => {
                if !before.patterns.contains(UiPatternSet::SELECTION_ITEM) {
                    return DispatchReport::blocked(observation, DispatchBlock::Unsupported);
                }
                match before.selected {
                    Some(true) => {
                        return DispatchReport::blocked(
                            observation,
                            DispatchBlock::EffectAlreadySatisfied,
                        )
                    }
                    Some(false) => Plan::Select,
                    None => {
                        return DispatchReport::blocked(observation, DispatchBlock::Unsupported)
                    }
                }
            }
            UiaAction::Toggle => {
                if !before.patterns.contains(UiPatternSet::TOGGLE) {
                    return DispatchReport::blocked(observation, DispatchBlock::Unsupported);
                }
                match before.toggled {
                    Some(value) => Plan::Toggle(!value),
                    None => {
                        return DispatchReport::blocked(observation, DispatchBlock::Unsupported)
                    }
                }
            }
            UiaAction::Expand => {
                if !before.patterns.contains(UiPatternSet::EXPAND_COLLAPSE) {
                    return DispatchReport::blocked(observation, DispatchBlock::Unsupported);
                }
                match before.expand_state {
                    Some(ExpandState::Expanded) => {
                        return DispatchReport::blocked(
                            observation,
                            DispatchBlock::EffectAlreadySatisfied,
                        )
                    }
                    Some(ExpandState::Collapsed) | Some(ExpandState::PartiallyExpanded) => {
                        Plan::Expand
                    }
                    Some(ExpandState::LeafNode) | None => {
                        return DispatchReport::blocked(observation, DispatchBlock::Unsupported)
                    }
                }
            }
            UiaAction::Collapse => {
                if !before.patterns.contains(UiPatternSet::EXPAND_COLLAPSE) {
                    return DispatchReport::blocked(observation, DispatchBlock::Unsupported);
                }
                match before.expand_state {
                    Some(ExpandState::Collapsed) => {
                        return DispatchReport::blocked(
                            observation,
                            DispatchBlock::EffectAlreadySatisfied,
                        )
                    }
                    Some(ExpandState::Expanded) | Some(ExpandState::PartiallyExpanded) => {
                        Plan::Collapse
                    }
                    Some(ExpandState::LeafNode) | None => {
                        return DispatchReport::blocked(observation, DispatchBlock::Unsupported)
                    }
                }
            }
            UiaAction::Invoke | UiaAction::Scroll(_) => {
                return DispatchReport::blocked(observation, DispatchBlock::InvalidAction)
            }
        };
        self.drive(observation, key, at, element, plan)
    }

    fn perform_invoke(
        &mut self,
        observation: ObservationRevision,
        at: Point,
        effect: EffectTarget,
        key: AttemptKey,
    ) -> DispatchReport {
        let effect_at = effect.at();
        if !self.scope.bounds.contains(effect_at) {
            return DispatchReport::blocked(observation, DispatchBlock::OutsideScope);
        }
        let element = match self.backend.resolve_at(at) {
            Ok(element) => element,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        let before = match self.backend.state(&element) {
            Ok(state) => state,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        if let Err(block) = target_ok(&before, &self.scope, at, true) {
            return DispatchReport::blocked(observation, block);
        }
        if !before.patterns.contains(UiPatternSet::INVOKE) {
            return DispatchReport::blocked(observation, DispatchBlock::Unsupported);
        }
        let effect_element = match self.backend.resolve_at(effect_at) {
            Ok(element) => element,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        let effect_state = match self.backend.state(&effect_element) {
            Ok(state) => state,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        if let Err(block) = target_ok(&effect_state, &self.scope, effect_at, false) {
            return DispatchReport::blocked(observation, block);
        }
        if effect.matches(&effect_state) {
            return DispatchReport::blocked(observation, DispatchBlock::EffectAlreadySatisfied);
        }
        self.drive(
            observation,
            key,
            at,
            element,
            Plan::Invoke {
                effect,
                effect_element,
            },
        )
    }

    fn perform_scroll(
        &mut self,
        observation: ObservationRevision,
        at: Point,
        direction: ScrollDirection,
        key: AttemptKey,
    ) -> DispatchReport {
        let element = match self.backend.resolve_at(at) {
            Ok(element) => element,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        let first_state = match self.backend.state(&element) {
            Ok(state) => state,
            Err(block) => return DispatchReport::blocked(observation, block),
        };
        if let Err(block) = target_ok(&first_state, &self.scope, at, false) {
            return DispatchReport::blocked(observation, block);
        }
        let mut current = Some(element);
        let mut chosen: Option<(B::Element, f64)> = None;
        let mut saw_scroll = false;
        let mut boundary = false;
        for _ in 0..10 {
            let Some(candidate) = current else {
                break;
            };
            let state = match self.backend.state(&candidate) {
                Ok(state) => state,
                Err(block) => return DispatchReport::blocked(observation, block),
            };
            if state.password {
                return DispatchReport::blocked(observation, DispatchBlock::PasswordProtected);
            }
            if state.process_id != self.scope.pid {
                return DispatchReport::blocked(observation, DispatchBlock::Protected);
            }
            if !state.bounds.is_empty() && !self.scope.bounds.contains_rect(state.bounds) {
                return DispatchReport::blocked(observation, DispatchBlock::OutsideScope);
            }
            let mut usable_percent: Option<f64> = None;
            if let Some(info) = state.scroll {
                saw_scroll = true;
                let (scrollable, percent) = match direction {
                    ScrollDirection::Up | ScrollDirection::Down => {
                        (info.vertically_scrollable, info.vertical_percent)
                    }
                    ScrollDirection::Left | ScrollDirection::Right => {
                        (info.horizontally_scrollable, info.horizontal_percent)
                    }
                };
                if scrollable && percent.is_finite() && (0.0..=100.0).contains(&percent) {
                    let at_boundary = match direction {
                        ScrollDirection::Up | ScrollDirection::Left => percent <= 0.0,
                        ScrollDirection::Down | ScrollDirection::Right => percent >= 100.0,
                    };
                    if at_boundary {
                        boundary = true;
                    } else if !state.enabled {
                        return DispatchReport::blocked(observation, DispatchBlock::Disabled);
                    } else {
                        usable_percent = Some(percent);
                    }
                }
            }
            if let Some(percent) = usable_percent {
                chosen = Some((candidate, percent));
                break;
            }
            current = match self.backend.parent(&candidate) {
                Ok(parent) => parent,
                Err(block) => return DispatchReport::blocked(observation, block),
            };
        }
        let Some((scroll_element, before)) = chosen else {
            let block = if boundary && saw_scroll {
                DispatchBlock::BoundaryReached
            } else {
                DispatchBlock::Unsupported
            };
            return DispatchReport::blocked(observation, block);
        };
        self.drive(
            observation,
            key,
            at,
            scroll_element,
            Plan::Scroll { direction, before },
        )
    }

    fn drive(
        &mut self,
        observation: ObservationRevision,
        key: AttemptKey,
        at: Point,
        element: B::Element,
        plan: Plan<B::Element>,
    ) -> DispatchReport {
        if let Err(block) = self.quiet(at) {
            return DispatchReport::blocked(observation, block);
        }
        let attempt = match self.ledger.begin(key) {
            Ok(attempt) => attempt,
            Err(LedgerError::Duplicate) => {
                return DispatchReport::blocked(observation, DispatchBlock::Duplicate)
            }
            Err(_) => return DispatchReport::blocked(observation, DispatchBlock::LedgerFull),
        };
        let dispatched = match &plan {
            Plan::Select => self.backend.select(&element),
            Plan::Toggle(_) => self.backend.toggle(&element),
            Plan::Expand => self.backend.expand(&element),
            Plan::Collapse => self.backend.collapse(&element),
            Plan::Invoke { .. } => self.backend.invoke(&element),
            Plan::Scroll { direction, .. } => self.backend.scroll(&element, *direction),
        };
        if dispatched.is_err() {
            let _ = self.ledger.settle(attempt, DeliveryStatus::Uncertain);
            return DispatchReport::uncertain(observation, DispatchBlock::Unknown);
        }
        let start = self.env.now_ms();
        loop {
            match self.verify(&plan, &element) {
                Ok(true) => {
                    let _ = self.ledger.settle(attempt, DeliveryStatus::Confirmed);
                    return DispatchReport::confirmed(observation);
                }
                Ok(false) => {}
                Err(block) => {
                    let _ = self.ledger.settle(attempt, DeliveryStatus::Uncertain);
                    return DispatchReport::uncertain(observation, block);
                }
            }
            if let Err(block) = self.quiet(at) {
                let _ = self.ledger.settle(attempt, DeliveryStatus::Uncertain);
                return DispatchReport::uncertain(observation, block);
            }
            let now = self.env.now_ms();
            if now.saturating_sub(start) >= self.policy.timeout_ms {
                let _ = self.ledger.settle(attempt, DeliveryStatus::Uncertain);
                return DispatchReport::uncertain(observation, DispatchBlock::EffectNotObserved);
            }
            self.env.sleep_ms(self.policy.poll_interval_ms);
        }
    }

    fn verify(
        &mut self,
        plan: &Plan<B::Element>,
        element: &B::Element,
    ) -> Result<bool, DispatchBlock> {
        match plan {
            Plan::Select => {
                let state = self.backend.state(element)?;
                container_ok(&state, &self.scope)?;
                Ok(state.selected == Some(true))
            }
            Plan::Toggle(expected) => {
                let state = self.backend.state(element)?;
                container_ok(&state, &self.scope)?;
                Ok(state.toggled == Some(*expected))
            }
            Plan::Expand => {
                let state = self.backend.state(element)?;
                container_ok(&state, &self.scope)?;
                Ok(state.expand_state == Some(ExpandState::Expanded))
            }
            Plan::Collapse => {
                let state = self.backend.state(element)?;
                container_ok(&state, &self.scope)?;
                Ok(matches!(
                    state.expand_state,
                    Some(ExpandState::Collapsed) | Some(ExpandState::PartiallyExpanded)
                ))
            }
            Plan::Invoke {
                effect,
                effect_element,
            } => {
                let state = self.backend.state(effect_element)?;
                container_ok(&state, &self.scope)?;
                if !state.bounds.contains(effect.at()) {
                    return Err(DispatchBlock::TargetChanged);
                }
                Ok(effect.matches(&state))
            }
            Plan::Scroll { direction, before } => {
                let state = self.backend.state(element)?;
                container_ok(&state, &self.scope)?;
                let Some(info) = state.scroll else {
                    return Ok(false);
                };
                let after = match direction {
                    ScrollDirection::Up | ScrollDirection::Down => info.vertical_percent,
                    ScrollDirection::Left | ScrollDirection::Right => info.horizontal_percent,
                };
                if !after.is_finite() || !(0.0..=100.0).contains(&after) {
                    return Ok(false);
                }
                Ok(match direction {
                    ScrollDirection::Up | ScrollDirection::Left => after < *before,
                    ScrollDirection::Down | ScrollDirection::Right => after > *before,
                })
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Native Windows implementations.
// ---------------------------------------------------------------------------

fn process_signature(pid: u32) -> Result<(String, u64), DispatchBlock> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .map_err(|_| DispatchBlock::Protected)?;
        let mut times = [FILETIME::default(); 4];
        let mut name = [0u16; 2048];
        let mut length = name.len() as u32;
        let ok = process_integrity(process).is_ok()
            && GetProcessTimes(
                process,
                &mut times[0],
                &mut times[1],
                &mut times[2],
                &mut times[3],
            )
            .is_ok()
            && QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(name.as_mut_ptr()),
                &mut length,
            )
            .is_ok();
        let _ = CloseHandle(process);
        if !ok {
            return Err(DispatchBlock::Protected);
        }
        let created =
            (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime);
        Ok((String::from_utf16_lossy(&name[..length as usize]), created))
    }
}

/// Real Win32 revalidation for an [`ActionScope`].
pub struct NativeEnvironment;

impl DispatchEnvironment for NativeEnvironment {
    fn confirm(&mut self, scope: &ActionScope) -> Result<(), DispatchBlock> {
        focus_issue(scope.window).map_err(|issue| match issue {
            ObservationIssue::ProtectedSurface => DispatchBlock::Protected,
            ObservationIssue::ScopeRevoked => DispatchBlock::StopRequested,
            _ => DispatchBlock::FocusChanged,
        })?;
        if owner(scope.window) != scope.pid {
            return Err(DispatchBlock::IdentityReused);
        }
        let (path, created) = process_signature(scope.pid)?;
        if created != scope.created_at {
            return Err(DispatchBlock::IdentityReused);
        }
        if super::observe::protected_application(&path) {
            return Err(DispatchBlock::Protected);
        }
        let rect = window_rect(scope.window).map_err(|_| DispatchBlock::TargetChanged)?;
        if rect != scope.bounds {
            return Err(DispatchBlock::TargetChanged);
        }
        let topology = layout().map_err(|_| DispatchBlock::TopologyChanged)?;
        if topology.revision() != scope.topology {
            return Err(DispatchBlock::TopologyChanged);
        }
        let display = topology
            .display_containing_rect(rect)
            .ok_or(DispatchBlock::TopologyChanged)?;
        if display.id != scope.monitor {
            return Err(DispatchBlock::TopologyChanged);
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as _,
            ..Default::default()
        };
        if unsafe { GetGUIThreadInfo(0, &mut info) }.is_err() || id(info.hwndFocus) != scope.focus {
            return Err(DispatchBlock::FocusChanged);
        }
        Ok(())
    }

    fn activity_tick(&mut self) -> Result<u32, DispatchBlock> {
        interaction().map_err(|_| DispatchBlock::Unknown)
    }

    fn now_ms(&mut self) -> u64 {
        use std::sync::OnceLock;
        use std::time::Instant;
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        let elapsed = ORIGIN.get_or_init(Instant::now).elapsed().as_millis();
        u64::try_from(elapsed).unwrap_or(u64::MAX)
    }

    fn sleep_ms(&mut self, milliseconds: u64) {
        std::thread::sleep(std::time::Duration::from_millis(milliseconds.min(500)));
    }
}

/// Real COM-backed UIA operations constrained to one window/process pair.
pub struct NativeUia {
    automation: IUIAutomation,
    window: WindowId,
    pid: u32,
}

impl NativeUia {
    fn hit_in_scope(&self, at: Point) -> Result<(), DispatchBlock> {
        let hit = unsafe { WindowFromPoint(POINT { x: at.x, y: at.y }) };
        if hit.0.is_null() {
            return Err(DispatchBlock::Occluded);
        }
        let root = unsafe { GetAncestor(hit, GA_ROOT) };
        if id(root) != self.window || owner(id(hit)) != self.pid {
            return Err(DispatchBlock::Occluded);
        }
        Ok(())
    }
}

impl UiaBackend for NativeUia {
    type Element = IUIAutomationElement;

    fn resolve_at(&mut self, at: Point) -> Result<Self::Element, DispatchBlock> {
        self.hit_in_scope(at)?;
        let point = POINT { x: at.x, y: at.y };
        let element = unsafe { self.automation.ElementFromPoint(point) }
            .map_err(|_| DispatchBlock::Occluded)?;
        let pid = unsafe { element.CurrentProcessId() }.map_err(|_| DispatchBlock::Unknown)? as u32;
        if pid != self.pid {
            return Err(DispatchBlock::Protected);
        }
        Ok(element)
    }

    fn confirm_hit(&mut self, at: Point, scope: &ActionScope) -> Result<(), DispatchBlock> {
        if !scope.bounds.contains(at) {
            return Err(DispatchBlock::OutsideScope);
        }
        self.hit_in_scope(at)
    }

    fn state(&mut self, element: &Self::Element) -> Result<ElementState, DispatchBlock> {
        unsafe {
            if element
                .CurrentIsPassword()
                .map_err(|_| DispatchBlock::Unknown)?
                .as_bool()
            {
                return Err(DispatchBlock::PasswordProtected);
            }
            let process_id = element
                .CurrentProcessId()
                .map_err(|_| DispatchBlock::Unknown)? as u32;
            let enabled = element
                .CurrentIsEnabled()
                .map_err(|_| DispatchBlock::Unknown)?
                .as_bool();
            let offscreen = element
                .CurrentIsOffscreen()
                .map_err(|_| DispatchBlock::Unknown)?
                .as_bool();
            let bounds = super::pixels(
                element
                    .CurrentBoundingRectangle()
                    .map_err(|_| DispatchBlock::Unknown)?,
            );
            let mut patterns = UiPatternSet::empty();
            if element
                .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .is_ok()
            {
                patterns = patterns | UiPatternSet::INVOKE;
            }
            if element
                .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .is_ok()
            {
                patterns = patterns | UiPatternSet::SELECTION_ITEM;
            }
            if element
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .is_ok()
            {
                patterns = patterns | UiPatternSet::TOGGLE;
            }
            if element
                .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )
                .is_ok()
            {
                patterns = patterns | UiPatternSet::EXPAND_COLLAPSE;
            }
            if element
                .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
                .is_ok()
            {
                patterns = patterns | UiPatternSet::SCROLL;
            }
            let selected = if patterns.contains(UiPatternSet::SELECTION_ITEM) {
                element
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                    .ok()
                    .and_then(|pattern| pattern.CurrentIsSelected().ok())
                    .map(|value| value.as_bool())
            } else {
                None
            };
            let toggled = if patterns.contains(UiPatternSet::TOGGLE) {
                element
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .ok()
                    .and_then(|pattern| pattern.CurrentToggleState().ok())
                    .and_then(|state| {
                        if state == ToggleState_On {
                            Some(true)
                        } else if state == ToggleState_Off {
                            Some(false)
                        } else {
                            None
                        }
                    })
            } else {
                None
            };
            let expand_state = if patterns.contains(UiPatternSet::EXPAND_COLLAPSE) {
                element
                    .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                        UIA_ExpandCollapsePatternId,
                    )
                    .ok()
                    .and_then(|pattern| pattern.CurrentExpandCollapseState().ok())
                    .and_then(|state| {
                        if state == ExpandCollapseState_Expanded {
                            Some(ExpandState::Expanded)
                        } else if state == ExpandCollapseState_Collapsed {
                            Some(ExpandState::Collapsed)
                        } else if state == ExpandCollapseState_PartiallyExpanded {
                            Some(ExpandState::PartiallyExpanded)
                        } else if state == ExpandCollapseState_LeafNode {
                            Some(ExpandState::LeafNode)
                        } else {
                            None
                        }
                    })
            } else {
                None
            };
            let scroll = if patterns.contains(UiPatternSet::SCROLL) {
                element
                    .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
                    .ok()
                    .and_then(|pattern| {
                        Some(ScrollInfo {
                            vertically_scrollable: pattern
                                .CurrentVerticallyScrollable()
                                .ok()?
                                .as_bool(),
                            horizontally_scrollable: pattern
                                .CurrentHorizontallyScrollable()
                                .ok()?
                                .as_bool(),
                            vertical_percent: pattern.CurrentVerticalScrollPercent().ok()?,
                            horizontal_percent: pattern.CurrentHorizontalScrollPercent().ok()?,
                        })
                    })
            } else {
                None
            };
            Ok(ElementState {
                process_id,
                enabled,
                offscreen,
                password: false,
                bounds,
                patterns,
                selected,
                toggled,
                expand_state,
                scroll,
            })
        }
    }

    fn parent(&mut self, element: &Self::Element) -> Result<Option<Self::Element>, DispatchBlock> {
        let walker =
            unsafe { self.automation.ControlViewWalker() }.map_err(|_| DispatchBlock::Unknown)?;
        Ok(unsafe { walker.GetParentElement(element) }.ok())
    }

    fn invoke(&mut self, element: &Self::Element) -> Result<(), DispatchBlock> {
        let pattern = unsafe {
            element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        }
        .map_err(|_| DispatchBlock::Unsupported)?;
        unsafe { pattern.Invoke() }.map_err(|_| DispatchBlock::Unknown)
    }

    fn select(&mut self, element: &Self::Element) -> Result<(), DispatchBlock> {
        let pattern = unsafe {
            element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                UIA_SelectionItemPatternId,
            )
        }
        .map_err(|_| DispatchBlock::Unsupported)?;
        unsafe { pattern.Select() }.map_err(|_| DispatchBlock::Unknown)
    }

    fn toggle(&mut self, element: &Self::Element) -> Result<(), DispatchBlock> {
        let pattern = unsafe {
            element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
        }
        .map_err(|_| DispatchBlock::Unsupported)?;
        unsafe { pattern.Toggle() }.map_err(|_| DispatchBlock::Unknown)
    }

    fn expand(&mut self, element: &Self::Element) -> Result<(), DispatchBlock> {
        let pattern = unsafe {
            element.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                UIA_ExpandCollapsePatternId,
            )
        }
        .map_err(|_| DispatchBlock::Unsupported)?;
        unsafe { pattern.Expand() }.map_err(|_| DispatchBlock::Unknown)
    }

    fn collapse(&mut self, element: &Self::Element) -> Result<(), DispatchBlock> {
        let pattern = unsafe {
            element.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                UIA_ExpandCollapsePatternId,
            )
        }
        .map_err(|_| DispatchBlock::Unsupported)?;
        unsafe { pattern.Collapse() }.map_err(|_| DispatchBlock::Unknown)
    }

    fn scroll(
        &mut self,
        element: &Self::Element,
        direction: ScrollDirection,
    ) -> Result<(), DispatchBlock> {
        let pattern = unsafe {
            element.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
        }
        .map_err(|_| DispatchBlock::Unsupported)?;
        let (horizontal, vertical) = match direction {
            ScrollDirection::Up => (ScrollAmount_NoAmount, ScrollAmount_LargeDecrement),
            ScrollDirection::Down => (ScrollAmount_NoAmount, ScrollAmount_LargeIncrement),
            ScrollDirection::Left => (ScrollAmount_LargeDecrement, ScrollAmount_NoAmount),
            ScrollDirection::Right => (ScrollAmount_LargeIncrement, ScrollAmount_NoAmount),
        };
        unsafe { pattern.Scroll(horizontal, vertical) }.map_err(|_| DispatchBlock::Unknown)
    }
}

/// Builds a scoped native UIA session for `scope`. The caller must already own
/// authorization for this target and must call [`ScopedUia::arm`] on a COM
/// initialized thread before dispatching.
pub fn scoped_uia(
    scope: ActionScope,
    stop: StopToken,
) -> Result<ScopedUia<NativeUia, NativeEnvironment>, &'static str> {
    let automation = crate::desktop::settings::Automation::new()?.0;
    let backend = NativeUia {
        automation,
        window: scope.window,
        pid: scope.pid,
    };
    Ok(ScopedUia::new(scope, backend, NativeEnvironment, stop))
}

/// Human-readable issue text for callers that only have an issue code.
pub fn describe(issue: ObservationIssue) -> &'static str {
    issue_message(issue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbit_desktop::screen::{DisplayId, TopologyRevision};
    use std::cell::RefCell;
    use std::rc::Rc;

    const AT: Point = Point::new(150, 120);
    const EFFECT_AT: Point = Point::new(170, 130);

    fn scope() -> ActionScope {
        ActionScope {
            window: WindowId(0x100),
            pid: 4242,
            created_at: 777,
            focus: WindowId(0x101),
            monitor: DisplayId(1),
            topology: TopologyRevision(9),
            bounds: Rect::new(100, 100, 400, 300),
        }
    }

    fn target_state() -> ElementState {
        ElementState {
            process_id: 4242,
            enabled: true,
            offscreen: false,
            password: false,
            bounds: Rect::new(140, 100, 60, 40),
            patterns: UiPatternSet::INVOKE
                | UiPatternSet::SELECTION_ITEM
                | UiPatternSet::TOGGLE
                | UiPatternSet::EXPAND_COLLAPSE
                | UiPatternSet::SCROLL,
            selected: Some(false),
            toggled: Some(false),
            expand_state: Some(ExpandState::Collapsed),
            scroll: Some(ScrollInfo {
                vertically_scrollable: true,
                horizontally_scrollable: false,
                vertical_percent: 40.0,
                horizontal_percent: 0.0,
            }),
        }
    }

    fn effect_state() -> ElementState {
        ElementState {
            process_id: 4242,
            enabled: true,
            offscreen: false,
            password: false,
            bounds: Rect::new(160, 110, 60, 40),
            patterns: UiPatternSet::SELECTION_ITEM | UiPatternSet::TOGGLE,
            selected: Some(false),
            toggled: Some(false),
            expand_state: None,
            scroll: None,
        }
    }

    #[derive(Clone, Copy)]
    enum Apply {
        Select(bool),
        Toggle(bool),
        Expand(ExpandState),
        Scroll(f64),
        InvokeEffect,
        None,
    }

    struct Pending {
        polls_left: u32,
        apply: Apply,
    }

    struct MockWorld {
        target: ElementState,
        effect: ElementState,
        pending: Option<Pending>,
        apply_after_polls: u32,
        wrong_effect: bool,
        fail_dispatch: bool,
        occluded: bool,
        confirm_fail_at: Option<u32>,
        tick_change_at: Option<u32>,
        topology_changed: bool,
        confirm_calls: u32,
        tick_calls: u32,
        now_ms: u64,
        sleeps: u32,
        tick: u32,
        stop_after_dispatch: Option<StopToken>,
        invoke_count: u32,
        select_count: u32,
        toggle_count: u32,
        expand_count: u32,
        collapse_count: u32,
        scroll_count: u32,
    }

    impl MockWorld {
        fn new() -> Self {
            Self {
                target: target_state(),
                effect: effect_state(),
                pending: None,
                apply_after_polls: 0,
                wrong_effect: false,
                fail_dispatch: false,
                occluded: false,
                confirm_fail_at: None,
                tick_change_at: None,
                topology_changed: false,
                confirm_calls: 0,
                tick_calls: 0,
                now_ms: 1_000,
                sleeps: 0,
                tick: 7,
                stop_after_dispatch: None,
                invoke_count: 0,
                select_count: 0,
                toggle_count: 0,
                expand_count: 0,
                collapse_count: 0,
                scroll_count: 0,
            }
        }

        fn apply(&mut self, apply: Apply) {
            match apply {
                Apply::Select(value) => self.target.selected = Some(value),
                Apply::Toggle(value) => self.target.toggled = Some(value),
                Apply::Expand(state) => self.target.expand_state = Some(state),
                Apply::Scroll(delta) => {
                    if let Some(info) = &mut self.target.scroll {
                        info.vertical_percent = (info.vertical_percent + delta).clamp(0.0, 100.0);
                    }
                }
                Apply::InvokeEffect => {
                    self.effect.selected = Some(!self.effect.selected.unwrap_or(false));
                }
                Apply::None => {}
            }
        }

        fn total_dispatches(&self) -> u32 {
            self.invoke_count
                + self.select_count
                + self.toggle_count
                + self.expand_count
                + self.collapse_count
                + self.scroll_count
        }

        fn perform(&mut self, kind: MockAction) -> Result<(), DispatchBlock> {
            if self.occluded {
                return Err(DispatchBlock::Occluded);
            }
            if self.fail_dispatch {
                return Err(DispatchBlock::Unknown);
            }
            let apply = match kind {
                MockAction::Invoke => {
                    self.invoke_count += 1;
                    Apply::InvokeEffect
                }
                MockAction::Select => {
                    self.select_count += 1;
                    Apply::Select(true)
                }
                MockAction::Toggle => {
                    self.toggle_count += 1;
                    Apply::Toggle(!self.target.toggled.unwrap_or(false))
                }
                MockAction::Expand => {
                    self.expand_count += 1;
                    Apply::Expand(ExpandState::Expanded)
                }
                MockAction::Collapse => {
                    self.collapse_count += 1;
                    Apply::Expand(ExpandState::Collapsed)
                }
                MockAction::Scroll(direction) => {
                    self.scroll_count += 1;
                    Apply::Scroll(match direction {
                        ScrollDirection::Up => -15.0,
                        ScrollDirection::Down => 15.0,
                        _ => 0.0,
                    })
                }
            };
            let apply = if self.wrong_effect {
                match apply {
                    Apply::Select(_) => Apply::Select(false),
                    Apply::Toggle(_) => Apply::Toggle(self.target.toggled.unwrap_or(false)),
                    Apply::Expand(_) => {
                        Apply::Expand(self.target.expand_state.unwrap_or(ExpandState::Collapsed))
                    }
                    Apply::Scroll(_) => Apply::Scroll(0.0),
                    other => other,
                }
            } else {
                apply
            };
            if let Some(stop) = &self.stop_after_dispatch {
                stop.request_stop();
            }
            if self.apply_after_polls == 0 {
                self.apply(apply);
            } else if self.apply_after_polls != u32::MAX {
                self.pending = Some(Pending {
                    polls_left: self.apply_after_polls,
                    apply,
                });
            }
            Ok(())
        }
    }

    #[derive(Clone, Copy)]
    enum MockAction {
        Invoke,
        Select,
        Toggle,
        Expand,
        Collapse,
        Scroll(ScrollDirection),
    }

    #[derive(Clone)]
    struct MockUia {
        world: Rc<RefCell<MockWorld>>,
    }

    impl UiaBackend for MockUia {
        type Element = usize;

        fn resolve_at(&mut self, at: Point) -> Result<usize, DispatchBlock> {
            let world = self.world.borrow();
            if world.occluded {
                return Err(DispatchBlock::Occluded);
            }
            let id = usize::from(at == EFFECT_AT);
            let state = if id == 0 {
                &world.target
            } else {
                &world.effect
            };
            if state.password {
                return Err(DispatchBlock::PasswordProtected);
            }
            if !state.bounds.contains(at) {
                return Err(DispatchBlock::OutsideScope);
            }
            Ok(id)
        }

        fn state(&mut self, element: &usize) -> Result<ElementState, DispatchBlock> {
            let world = self.world.borrow();
            Ok(if *element == 0 {
                world.target.clone()
            } else {
                world.effect.clone()
            })
        }

        fn parent(&mut self, _element: &usize) -> Result<Option<usize>, DispatchBlock> {
            Ok(None)
        }

        fn confirm_hit(&mut self, at: Point, scope: &ActionScope) -> Result<(), DispatchBlock> {
            let world = self.world.borrow();
            if world.occluded {
                return Err(DispatchBlock::Occluded);
            }
            if !scope.bounds.contains(at) {
                return Err(DispatchBlock::OutsideScope);
            }
            Ok(())
        }

        fn invoke(&mut self, _element: &usize) -> Result<(), DispatchBlock> {
            self.world.borrow_mut().perform(MockAction::Invoke)
        }
        fn select(&mut self, _element: &usize) -> Result<(), DispatchBlock> {
            self.world.borrow_mut().perform(MockAction::Select)
        }
        fn toggle(&mut self, _element: &usize) -> Result<(), DispatchBlock> {
            self.world.borrow_mut().perform(MockAction::Toggle)
        }
        fn expand(&mut self, _element: &usize) -> Result<(), DispatchBlock> {
            self.world.borrow_mut().perform(MockAction::Expand)
        }
        fn collapse(&mut self, _element: &usize) -> Result<(), DispatchBlock> {
            self.world.borrow_mut().perform(MockAction::Collapse)
        }
        fn scroll(
            &mut self,
            _element: &usize,
            direction: ScrollDirection,
        ) -> Result<(), DispatchBlock> {
            self.world
                .borrow_mut()
                .perform(MockAction::Scroll(direction))
        }
    }

    struct MockEnv {
        world: Rc<RefCell<MockWorld>>,
    }

    impl DispatchEnvironment for MockEnv {
        fn confirm(&mut self, _scope: &ActionScope) -> Result<(), DispatchBlock> {
            let mut world = self.world.borrow_mut();
            world.confirm_calls += 1;
            if world
                .confirm_fail_at
                .is_some_and(|at| world.confirm_calls >= at)
            {
                return Err(DispatchBlock::FocusChanged);
            }
            if world.topology_changed {
                return Err(DispatchBlock::TopologyChanged);
            }
            Ok(())
        }

        fn activity_tick(&mut self) -> Result<u32, DispatchBlock> {
            let mut world = self.world.borrow_mut();
            world.tick_calls += 1;
            if world
                .tick_change_at
                .is_some_and(|at| world.tick_calls >= at)
            {
                return Ok(world.tick + 1);
            }
            Ok(world.tick)
        }

        fn now_ms(&mut self) -> u64 {
            self.world.borrow().now_ms
        }

        fn sleep_ms(&mut self, milliseconds: u64) {
            let mut world = self.world.borrow_mut();
            world.now_ms += milliseconds;
            world.sleeps += 1;
            let fire = match &mut world.pending {
                Some(pending) => {
                    if pending.polls_left > 0 {
                        pending.polls_left -= 1;
                    }
                    pending.polls_left == 0
                }
                None => false,
            };
            if fire {
                if let Some(pending) = world.pending.take() {
                    world.apply(pending.apply);
                }
            }
        }
    }

    fn new_world() -> Rc<RefCell<MockWorld>> {
        Rc::new(RefCell::new(MockWorld::new()))
    }

    fn machine(world: &Rc<RefCell<MockWorld>>, stop: StopToken) -> ScopedUia<MockUia, MockEnv> {
        let mut machine = ScopedUia::new(
            scope(),
            MockUia {
                world: world.clone(),
            },
            MockEnv {
                world: world.clone(),
            },
            stop,
        );
        machine = machine.with_policy(VerifyPolicy {
            poll_interval_ms: 40,
            timeout_ms: 400,
        });
        machine.arm().unwrap();
        machine
    }

    fn revision(value: u64) -> ObservationRevision {
        ObservationRevision(value)
    }

    #[test]
    fn select_confirms_semantically_and_duplicate_is_never_redispatched() {
        let world = new_world();
        let mut ui = machine(&world, StopToken::default());
        let first = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(first.status, DeliveryStatus::Confirmed);
        assert!(first.dispatched && first.block.is_none());
        assert_eq!(first.observation, revision(1));
        assert_eq!(world.borrow().select_count, 1);
        assert_eq!(world.borrow().target.selected, Some(true));

        let duplicate = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(duplicate.status, DeliveryStatus::NotDispatched);
        assert_eq!(duplicate.block, Some(DispatchBlock::Duplicate));
        assert!(!duplicate.dispatched);
        assert_eq!(world.borrow().select_count, 1);

        // A fresh observation still cannot re-select an already selected item.
        let already = ui.perform(revision(2), AT, UiaAction::Select, None);
        assert_eq!(already.block, Some(DispatchBlock::EffectAlreadySatisfied));
        assert_eq!(world.borrow().select_count, 1);
        assert_eq!(ui.backend().world.borrow().total_dispatches(), 1);
    }

    #[test]
    fn unarmed_or_stopped_sessions_never_dispatch() {
        let world = new_world();
        let stop = StopToken::default();
        let mut unarmed = ScopedUia::new(
            scope(),
            MockUia {
                world: world.clone(),
            },
            MockEnv {
                world: world.clone(),
            },
            stop.clone(),
        );
        let report = unarmed.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(report.block, Some(DispatchBlock::StaleObservation));
        assert_eq!(report.status, DeliveryStatus::NotDispatched);
        assert_eq!(world.borrow().total_dispatches(), 0);

        stop.request_stop();
        assert_eq!(unarmed.arm(), Err(DispatchBlock::StopRequested));
        let report = unarmed.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(report.block, Some(DispatchBlock::StopRequested));
        assert_eq!(world.borrow().total_dispatches(), 0);
    }

    #[test]
    fn human_activity_after_baseline_blocks_dispatch_until_explicit_rearm() {
        let world = new_world();
        let mut ui = machine(&world, StopToken::default());
        world.borrow_mut().tick = 8;
        let blocked = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(blocked.status, DeliveryStatus::NotDispatched);
        assert_eq!(blocked.block, Some(DispatchBlock::UserActivity));
        assert_eq!(world.borrow().total_dispatches(), 0);

        ui.arm().unwrap();
        let allowed = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(allowed.status, DeliveryStatus::Confirmed);
        assert_eq!(world.borrow().select_count, 1);
    }

    #[test]
    fn occluded_focus_lost_topology_and_out_of_scope_targets_are_refused() {
        let world = new_world();
        let mut ui = machine(&world, StopToken::default());

        let outside = ui.perform(revision(1), Point::new(50, 50), UiaAction::Select, None);
        assert_eq!(outside.block, Some(DispatchBlock::OutsideScope));
        let miss = ui.perform(revision(1), Point::new(110, 105), UiaAction::Select, None);
        assert_eq!(miss.block, Some(DispatchBlock::OutsideScope));

        world.borrow_mut().occluded = true;
        let covered = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(covered.block, Some(DispatchBlock::Occluded));
        world.borrow_mut().occluded = false;

        world.borrow_mut().topology_changed = true;
        let changed = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(changed.block, Some(DispatchBlock::TopologyChanged));
        world.borrow_mut().topology_changed = false;

        let fail_at = world.borrow().confirm_calls + 2;
        world.borrow_mut().confirm_fail_at = Some(fail_at);
        let focus = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(focus.block, Some(DispatchBlock::FocusChanged));
        assert_eq!(world.borrow().total_dispatches(), 0);
        assert_eq!(world.borrow().target.selected, Some(false));
    }

    #[test]
    fn password_disabled_and_missing_patterns_block_before_any_dispatch() {
        for mutate in [
            |state: &mut ElementState| state.password = true,
            |state: &mut ElementState| state.enabled = false,
            |state: &mut ElementState| state.offscreen = true,
            |state: &mut ElementState| {
                state.process_id = 9999;
            },
            |state: &mut ElementState| {
                state.bounds = Rect::new(900, 900, 20, 20);
            },
            |state: &mut ElementState| {
                state.patterns = state.patterns.union(UiPatternSet::INVOKE);
                state.selected = None;
            },
        ] {
            let world = new_world();
            mutate(&mut world.borrow_mut().target);
            let mut ui = machine(&world, StopToken::default());
            let report = ui.perform(revision(1), AT, UiaAction::Select, None);
            assert_eq!(report.status, DeliveryStatus::NotDispatched);
            assert!(report.block.is_some());
            assert!(!report.dispatched);
            assert_eq!(world.borrow().total_dispatches(), 0);
        }

        type Mutation = fn(&mut ElementState);
        let cases: [(Mutation, UiaAction, DispatchBlock); 5] = [
            (
                |state: &mut ElementState| state.patterns = UiPatternSet::INVOKE,
                UiaAction::Select,
                DispatchBlock::Unsupported,
            ),
            (
                |state: &mut ElementState| state.toggled = None,
                UiaAction::Toggle,
                DispatchBlock::Unsupported,
            ),
            (
                |state: &mut ElementState| state.expand_state = Some(ExpandState::LeafNode),
                UiaAction::Expand,
                DispatchBlock::Unsupported,
            ),
            (
                |state: &mut ElementState| {
                    state.scroll = None;
                },
                UiaAction::Scroll(ScrollDirection::Down),
                DispatchBlock::Unsupported,
            ),
            (
                |state: &mut ElementState| state.expand_state = Some(ExpandState::Expanded),
                UiaAction::Expand,
                DispatchBlock::EffectAlreadySatisfied,
            ),
        ];
        for (mutate, action, expected) in cases {
            let world = new_world();
            mutate(&mut world.borrow_mut().target);
            let mut ui = machine(&world, StopToken::default());
            let report = ui.perform(revision(1), AT, action, None);
            assert_eq!(report.status, DeliveryStatus::NotDispatched, "{action:?}");
            assert_eq!(report.block, Some(expected), "{action:?}");
            assert_eq!(world.borrow().total_dispatches(), 0);
        }
    }

    #[test]
    fn delayed_toggle_effect_is_polled_until_confirmed() {
        let world = new_world();
        world.borrow_mut().apply_after_polls = 3;
        let mut ui = machine(&world, StopToken::default());
        let report = ui.perform(revision(1), AT, UiaAction::Toggle, None);
        assert_eq!(report.status, DeliveryStatus::Confirmed);
        assert_eq!(world.borrow().toggle_count, 1);
        assert_eq!(world.borrow().sleeps, 3);
        assert_eq!(world.borrow().target.toggled, Some(true));
    }

    #[test]
    fn unobserved_effect_times_out_uncertain_and_requires_a_fresh_observation() {
        let world = new_world();
        world.borrow_mut().apply_after_polls = u32::MAX;
        let mut ui = machine(&world, StopToken::default());
        let report = ui.perform(revision(1), AT, UiaAction::Toggle, None);
        assert_eq!(report.status, DeliveryStatus::Uncertain);
        assert_eq!(report.block, Some(DispatchBlock::EffectNotObserved));
        assert!(report.dispatched);
        assert_eq!(world.borrow().toggle_count, 1);
        assert_eq!(world.borrow().sleeps, 10);
        assert_eq!(world.borrow().target.toggled, Some(false));

        let retry = ui.perform(revision(1), AT, UiaAction::Toggle, None);
        assert_eq!(retry.block, Some(DispatchBlock::Duplicate));
        assert_eq!(world.borrow().toggle_count, 1);

        // Same observation revision with identical action stays blocked even
        // after the ledger has settled to Uncertain.
        let again = ui.perform(revision(1), AT, UiaAction::Toggle, None);
        assert_eq!(again.block, Some(DispatchBlock::Duplicate));

        // A fresh observation is a new, explicitly approved attempt.
        let fresh = ui.perform(revision(2), AT, UiaAction::Toggle, None);
        assert_eq!(fresh.status, DeliveryStatus::Uncertain);
        assert_eq!(world.borrow().toggle_count, 2);
    }

    #[test]
    fn mismatched_or_wrong_effect_is_never_reported_confirmed() {
        let world = new_world();
        world.borrow_mut().wrong_effect = true;
        world.borrow_mut().apply_after_polls = 1;
        let mut ui = machine(&world, StopToken::default());
        let report = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(report.status, DeliveryStatus::Uncertain);
        assert_eq!(report.block, Some(DispatchBlock::EffectNotObserved));
        assert_eq!(world.borrow().select_count, 1);
        assert_eq!(world.borrow().target.selected, Some(false));
    }

    #[test]
    fn invoke_requires_and_confirms_an_explicit_effect_target() {
        let world = new_world();
        let mut ui = machine(&world, StopToken::default());
        let missing = ui.perform(revision(1), AT, UiaAction::Invoke, None);
        assert_eq!(missing.block, Some(DispatchBlock::MissingEffectSpec));
        assert_eq!(world.borrow().invoke_count, 0);

        world.borrow_mut().target.patterns = UiPatternSet::SELECTION_ITEM;
        let unsupported = ui.perform(
            revision(1),
            AT,
            UiaAction::Invoke,
            Some(EffectTarget::Selected {
                at: EFFECT_AT,
                expected: true,
            }),
        );
        assert_eq!(unsupported.block, Some(DispatchBlock::Unsupported));
        world.borrow_mut().target.patterns = target_state().patterns;

        world.borrow_mut().effect.selected = Some(true);
        let already = ui.perform(
            revision(1),
            AT,
            UiaAction::Invoke,
            Some(EffectTarget::Selected {
                at: EFFECT_AT,
                expected: true,
            }),
        );
        assert_eq!(already.block, Some(DispatchBlock::EffectAlreadySatisfied));
        assert_eq!(world.borrow().invoke_count, 0);

        world.borrow_mut().effect.selected = Some(false);
        world.borrow_mut().apply_after_polls = 2;
        let report = ui.perform(
            revision(1),
            AT,
            UiaAction::Invoke,
            Some(EffectTarget::Selected {
                at: EFFECT_AT,
                expected: true,
            }),
        );
        assert_eq!(report.status, DeliveryStatus::Confirmed);
        assert_eq!(world.borrow().invoke_count, 1);
        assert_eq!(world.borrow().effect.selected, Some(true));
        assert_eq!(world.borrow().sleeps, 2);

        // Different expected effect is a different action fingerprint.
        world.borrow_mut().effect.selected = Some(true);
        world.borrow_mut().apply_after_polls = 0;
        let wrong = ui.perform(
            revision(1),
            AT,
            UiaAction::Invoke,
            Some(EffectTarget::Toggled {
                at: EFFECT_AT,
                expected: true,
            }),
        );
        assert_eq!(wrong.status, DeliveryStatus::Uncertain);
        assert_eq!(world.borrow().invoke_count, 2);
    }

    #[test]
    fn scroll_verifies_percent_movement_and_blocks_boundaries() {
        let world = new_world();
        world.borrow_mut().apply_after_polls = 1;
        let mut ui = machine(&world, StopToken::default());
        let report = ui.perform(
            revision(1),
            AT,
            UiaAction::Scroll(ScrollDirection::Down),
            None,
        );
        assert_eq!(report.status, DeliveryStatus::Confirmed);
        assert_eq!(world.borrow().scroll_count, 1);
        assert_eq!(world.borrow().target.scroll.unwrap().vertical_percent, 55.0);

        world.borrow_mut().apply_after_polls = 0;
        world
            .borrow_mut()
            .target
            .scroll
            .as_mut()
            .unwrap()
            .vertical_percent = 100.0;
        let bottom = ui.perform(
            revision(2),
            AT,
            UiaAction::Scroll(ScrollDirection::Down),
            None,
        );
        assert_eq!(bottom.block, Some(DispatchBlock::BoundaryReached));
        world
            .borrow_mut()
            .target
            .scroll
            .as_mut()
            .unwrap()
            .vertical_percent = 0.0;
        let top = ui.perform(
            revision(2),
            AT,
            UiaAction::Scroll(ScrollDirection::Up),
            None,
        );
        assert_eq!(top.block, Some(DispatchBlock::BoundaryReached));
        assert_eq!(world.borrow().scroll_count, 1);

        world.borrow_mut().target.scroll = None;
        let missing = ui.perform(
            revision(2),
            AT,
            UiaAction::Scroll(ScrollDirection::Down),
            None,
        );
        assert_eq!(missing.block, Some(DispatchBlock::Unsupported));
        assert_eq!(world.borrow().scroll_count, 1);

        world.borrow_mut().target = target_state();
        world.borrow_mut().wrong_effect = true;
        let stuck = ui.perform(
            revision(3),
            AT,
            UiaAction::Scroll(ScrollDirection::Down),
            None,
        );
        assert_eq!(stuck.status, DeliveryStatus::Uncertain);
        assert_eq!(stuck.block, Some(DispatchBlock::EffectNotObserved));
    }

    #[test]
    fn user_activity_or_focus_change_during_verification_is_uncertain() {
        // Focus loss after dispatch.
        let world = new_world();
        world.borrow_mut().apply_after_polls = 3;
        world.borrow_mut().confirm_fail_at = Some(4);
        let mut ui = machine(&world, StopToken::default());
        let report = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(report.status, DeliveryStatus::Uncertain);
        assert_eq!(report.block, Some(DispatchBlock::FocusChanged));
        assert!(report.dispatched);
        assert_eq!(world.borrow().select_count, 1);
        assert_eq!(world.borrow().target.selected, Some(false));
        // Still blocked by the changed environment; no dispatch occurs.
        let blocked = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(blocked.block, Some(DispatchBlock::FocusChanged));
        assert_eq!(world.borrow().select_count, 1);
        // Once the environment is quiet again, the same observation revision
        // still cannot re-dispatch: the ledger refuses the duplicate.
        world.borrow_mut().confirm_fail_at = None;
        world.borrow_mut().apply_after_polls = 0;
        let retry = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(retry.block, Some(DispatchBlock::Duplicate));
        assert_eq!(world.borrow().select_count, 1);

        // User input after dispatch.
        let world = new_world();
        world.borrow_mut().apply_after_polls = 3;
        world.borrow_mut().tick_change_at = Some(4);
        let mut ui = machine(&world, StopToken::default());
        let report = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(report.status, DeliveryStatus::Uncertain);
        assert_eq!(report.block, Some(DispatchBlock::UserActivity));
        assert_eq!(world.borrow().select_count, 1);
        assert_eq!(world.borrow().target.selected, Some(false));
    }

    #[test]
    fn stop_or_dispatch_error_is_uncertain_and_never_retried_in_place() {
        let world = new_world();
        let stop = StopToken::default();
        world.borrow_mut().apply_after_polls = 3;
        world.borrow_mut().stop_after_dispatch = Some(stop.clone());
        let mut ui = machine(&world, stop);
        let report = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(report.status, DeliveryStatus::Uncertain);
        assert_eq!(report.block, Some(DispatchBlock::StopRequested));
        assert_eq!(world.borrow().select_count, 1);
        assert_eq!(world.borrow().target.selected, Some(false));
        let retry = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(retry.block, Some(DispatchBlock::StopRequested));

        let world = new_world();
        world.borrow_mut().fail_dispatch = true;
        let mut ui = machine(&world, StopToken::default());
        let failed = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(failed.status, DeliveryStatus::Uncertain);
        assert_eq!(failed.block, Some(DispatchBlock::Unknown));
        let duplicate = ui.perform(revision(1), AT, UiaAction::Select, None);
        assert_eq!(duplicate.block, Some(DispatchBlock::Duplicate));
        world.borrow_mut().fail_dispatch = false;
        let fresh = ui.perform(revision(2), AT, UiaAction::Select, None);
        assert_eq!(fresh.status, DeliveryStatus::Confirmed);
        assert_eq!(world.borrow().select_count, 1);
    }

    #[test]
    fn expand_and_collapse_verify_states_and_fingerprints_bind_expected_effect() {
        let world = new_world();
        let mut ui = machine(&world, StopToken::default());
        let expand = ui.perform(revision(1), AT, UiaAction::Expand, None);
        assert_eq!(expand.status, DeliveryStatus::Confirmed);
        assert_eq!(
            world.borrow().target.expand_state,
            Some(ExpandState::Expanded)
        );
        let again = ui.perform(revision(2), AT, UiaAction::Expand, None);
        assert_eq!(again.block, Some(DispatchBlock::EffectAlreadySatisfied));
        world.borrow_mut().target.expand_state = Some(ExpandState::PartiallyExpanded);
        let collapse = ui.perform(revision(3), AT, UiaAction::Collapse, None);
        assert_eq!(collapse.status, DeliveryStatus::Confirmed);
        assert_eq!(
            world.borrow().target.expand_state,
            Some(ExpandState::Collapsed)
        );
        let again = ui.perform(revision(4), AT, UiaAction::Collapse, None);
        assert_eq!(again.block, Some(DispatchBlock::EffectAlreadySatisfied));
        assert_eq!(world.borrow().expand_count, 1);
        assert_eq!(world.borrow().collapse_count, 1);

        let a = uia_fingerprint(
            AT,
            UiaAction::Invoke,
            Some(&EffectTarget::Selected {
                at: EFFECT_AT,
                expected: true,
            }),
        );
        let b = uia_fingerprint(
            AT,
            UiaAction::Invoke,
            Some(&EffectTarget::Selected {
                at: EFFECT_AT,
                expected: false,
            }),
        );
        let c = uia_fingerprint(
            AT,
            UiaAction::Invoke,
            Some(&EffectTarget::Toggled {
                at: EFFECT_AT,
                expected: true,
            }),
        );
        let d = uia_fingerprint(AT, UiaAction::Toggle, None);
        let e = uia_fingerprint(AT, UiaAction::Scroll(ScrollDirection::Down), None);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
        assert_ne!(d, e);
        assert_eq!(
            a,
            uia_fingerprint(
                AT,
                UiaAction::Invoke,
                Some(&EffectTarget::Selected {
                    at: EFFECT_AT,
                    expected: true
                })
            )
        );
    }
}
