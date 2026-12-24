//! Process-local coordinator. Only the owner thread executes actions. No slow
//! calls or OS operations under the mutex. StopToken also covers UI stalls.
use super::{
    agent::{safe_text, Effect, Mode, Scope, Step},
    Fallible,
};
use orbit_desktop::{
    input::{InputAction, MouseButton},
    job::JobId,
    runtime::StopToken,
    screen::{DisplayId, DisplayTopology, Rect, ScreenFrame, WindowId},
};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard, OnceLock,
    },
    time::{Duration, Instant},
};

#[path = "core_provider.rs"]
pub(super) mod provider;
#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
#[path = "core_workers.rs"]
pub(super) mod workers;
pub(super) use workers::validate_preview;

const STALE: &str =
    "Expired intent, observation, target or permission. Re-observe before continuing.";
const BUSY: &str = "Waiting for cleanup. New work disabled.";
const TIMEOUT: Duration = Duration::from_secs(180);
const CAPACITY: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub session: SessionId,
    pub job: JobId,
    pub intent: u64,
    pub observation: u64,
    pub epoch: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetIdentity {
    pub root: WindowId,
    pub focus: WindowId,
    pub pid: u32,
    pub born: u64,
    pub monitor: DisplayId,
    pub rect: Rect,
    pub layout: DisplayTopology,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Microphone,
    LocalCapture,
    RemoteAudio,
    RemoteImage,
    Text,
    Annotate,
    Control,
    Consequential,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Display(InputAction),
    Desktop(Step),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepProposal {
    pub stamp: Stamp,
    pub target: TargetIdentity,
    pub action: Action,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Listening,
    Transcribing,
    Understanding,
    Observing,
    Planning,
    Approval,
    Executing,
    Verifying,
    Waiting,
    Paused,
    UserTakeover,
    Stopping,
    Stopped,
    Failed,
    Completed,
}
#[derive(Debug, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "Frozen by-value event contract, ring capped at 32 entries"
)]
pub enum Event {
    State(State),
    PartialTranscript(String),
    FinalTranscript(String),
    TextDelta(String),
    ObservationReady,
    ProposalReady(StepProposal),
    ApprovalNeeded(Capability),
    UserTakeover,
    StopRequested,
    CleanupResult(bool),
}
#[derive(Debug, PartialEq, Eq)]
pub struct Envelope {
    pub stamp: Stamp,
    pub event: Event,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Mic,
    Asr,
    Observation,
    Provider,
}

pub struct SessionCoordinator(Mutex<Inner>);
static IDS: AtomicU64 = AtomicU64::new(1);
type UiSender = std::sync::mpsc::Sender<super::worker::Message>;

pub fn coordinator() -> &'static SessionCoordinator {
    static CORE: OnceLock<SessionCoordinator> = OnceLock::new();
    CORE.get_or_init(SessionCoordinator::new)
}

// Move-only receipt. Only the owner converts a reviewed proposal into one.
pub(super) struct Grant {
    proposal: StepProposal,
    issued: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Route {
    Observe,
    Display,
    Desktop(Mode),
}
struct Active {
    user_intent: Option<super::command::Intent>,
    route: Route,
    verified_steps: u32,
    sent: bool,
    stamp: Stamp,
    root: StopToken,
    token: StopToken,
    started: Instant,
    target: Option<TargetIdentity>,
    observation: Option<Instant>,
    pending: Option<StepProposal>,
    switching: Option<StepProposal>,
    approved: bool,
    uncertain: bool,
    speech: bool,
    correction: Option<String>,
    replacement: Option<UiSender>,
    finishing: bool,
    muted: bool,
    workers: [Option<StopToken>; 4],
    cleanup_failed: bool,
}
#[derive(Default)]
struct Access {
    windows: Vec<super::control::Window>,
    full: bool,
    desktop: bool,
}
struct Inner {
    voice: Option<(Stamp, StopToken)>,
    access: Access,
    registry: orbit_desktop::provider::CapabilityRegistry,
    stream: Option<orbit_desktop::provider::ReadinessKey>,
    session: SessionId,
    epoch: u64,
    state: State,
    active: Option<Active>,
    events: VecDeque<Envelope>,
}
impl Active {
    fn can_control(&self) -> bool {
        self.user_intent == Some(super::command::Intent::Act)
    }
}
impl Inner {
    fn check(&self, s: Stamp) -> Fallible<&Active> {
        let a = self.active.as_ref().ok_or(STALE)?;
        a.token.check()?;
        if a.stamp != s || a.started.elapsed() >= TIMEOUT || a.cleanup_failed {
            return Err(STALE);
        }
        Ok(a)
    }
    fn emit(&mut self, event: Event) {
        if let Some(a) = &self.active {
            if self.events.len() == CAPACITY {
                self.events.pop_front();
            }
            self.events.push_back(Envelope {
                stamp: a.stamp,
                event,
            });
        }
    }
    fn transition(&mut self, state: State) {
        self.state = state;
        self.emit(Event::State(state));
    }
    fn cancel(&mut self, state: State) {
        if let Some((_, v)) = self.voice.take() {
            v.request_stop();
        }
        self.access = Access::default();
        let Some(a) = self.active.as_mut() else {
            return;
        };
        if self.state == State::Stopping {
            return;
        }
        a.token.request_stop();
        super::perf::event("gate closed");
        a.pending = None;
        a.correction = None;
        self.events.clear();
        if state == State::Stopping {
            self.emit(Event::StopRequested);
        }
        if state == State::UserTakeover {
            self.emit(Event::UserTakeover);
        }
        self.transition(state);
    }
}
impl SessionCoordinator {
    fn new() -> Self {
        Self(Mutex::new(Inner {
            voice: None,
            access: Access::default(),
            registry: Default::default(),
            stream: None,
            session: SessionId(IDS.fetch_add(1, Ordering::Relaxed)),
            epoch: 0,
            state: State::Idle,
            active: None,
            events: VecDeque::new(),
        }))
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        let mut i = self.0.lock().expect("Coordinator unavailable");
        if i.active.as_ref().is_some_and(|a| a.root.cancelled()) {
            i.cancel(State::Stopping)
        }
        i
    }
    pub fn snapshot(&self) -> (Option<Stamp>, State) {
        let i = self.lock();
        (i.active.as_ref().map(|a| a.stamp), i.state)
    }
    pub fn poll(&self) -> Option<Envelope> {
        self.lock().events.pop_front()
    }
    pub(super) fn new_session(&self) -> Fallible<()> {
        let mut i = self.lock();
        if i.active.is_some() {
            return Err(BUSY);
        }
        if let Some((_, v)) = i.voice.take() {
            v.request_stop();
        }
        i.session = SessionId(IDS.fetch_add(1, Ordering::Relaxed));
        i.access = Access::default();
        i.registry = Default::default();
        i.stream = None;
        i.events.clear();
        i.state = State::Idle;
        drop(i);
        super::services::reset_transport();
        Ok(())
    }
    pub fn select_windows(&self, windows: Vec<super::control::Window>, full: bool) -> Fallible<()> {
        let mut i = self.lock();
        if i.active.is_some() {
            return Err(BUSY);
        }
        if full && windows.is_empty()
            || windows.iter().enumerate().any(|(index, w)| {
                w.path.ends_with("\\notepad.exe")
                    || windows[..index].iter().any(|other| other.root == w.root)
            })
        {
            return Err("Select distinct windows. Restored Notepad documents are excluded.");
        }
        i.access = Access {
            windows,
            full,
            desktop: false,
        };
        Ok(())
    }
    pub fn grant_desktop(&self) -> Fallible<()> {
        let mut i = self.lock();
        if i.active.is_some() {
            return Err(BUSY);
        }
        i.access = Access {
            desktop: true,
            full: true,
            windows: Vec::new(),
        };
        Ok(())
    }
    pub fn desktop_wide(&self) -> bool {
        self.lock().access.desktop
    }
    // Freeze the actual slot map for one observation. No OS calls under lock.
    pub fn catalog_windows(
        &self,
        s: Stamp,
        current: &TargetIdentity,
        windows: Vec<super::control::Window>,
    ) -> Fallible<()> {
        let mut i = self.lock();
        let a = i.check(s)?;
        if !i.access.desktop
            || a.target.as_ref() != Some(current)
            || a.uncertain
            || a.pending.is_some()
            || a.observation.is_none()
            || !windows.iter().any(|w| w.matches(current))
        {
            return Err(STALE);
        }
        i.access.windows = windows;
        Ok(())
    }
    pub fn bound_to(&self, w: &super::control::Window) -> bool {
        self.lock()
            .active
            .as_ref()
            .and_then(|a| a.target.as_ref())
            .is_some_and(|t| w.matches(t))
    }
    pub fn windows(&self) -> Vec<super::control::Window> {
        self.lock().access.windows.clone()
    }
    pub fn full(&self) -> bool {
        self.lock().access.full
    }
    // Only local observation, exact editor operations and reversible navigation.
    // Neither transport nor consequential operations can consume this grant.
    pub fn covered(&self, s: Stamp, t: &TargetIdentity, cap: Capability) -> Fallible<bool> {
        let i = self.lock();
        let a = i.check(s)?;
        if !i.access.full {
            return Ok(false);
        }
        if !i.access.desktop && !i.access.windows.iter().any(|w| w.matches(t)) {
            return Err("Outside Selected Windows. Revoke or select the intended window again.");
        }
        if a.target.as_ref().is_some_and(|v| v != t) {
            return Err(STALE);
        }
        Ok(match cap {
            Capability::LocalCapture => a.target.as_ref().is_none_or(|cur| cur == t),
            Capability::Control => {
                a.can_control()
                    && matches!(a.route, Route::Desktop(Mode::Navigate | Mode::Local))
                    && a.target.as_ref() == Some(t)
                    && !a.uncertain
                    && !a.speech
            }
            _ => false,
        })
    }
    pub fn switch_target(&self, s: Stamp, index: usize) -> Fallible<super::control::Window> {
        let i = self.lock();
        let a = i.check(s)?;
        let w = i.access.windows.get(index).ok_or(STALE)?;
        if a.target
            .as_ref()
            .is_none_or(|t| t.root == w.root || !i.access.windows.iter().any(|v| v.matches(t)))
        {
            return Err(STALE);
        }
        Ok(w.clone())
    }
    pub fn switched(&self, s: Stamp, t: &TargetIdentity) -> Fallible<()> {
        let mut i = self.lock();
        let a = i.check(s)?;
        let Some(StepProposal {
            action: Action::Desktop(step),
            ..
        }) = &a.switching
        else {
            return Err(STALE);
        };
        if step.operation != super::agent::Op::Switch
            || !a.uncertain
            || i.state != State::Verifying
            || !i.access.windows.get(step.x as usize).is_some_and(|w| {
                let mut slot = w.clone();
                if i.access.desktop && t.focus.0 != 0 {
                    slot.edit = t.focus;
                }
                slot.matches(t)
            })
            || a.workers.iter().any(Option::is_some)
        {
            return Err(STALE);
        }
        let a = i.active.as_mut().unwrap();
        a.target = Some(t.clone());
        a.switching = None;
        a.uncertain = false;
        a.verified_steps += 1;
        a.stamp.observation += 1;
        i.transition(State::Observing);
        Ok(())
    }
    // A UIA field operation can move HWND focus to the browser renderer.
    // The verified element, origin and process must still be the approved ones.
    pub fn field_verified(&self, s: Stamp, t: &TargetIdentity) -> Fallible<()> {
        let mut i = self.lock();
        let a = i.check(s)?;
        let Some(StepProposal {
            action: Action::Desktop(step),
            target,
            ..
        }) = &a.switching
        else {
            return Err(STALE);
        };
        let mut expected = target.clone();
        expected.focus = t.focus;
        if !matches!(
            step.operation,
            super::agent::Op::Fill
                | super::agent::Op::Focus
                | super::agent::Op::Select
                | super::agent::Op::Invoke
                | super::agent::Op::NewFolder
        ) || t.focus.0 == 0
            || expected != *t
            || !a.uncertain
            || i.state != State::Verifying
        {
            return Err(STALE);
        }
        let selected = i.access.windows.iter().position(|w| w.matches(target));
        if let Some(n) = selected {
            i.access.windows[n].edit = t.focus;
        }
        let a = i.active.as_mut().unwrap();
        a.target = Some(t.clone());
        a.switching = None;
        a.uncertain = false;
        a.verified_steps += 1;
        a.stamp.observation += 1;
        i.transition(State::Observing);
        Ok(())
    }
    // A different HWND may only follow a dispatched GUI launch. Unsolicited
    // foreground transitions always go through the ordinary takeover path.
    pub fn opened(
        &self,
        s: Stamp,
        next: &super::control::Window,
        t: &TargetIdentity,
    ) -> Fallible<()> {
        let mut i = self.lock();
        let a = i.check(s)?;
        let Some(StepProposal {
            action: Action::Desktop(step),
            target,
            ..
        }) = &a.switching
        else {
            return Err(STALE);
        };
        if !a.uncertain
            || i.state != State::Verifying
            || step.operation != super::agent::Op::OpenApp
            || !next.matches(t)
            || target.root == t.root
            || t.layout != target.layout
            || !next.app_matches(&step.text)
            || (i.access.full && !i.access.desktop)
        {
            return Err(STALE);
        }
        let a = i.active.as_mut().unwrap();
        a.target = Some(t.clone());
        a.switching = None;
        a.uncertain = false;
        a.verified_steps += 1;
        a.stamp.observation += 1;
        i.transition(State::Observing);
        Ok(())
    }
    pub fn cleanup_failure(&self) {
        let mut i = self.lock();
        if let Some(a) = i.active.as_mut() {
            a.cleanup_failed = true;
        }
        i.cancel(State::Stopping);
    }
    pub fn stop(&self) {
        self.lock().cancel(State::Stopping)
    }
    pub fn takeover(&self) {
        self.lock().cancel(State::UserTakeover)
    }
    pub fn pause(&self) {
        self.lock().cancel(State::Paused)
    }
    pub(super) fn voice_session(&self, s: Stamp) -> Fallible<StopToken> {
        let mut i = self.lock();
        let a = i.check(s)?;
        if a.muted || a.target.is_some() || i.voice.is_some() {
            return Err(STALE);
        }
        let token = StopToken::default();
        i.voice = Some((s, token.clone()));
        Ok(token)
    }
    pub(super) fn interrupt_voice_turn(&self, s: Stamp) {
        let mut i = self.lock();
        if !i
            .voice
            .as_ref()
            .is_some_and(|(stamp, t)| *stamp == s && !t.cancelled())
        {
            return;
        }
        if let Some(a) = i.active.as_mut() {
            if a.stamp.job != s.job {
                a.token.request_stop();
                a.pending = None;
                a.correction = None;
                i.events.clear();
                i.transition(State::Paused);
            }
        }
    }
    pub(super) fn close_voice(&self, s: Stamp) {
        let mut i = self.lock();
        if i.voice.as_ref().is_some_and(|v| v.0 == s) {
            if let Some((_, v)) = i.voice.take() {
                v.request_stop();
            }
        }
    }
    pub fn mute(&self) {
        if let Some(a) = &mut self.lock().active {
            a.muted = true;
            for l in [Lane::Mic, Lane::Asr] {
                if let Some(t) = &a.workers[l as usize] {
                    t.request_stop()
                }
            }
        }
    }
    pub(super) fn begin(&self, job: JobId, root: StopToken) -> Fallible<Stamp> {
        let mut i = self.lock();
        if i.active.is_some() {
            return Err(BUSY);
        }
        root.check()?;
        i.epoch = i.epoch.checked_add(1).ok_or(STALE)?;
        let stamp = Stamp {
            session: i.session,
            job,
            intent: 1,
            observation: 0,
            epoch: i.epoch,
        };
        i.events.clear();
        i.active = Some(Active {
            route: Route::Observe,
            user_intent: None,
            verified_steps: 0,
            sent: false,
            stamp,
            token: root.child(),
            root,
            started: Instant::now(),
            target: None,
            observation: None,
            pending: None,
            switching: None,
            approved: false,
            uncertain: false,
            correction: None,
            replacement: None,
            finishing: false,
            speech: false,
            muted: false,
            workers: Default::default(),
            cleanup_failed: false,
        });
        i.transition(State::Understanding);
        Ok(stamp)
    }
    pub(super) fn current(&self) -> Fallible<Stamp> {
        let i = self.lock();
        let s = i.active.as_ref().ok_or(STALE)?.stamp;
        i.check(s)?;
        Ok(s)
    }
    pub(super) fn token(&self, s: Stamp) -> Fallible<StopToken> {
        Ok(self.lock().check(s)?.token.clone())
    }
    pub(super) fn phase(&self, s: Stamp, state: State) -> Fallible<()> {
        let mut i = self.lock();
        i.check(s)?;
        i.transition(state);
        Ok(())
    }
    // UI owns the modal wait. Do not hold the policy lock while the user
    // reviews a preview. A late reply cannot authorize a replacement scope.
    pub(super) fn request<T>(
        &self,
        s: Stamp,
        cap: Capability,
        prompt: impl FnOnce() -> Fallible<T>,
    ) -> Fallible<T> {
        let previous = {
            let mut i = self.lock();
            let a = i.check(s)?;
            if cap == Capability::Consequential
                || a.uncertain
                || a.pending.is_some()
                || i.state == State::Approval
            {
                return Err(STALE);
            }
            let previous = i.state;
            i.emit(Event::ApprovalNeeded(cap));
            i.transition(State::Approval);
            previous
        };
        let answer = prompt();
        let mut i = self.lock();
        i.check(s)?;
        if i.state != State::Approval {
            return Err(STALE);
        }
        i.transition(previous);
        answer
    }
    pub fn correct(&self, stamp: Stamp, text: String) -> Fallible<()> {
        self.correct_inner(stamp, text, None)
    }
    pub(super) fn correct_ui(&self, stamp: Stamp, text: String, sender: UiSender) -> Fallible<()> {
        self.correct_inner(stamp, text, Some(sender))
    }
    pub(super) fn take_sender(&self, stamp: Stamp) -> Option<UiSender> {
        let mut i = self.lock();
        let a = i.active.as_mut()?;
        if a.stamp != stamp {
            return None;
        }
        a.replacement.take()
    }
    fn correct_inner(&self, stamp: Stamp, text: String, sender: Option<UiSender>) -> Fallible<()> {
        if !safe_text(&text) {
            return Err("Review the complete correction first.");
        }
        let mut i = self.lock();
        let active = i.check(stamp)?;
        if active.finishing || active.uncertain || active.replacement.is_some() {
            return Err(STALE);
        }
        i.cancel(State::Paused);
        i.epoch = i.epoch.checked_add(1).ok_or(STALE)?;
        let epoch = i.epoch;
        let a = i.active.as_mut().unwrap();
        a.stamp = Stamp {
            epoch,
            intent: stamp.intent.checked_add(1).ok_or(STALE)?,
            observation: 0,
            ..stamp
        };
        a.correction = Some(text);
        a.replacement = sender;
        i.events.clear();
        i.transition(State::Understanding);
        Ok(())
    }
    pub(super) fn replan(&self) -> Fallible<Option<(Stamp, String)>> {
        let mut i = self.lock();
        let a = i.active.as_mut().ok_or(STALE)?;
        let Some(text) = a.correction.take() else {
            a.finishing = true;
            return Ok(None);
        };
        if a.uncertain || a.cleanup_failed || a.workers.iter().any(Option::is_some) {
            return Err("Check prior effects and cleanup before resuming. No retry.");
        }
        a.root.check()?;
        a.token = a.root.child();
        a.speech = false;
        a.route = Route::Observe;
        a.user_intent = Some(super::command::route(&text));
        a.target = None;
        a.observation = None;
        a.approved = false;
        let s = a.stamp;
        i.transition(State::Understanding);
        Ok(Some((s, text)))
    }
    // Installed before any planner output. Full Permission covers routine
    // approvals within this intent, never a change of intent.
    pub(super) fn record_goal(&self, s: Stamp, goal: &str) -> Fallible<()> {
        let intent = super::command::route(goal);
        let mut i = self.lock();
        let a = i.check(s)?;
        if a.target.is_some() || a.user_intent.is_some_and(|prior| prior != intent) {
            return Err(STALE);
        }
        i.active.as_mut().unwrap().user_intent = Some(intent);
        Ok(())
    }
    pub(super) fn bind(&self, s: Stamp, t: TargetIdentity, route: Route) -> Fallible<()> {
        let mut i = self.lock();
        let current = i.check(s)?;
        if (matches!(route, Route::Desktop(Mode::Navigate)) && !current.can_control())
            || (route == Route::Display && current.user_intent.is_some())
        {
            return Err("Please clarify the intended action. No control request accepted.");
        }
        if current.target.is_some()
            || t.born == 0
            || t.pid == 0
            || t.root.0 == 0
            || t.focus.0 == 0
            || t.layout.display_containing_rect(t.rect).map(|d| d.id) != Some(t.monitor)
        {
            return Err(STALE);
        }
        let a = i.active.as_mut().unwrap();
        a.route = route;
        a.target = Some(t);
        i.transition(State::Observing);
        Ok(())
    }
    pub(super) fn capture(&self, s: Stamp, t: &TargetIdentity) -> Fallible<()> {
        let i = self.lock();
        if i.check(s)?.target.as_ref() != Some(t) {
            return Err(STALE);
        }
        Ok(())
    }
    pub(super) fn observed(&self, s: Stamp, t: &TargetIdentity) -> Fallible<Stamp> {
        let mut i = self.lock();
        let a = i.check(s)?;
        if a.target.as_ref() != Some(t) || a.uncertain {
            return Err(STALE);
        }
        // Superseded transports must stop even when their result would
        // already be discarded by the stamped receive check.
        for lane in [Lane::Observation, Lane::Provider] {
            if let Some(token) = &a.workers[lane as usize] {
                token.request_stop();
            }
        }
        let a = i.active.as_mut().unwrap();
        a.pending = None;
        a.approved = false;
        a.stamp.observation = s.observation.checked_add(1).ok_or(STALE)?;
        a.observation = Some(Instant::now());
        let fresh = a.stamp;
        i.events.clear();
        i.emit(Event::ObservationReady);
        i.transition(State::Planning);
        Ok(fresh)
    }
    fn check_action(a: &Active, p: &StepProposal) -> Fallible<()> {
        if a.speech
            || a.uncertain
            || a.target.as_ref() != Some(&p.target)
            || a.observation.is_none_or(|at| at.elapsed() >= TIMEOUT)
        {
            return Err(STALE);
        }
        match &p.action {
            Action::Display(InputAction::Click {
                button: MouseButton::Left,
                at,
            }) if a.route == Route::Display && p.target.rect.contains(*at) => Ok(()),
            Action::Desktop(step)
                if a.can_control()
                    && (a.route == Route::Desktop(Mode::Navigate)
                        || (a.route == Route::Desktop(Mode::Local)
                            && step.operation == super::agent::Op::Type)) =>
            {
                let scope = Scope {
                    job: p.stamp.job.0,
                    revision: p.stamp.observation.try_into().map_err(|_| STALE)?,
                    target: format!("window-{}-{}", p.stamp.job.0, p.target.root.0),
                    mode: Mode::Navigate,
                    width: p.target.rect.width as i32,
                    height: p.target.rect.height as i32,
                };
                if matches!(scope.validate(step)?, Effect::Input) {
                    return Ok(());
                }
                Err(STALE)
            }
            _ => Err("Operation requires manual control."),
        }
    }
    pub(super) fn review(&self, p: &StepProposal) -> Fallible<()> {
        let mut i = self.lock();
        let a = i.check(p.stamp)?;
        Self::check_action(a, p)?;
        if let Action::Desktop(step) = &p.action {
            if step.operation == super::agent::Op::Switch
                && (!i.access.windows.iter().any(|w| w.matches(&p.target))
                    || !i
                        .access
                        .windows
                        .get(step.x as usize)
                        .is_some_and(|w| w.root != p.target.root))
            {
                return Err(STALE);
            }
        }
        if a.pending.is_some() {
            return Err(STALE);
        }
        i.active.as_mut().unwrap().pending = Some(p.clone());
        i.emit(Event::ProposalReady(p.clone()));
        i.emit(Event::ApprovalNeeded(Capability::Control));
        i.transition(State::Approval);
        Ok(())
    }
    pub(super) fn approve(&self, p: &StepProposal) -> Fallible<Grant> {
        let mut i = self.lock();
        let a = i.check(p.stamp)?;
        Self::check_action(a, p)?;
        if a.approved || a.pending.as_ref() != Some(p) {
            return Err(STALE);
        }
        i.active.as_mut().unwrap().approved = true;
        Ok(Grant {
            proposal: p.clone(),
            issued: Instant::now(),
        })
    }
    pub(super) fn dispatch(
        &self,
        g: Grant,
        p: &StepProposal,
        now: &TargetIdentity,
        action: impl FnOnce() -> Fallible<()>,
    ) -> Fallible<()> {
        let token = {
            let mut i = self.lock();
            let a = i.check(p.stamp)?;
            Self::check_action(a, p)?;
            if now != &p.target
                || g.proposal != *p
                || g.issued.elapsed() >= Duration::from_secs(30)
                || !a.approved
                || a.pending.as_ref() != Some(p)
            {
                return Err(STALE);
            }
            let a = i.active.as_mut().unwrap();
            a.pending = None;
            a.approved = false;
            a.observation = None;
            if matches!(&p.action, Action::Desktop(step) if matches!(step.operation,super::agent::Op::Switch|super::agent::Op::Fill|super::agent::Op::Focus|super::agent::Op::Select|super::agent::Op::Invoke|super::agent::Op::OpenApp|super::agent::Op::NewFolder))
            {
                a.switching = Some(p.clone());
            }
            a.uncertain = true;
            let token = a.token.clone();
            i.transition(State::Executing);
            token
        };
        token.check()?;
        {
            let _time = super::perf::span("action");
            super::perf::admitted(super::perf::Admission::Dispatch);
            token.check()?;
            action()?;
        }
        self.phase(p.stamp, State::Verifying)
    }
    pub(super) fn verified(&self, s: Stamp) -> Fallible<()> {
        let mut i = self.lock();
        if !i.check(s)?.uncertain || i.check(s)?.switching.is_some() || i.state != State::Verifying
        {
            return Err(STALE);
        }
        let a = i.active.as_mut().unwrap();
        a.uncertain = false;
        a.verified_steps += 1;
        i.transition(State::Observing);
        Ok(())
    }
    pub(super) fn uncertain(&self) -> bool {
        self.lock().active.as_ref().is_some_and(|a| a.uncertain)
    }
    pub(super) fn prior_effects(&self) -> String {
        let i = self.lock();
        let Some(a) = i.active.as_ref() else {
            return String::new();
        };
        let mut report = String::new();
        if a.verified_steps > 0 {
            report.push_str(&format!(
                "Previously verified UI steps: {}. Check current state. ",
                a.verified_steps
            ));
        }
        if a.sent {
            report.push_str("A request may have reached the selected destination and incurred a charge. Check usage before retrying. ");
        }
        report
    }
    pub(super) fn finish(&self, released: bool, success: bool) -> bool {
        let mut i = self.lock();
        let Some(a) = &mut i.active else { return false };
        let completed = success && !a.token.cancelled() && !a.uncertain && a.correction.is_none();
        let review_speech = completed && a.speech;
        a.token.request_stop();
        let clean = released && !a.cleanup_failed && a.workers.iter().all(Option::is_none);
        a.pending = None;
        a.correction = None;
        i.events
            .retain(|e| matches!(e.event, Event::UserTakeover | Event::StopRequested));
        i.emit(Event::CleanupResult(clean));
        if !clean {
            i.active.as_mut().unwrap().cleanup_failed = true;
            i.transition(State::Stopping);
            return false;
        }
        if i.access.desktop {
            i.access.windows.clear();
        }
        let next = match i.state {
            State::Stopping => State::Stopped,
            State::Paused | State::UserTakeover => i.state,
            _ if review_speech => State::Waiting,
            _ if completed => State::Completed,
            _ => State::Failed,
        };
        i.transition(next);
        i.active = None;
        true
    }
}
