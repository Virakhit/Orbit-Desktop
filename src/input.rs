//! Structured input contracts for controlling the desktop.
//!
//! Nothing here sends mouse or keyboard input. The distinction between a
//! proposal and an executable action is a design boundary, not enforcement.
//!
//! On top of the data contract, this module provides side-effect-free
//! validation for `InputAction` values and `InputCoordinator`, a synchronous
//! guard that wraps any `InputController` implementation. The guard validates
//! before delegating, tracks input that may have been left held by a failed
//! action, and calls `release_all` when input is stopped, cancelled, halted
//! by focus loss, or fails. This crate contains no `InputController`
//! implementation, no OS input injection, and no Windows backend.

use crate::screen::Point;

/// Mouse button named by an input action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Primary mouse button.
    Left,
    /// Secondary mouse button.
    Right,
    /// Middle mouse button.
    Middle,
}

/// Modifier held with a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modifier {
    /// Control key.
    Control,
    /// Alt key.
    Alt,
    /// Shift key.
    Shift,
    /// Windows key.
    Windows,
}

/// Adapter-defined name of a non-text key.
///
/// Mapping names to virtual keys is left to a Windows adapter and is not
/// implemented here.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyName(pub String);

/// A structured action that could be sent to the operating system.
///
/// This initial vocabulary is deliberately small and is not a complete input
/// protocol. It is not executable without an `InputController` implementation
/// and an authorization decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputAction {
    /// Move the pointer to a screen point.
    MovePointer {
        /// Target point.
        to: Point,
    },
    /// Click once at a screen point.
    Click {
        /// Target point.
        at: Point,
        /// Button to click.
        button: MouseButton,
    },
    /// Press and release one key, optionally with modifiers.
    PressKey {
        /// Key to press.
        key: KeyName,
        /// Modifiers held during the key press.
        modifiers: Vec<Modifier>,
    },
    /// Type literal text into the current target.
    TypeText {
        /// Text to type.
        text: String,
    },
}

/// Untrusted structured action suggested by a model or extension.
///
/// It is not an instruction to the operating system. A future runtime must
/// review it before any action is executed; the wrapper only makes the
/// boundary visible and does not enforce it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionProposal(pub InputAction);

/// Port for sending structured input to the operating system.
///
/// There is no implementation in this crate. A future runtime is responsible
/// for checking job scope, permissions, target focus, stop state, and action
/// parameters before calling `execute`, and for releasing held input when a
/// job stops or focus changes.
pub trait InputController {
    /// Adapter-specific failure type.
    type Error;

    /// Executes one action that has already passed those checks.
    fn execute(&mut self, action: &InputAction) -> Result<(), Self::Error>;

    /// Releases any mouse buttons or keys this controller is holding.
    fn release_all(&mut self) -> Result<(), Self::Error>;
}

/// Largest accepted byte length of a `KeyName`.
pub const MAX_KEY_NAME_BYTES: usize = 64;

/// Largest accepted UTF-8 byte length of text in [`InputAction::TypeText`].
pub const MAX_TYPE_TEXT_BYTES: usize = 4096;

/// A structural problem found in an [`InputAction`] before it is executed.
///
/// These checks are independent of runtime state. Passing them does not prove
/// that an action is authorized, that its target window has focus, or that
/// its coordinates lie on an intended display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputValidationError {
    /// `PressKey` used an empty key name.
    EmptyKeyName,
    /// The key name exceeds [`MAX_KEY_NAME_BYTES`].
    KeyNameTooLong {
        /// Size of the supplied name in UTF-8 bytes.
        length: usize,
        /// Largest accepted size in bytes.
        max: usize,
    },
    /// The key name is not a single ASCII identifier token.
    InvalidKeyName,
    /// The same modifier was listed more than once.
    DuplicateModifier(Modifier),
    /// `TypeText` used empty text.
    EmptyText,
    /// The text exceeds [`MAX_TYPE_TEXT_BYTES`] UTF-8 bytes.
    TextTooLong {
        /// Size of the supplied text in UTF-8 bytes.
        length: usize,
        /// Largest accepted size in bytes.
        max: usize,
    },
    /// The text contains a control character other than tab, line feed, or
    /// carriage return.
    ControlCharacterInText {
        /// First disallowed control character found.
        character: char,
    },
}

impl std::fmt::Display for InputValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyKeyName => f.write_str("key name must not be empty"),
            Self::KeyNameTooLong { length, max } => {
                write!(f, "key name is {} bytes; maximum is {}", length, max)
            }
            Self::InvalidKeyName => f.write_str(
                "key name must start with an ASCII letter or digit and contain only ASCII letters, digits, '_' or '-'",
            ),
            Self::DuplicateModifier(modifier) => {
                write!(f, "modifier {:?} is listed more than once", modifier)
            }
            Self::EmptyText => f.write_str("typed text must not be empty"),
            Self::TextTooLong { length, max } => {
                write!(f, "typed text is {} bytes; maximum is {}", length, max)
            }
            Self::ControlCharacterInText { character } => write!(
                f,
                "typed text contains disallowed control character U+{:04X}",
                *character as u32
            ),
        }
    }
}

impl std::error::Error for InputValidationError {}

/// Validates the shape of one action without executing it or reading state.
///
/// Rules:
/// - `MovePointer` and `Click` accept every `i32` coordinate. Negative
///   virtual-screen coordinates can be legitimate, and whether a point lies
///   on the intended display depends on an adapter and display layout that
///   this module cannot observe.
/// - `PressKey` requires a key name of 1 to [`MAX_KEY_NAME_BYTES`] bytes that
///   starts with an ASCII letter or digit and continues with ASCII letters,
///   digits, `_`, or `-` (for example `Enter`, `F11`, or `PageDown`).
///   Whitespace, control characters, non-ASCII characters, and chord
///   separators such as `+` are rejected; modifiers belong in `modifiers`.
/// - A modifier may appear at most once. Its position in `modifiers` is kept
///   exactly as supplied.
/// - `TypeText` requires 1 to [`MAX_TYPE_TEXT_BYTES`] UTF-8 bytes and rejects
///   control characters except `\t`, `\n`, and `\r`.
pub fn validate_action(action: &InputAction) -> Result<(), InputValidationError> {
    match action {
        InputAction::MovePointer { .. } => Ok(()),
        InputAction::Click { .. } => Ok(()),
        InputAction::PressKey { key, modifiers } => {
            validate_key_name(&key.0)?;
            validate_modifiers(modifiers)
        }
        InputAction::TypeText { text } => validate_text(text),
    }
}

/// Validates the action carried by an untrusted proposal.
///
/// This is only a shape check, not a permission, scope, or stop-state check.
pub fn validate_proposal(proposal: &ActionProposal) -> Result<(), InputValidationError> {
    validate_action(&proposal.0)
}

fn validate_key_name(name: &str) -> Result<(), InputValidationError> {
    if name.is_empty() {
        return Err(InputValidationError::EmptyKeyName);
    }
    if name.len() > MAX_KEY_NAME_BYTES {
        return Err(InputValidationError::KeyNameTooLong {
            length: name.len(),
            max: MAX_KEY_NAME_BYTES,
        });
    }
    let mut chars = name.chars();
    let first = match chars.next() {
        Some(first) => first,
        None => return Err(InputValidationError::EmptyKeyName),
    };
    if !first.is_ascii_alphanumeric() {
        return Err(InputValidationError::InvalidKeyName);
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(InputValidationError::InvalidKeyName);
    }
    Ok(())
}

fn validate_modifiers(modifiers: &[Modifier]) -> Result<(), InputValidationError> {
    let mut seen = [false; 4];
    for &modifier in modifiers {
        let slot = match modifier {
            Modifier::Control => 0,
            Modifier::Alt => 1,
            Modifier::Shift => 2,
            Modifier::Windows => 3,
        };
        if seen[slot] {
            return Err(InputValidationError::DuplicateModifier(modifier));
        }
        seen[slot] = true;
    }
    Ok(())
}

fn validate_text(text: &str) -> Result<(), InputValidationError> {
    if text.is_empty() {
        return Err(InputValidationError::EmptyText);
    }
    if text.len() > MAX_TYPE_TEXT_BYTES {
        return Err(InputValidationError::TextTooLong {
            length: text.len(),
            max: MAX_TYPE_TEXT_BYTES,
        });
    }
    if let Some(character) = text
        .chars()
        .find(|&c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    {
        return Err(InputValidationError::ControlCharacterInText { character });
    }
    Ok(())
}

/// A mouse button, modifier, or key that may currently be held down.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HeldInput {
    /// A mouse button.
    MouseButton(MouseButton),
    /// A keyboard modifier.
    Modifier(Modifier),
    /// A key identified by its adapter-defined name.
    Key(KeyName),
}

/// Why an [`InputCoordinator`] is refusing new actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputHaltReason {
    /// A stop was requested.
    StopRequested,
    /// The job or its pending work was cancelled.
    Cancelled,
    /// Target focus changed unexpectedly.
    FocusLost,
    /// The controller failed while executing an action.
    ControllerFailed,
}

impl std::fmt::Display for InputHaltReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::StopRequested => "stop requested",
            Self::Cancelled => "cancelled",
            Self::FocusLost => "focus lost",
            Self::ControllerFailed => "controller failed",
        })
    }
}

/// Whether an [`InputCoordinator`] is accepting actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputState {
    /// Actions may be validated and executed.
    Active,
    /// No action may be executed until `resume` succeeds.
    Halted(InputHaltReason),
}

/// Failure reported by an [`InputCoordinator`] operation.
#[derive(Debug, PartialEq, Eq)]
pub enum InputError<E> {
    /// The action failed structural validation and was not sent.
    Invalid(InputValidationError),
    /// The coordinator is halted; the action was not sent.
    Halted(InputHaltReason),
    /// The controller failed while executing an action. The coordinator is
    /// halted and its immediate `release_all` attempt succeeded.
    Controller(E),
    /// The controller failed while executing an action and the immediate
    /// `release_all` attempt also failed. The coordinator stays halted and
    /// [`InputCoordinator::release_pending`] remains true.
    ControllerRelease {
        /// Error returned by `execute`.
        execute: E,
        /// Error returned by the `release_all` attempt.
        release: E,
    },
    /// `release_all` failed while halting or resuming. Input may still be
    /// held and the coordinator remains halted.
    Release(E),
}

impl<E: std::fmt::Display> std::fmt::Display for InputError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(error) => write!(f, "invalid input action: {}", error),
            Self::Halted(reason) => write!(f, "input is halted: {}", reason),
            Self::Controller(error) => write!(
                f,
                "input controller failed; input is halted and release was attempted: {}",
                error
            ),
            Self::ControllerRelease { execute, release } => write!(
                f,
                "input controller failed ({}); release also failed ({}); input remains halted",
                execute, release
            ),
            Self::Release(error) => write!(
                f,
                "releasing held input failed ({}); input remains halted",
                error
            ),
        }
    }
}

impl<E: std::fmt::Debug + std::fmt::Display> std::error::Error for InputError<E> {}

/// Synchronous guard around an [`InputController`].
///
/// The coordinator owns one controller and enforces the parts of the input
/// boundary that can be checked without an operating system:
///
/// 1. Every action is validated with [`validate_action`] before `execute` is
///    called.
/// 2. Once halted by [`stop`](Self::stop), [`cancel`](Self::cancel),
///    [`focus_lost`](Self::focus_lost), or a controller failure, no further
///    action is passed to the controller until [`resume`](Self::resume)
///    succeeds. Attempts to execute while halted return
///    [`InputError::Halted`] without touching the controller.
/// 3. Stop, cancel, and focus loss call `release_all` immediately, even when
///    no held input is tracked, and clear tracked state only when that call
///    succeeds.
/// 4. A failed `execute` is treated as possibly partially applied. The
///    coordinator records the action's inputs as possibly held, halts with
///    [`InputHaltReason::ControllerFailed`], and calls `release_all`
///    immediately. If that release fails, the coordinator stays halted with
///    [`release_pending`](Self::release_pending) set, and retries release on
///    `resume` or on another stop, cancel, or focus-loss request.
///
/// `execute` is synchronous: `stop` or `cancel` cannot interrupt an `execute`
/// call already in progress. The controller must return from the current
/// action at a safe stopping point; the caller then halts the coordinator
/// before submitting more actions. The guard does not check job scope,
/// permissions, confirmations, target window focus, display bounds, or
/// privilege level. The runtime must check those before each call and must
/// not call `resume` until it is safe to send input again. The guard also
/// cannot observe physical button or key state: its tracked holds are a
/// conservative record, and the controller's `release_all` is what actually
/// releases input. There is no built-in production controller.
pub struct InputCoordinator<C: InputController> {
    controller: C,
    state: InputState,
    held: Vec<HeldInput>,
    release_pending: bool,
}

impl<C: InputController> InputCoordinator<C> {
    /// Wraps a controller in a fresh active coordinator with no tracked holds.
    pub fn new(controller: C) -> Self {
        Self {
            controller,
            state: InputState::Active,
            held: Vec::new(),
            release_pending: false,
        }
    }

    /// Returns the current lifecycle state.
    pub fn state(&self) -> InputState {
        self.state
    }

    /// Returns true while the coordinator is accepting actions.
    pub fn is_active(&self) -> bool {
        self.state == InputState::Active
    }

    /// Inputs that a failed action may have left held and that have not yet
    /// been cleared by a successful `release_all`.
    ///
    /// This list is a conservative hint, not an observation of the operating
    /// system. Empty does not imply that input is released; check
    /// [`release_pending`](Self::release_pending) and the controller result.
    pub fn held_inputs(&self) -> &[HeldInput] {
        &self.held
    }

    /// True while input may still be held because no `release_all` has
    /// succeeded since a failed action or a failed release.
    pub fn release_pending(&self) -> bool {
        self.release_pending
    }

    /// Borrows the wrapped controller for inspection.
    ///
    /// The reference is immutable so the guard's state cannot be bypassed.
    pub fn controller(&self) -> &C {
        &self.controller
    }

    /// Unwraps the controller, discarding the coordinator's state.
    ///
    /// The caller becomes responsible for releasing anything the controller
    /// may still hold.
    pub fn into_inner(self) -> C {
        self.controller
    }

    /// Validates and executes one action.
    ///
    /// If the coordinator is halted, returns [`InputError::Halted`] without
    /// consulting validation or the controller. Otherwise an invalid action
    /// returns [`InputError::Invalid`] without calling the controller.
    /// A controller failure halts the coordinator with
    /// [`InputHaltReason::ControllerFailed`], attempts `release_all`, and
    /// returns either [`InputError::Controller`] or
    /// [`InputError::ControllerRelease`] when that release also failed.
    pub fn execute(&mut self, action: &InputAction) -> Result<(), InputError<C::Error>> {
        if let InputState::Halted(reason) = self.state {
            return Err(InputError::Halted(reason));
        }
        if let Err(error) = validate_action(action) {
            return Err(InputError::Invalid(error));
        }
        match self.controller.execute(action) {
            Ok(()) => Ok(()),
            Err(execute_error) => {
                self.state = InputState::Halted(InputHaltReason::ControllerFailed);
                self.release_pending = true;
                self.record_possible_holds(action);
                match self.controller.release_all() {
                    Ok(()) => {
                        self.held.clear();
                        self.release_pending = false;
                        Err(InputError::Controller(execute_error))
                    }
                    Err(release_error) => Err(InputError::ControllerRelease {
                        execute: execute_error,
                        release: release_error,
                    }),
                }
            }
        }
    }

    /// Validates and executes the action in an untrusted proposal.
    ///
    /// Equivalent to `self.execute(&proposal.0)`. Validation is a shape check
    /// only; the caller must still obtain the required authorization before
    /// calling this method.
    pub fn execute_proposal(
        &mut self,
        proposal: &ActionProposal,
    ) -> Result<(), InputError<C::Error>> {
        self.execute(&proposal.0)
    }

    /// Halts for a user-requested stop and releases held input.
    ///
    /// No new action is accepted until [`resume`](Self::resume) succeeds.
    pub fn stop(&mut self) -> Result<(), InputError<C::Error>> {
        self.halt(InputHaltReason::StopRequested)
    }

    /// Halts for cancellation and releases held input.
    ///
    /// No new action is accepted until [`resume`](Self::resume) succeeds.
    pub fn cancel(&mut self) -> Result<(), InputError<C::Error>> {
        self.halt(InputHaltReason::Cancelled)
    }

    /// Halts after an unexpected focus change and releases held input.
    ///
    /// No new action is accepted until [`resume`](Self::resume) succeeds.
    pub fn focus_lost(&mut self) -> Result<(), InputError<C::Error>> {
        self.halt(InputHaltReason::FocusLost)
    }

    /// Re-enables execution after a halt.
    ///
    /// If a previous release did not succeed, this first retries
    /// `release_all` and becomes active only when that call succeeds. If it
    /// fails again, the coordinator stays halted and returns
    /// [`InputError::Release`].
    ///
    /// A successful resume does not observe the screen, check focus, or grant
    /// permission. The runtime must do those things after an explicit user
    /// decision before resuming. Calling `resume` while already active does
    /// nothing and returns `Ok(())`.
    pub fn resume(&mut self) -> Result<(), InputError<C::Error>> {
        if self.release_pending {
            self.release_now()?;
        }
        self.state = InputState::Active;
        Ok(())
    }

    fn halt(&mut self, reason: InputHaltReason) -> Result<(), InputError<C::Error>> {
        self.state = InputState::Halted(reason);
        self.release_now()
    }

    fn release_now(&mut self) -> Result<(), InputError<C::Error>> {
        match self.controller.release_all() {
            Ok(()) => {
                self.held.clear();
                self.release_pending = false;
                Ok(())
            }
            Err(error) => {
                self.release_pending = true;
                Err(InputError::Release(error))
            }
        }
    }

    fn record_possible_holds(&mut self, action: &InputAction) {
        match action {
            InputAction::Click { button, .. } => {
                self.remember(HeldInput::MouseButton(*button));
            }
            InputAction::PressKey { key, modifiers } => {
                for &modifier in modifiers {
                    self.remember(HeldInput::Modifier(modifier));
                }
                self.remember(HeldInput::Key(key.clone()));
            }
            InputAction::MovePointer { .. } | InputAction::TypeText { .. } => {}
        }
    }

    fn remember(&mut self, input: HeldInput) {
        if !self.held.contains(&input) {
            self.held.push(input);
        }
    }
}

// ---------------------------------------------------------------------------
// v2 additive structured-action, delivery, and intervention primitives.
//
// The v1 `InputAction`, `InputController`, `InputCoordinator` and their
// exhaustive matches stay unchanged. The types below widen the vocabulary and
// track delivery/verification truthfully; they perform no OS calls themselves.
// ---------------------------------------------------------------------------

use crate::screen::{
    DisplayId, ObservationRevision, Rect, TopologyRevision, WindowId, WindowIdentity,
};

/// Target facts the core approved for one scoped desktop action.
///
/// This is a comparison binding, not a permission grant. Native adapters
/// re-query every field from the operating system immediately before each
/// dispatch and refuse when any of them differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActionScope {
    /// Approved top-level window handle.
    pub window: WindowId,
    /// Owning process identifier at approval time.
    pub pid: u32,
    /// Process creation time (100 ns FILETIME ticks) at approval time.
    pub created_at: u64,
    /// Approved focused child window/control.
    pub focus: WindowId,
    /// Display that fully contains the target bounds.
    pub monitor: DisplayId,
    /// Validated display topology revision at approval time.
    pub topology: TopologyRevision,
    /// Approved target bounds in virtual-screen physical pixels.
    pub bounds: Rect,
}

impl ActionScope {
    /// Returns the window identity components carried by this scope.
    pub const fn identity(&self) -> WindowIdentity {
        WindowIdentity::new(self.window, self.pid, self.created_at)
    }
}

/// Number of consecutive clicks represented by one pointer click action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClickCount {
    /// One press and release.
    Single,
    /// Two press and release pairs at the same point.
    Double,
}

/// Direction of a bounded scroll action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollDirection {
    /// Scroll toward the beginning of the document.
    Up,
    /// Scroll toward the end of the document.
    Down,
    /// Scroll toward the left edge.
    Left,
    /// Scroll toward the right edge.
    Right,
}

/// Extended structured action vocabulary for the v2 scoped desktop backend.
///
/// This is a separate, additive type. A model proposal still never carries OS
/// authority: the core must validate scope, risk, target, observation
/// revision, and effect criteria before asking an adapter to dispatch one of
/// these actions inside an approved ordinary application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopAction {
    /// Move the pointer inside the approved target.
    MovePointer {
        /// Virtual-screen physical-pixel target point.
        at: Point,
    },
    /// Click once or twice at a point with a named button.
    Click {
        /// Virtual-screen physical-pixel target point.
        at: Point,
        /// Button to press.
        button: MouseButton,
        /// Single or double click.
        count: ClickCount,
    },
    /// Scroll one bounded step at a point.
    Scroll {
        /// Virtual-screen physical-pixel point inside the scrollable area.
        at: Point,
        /// Vertical scroll direction.
        direction: ScrollDirection,
    },
    /// Press a button at `from`, move to `to`, and release there.
    Drag {
        /// Press point in virtual-screen physical pixels.
        from: Point,
        /// Release point in virtual-screen physical pixels.
        to: Point,
        /// Button held during the drag; only the left button is supported.
        button: MouseButton,
    },
    /// Press and release one allowlisted key with optional allowed modifiers.
    PressKey {
        /// Key name such as `Left`, `Enter`, or `PageDown`.
        key: KeyName,
        /// Held modifiers; only `Shift` with navigation keys is supported.
        modifiers: Vec<Modifier>,
    },
    /// Type literal Unicode text into the approved target.
    TypeText {
        /// Text up to [`MAX_TYPE_TEXT_BYTES`] UTF-8 bytes.
        text: String,
    },
}

/// Structural problem found in a [`DesktopAction`] before any dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DesktopActionError {
    /// Reused v1 key-name, modifier, or text shape validation failed.
    Invalid(InputValidationError),
    /// The middle button is not part of the scoped action set.
    UnsupportedButton(MouseButton),
    /// Only the left button may start a scoped drag.
    UnsupportedDragButton(MouseButton),
    /// Only vertical scrolling is supported.
    UnsupportedScrollDirection(ScrollDirection),
    /// Only `Shift` may accompany an allowlisted navigation key.
    UnsupportedModifier(Modifier),
    /// Key name is well formed but outside the allowlist.
    UnsupportedKey,
    /// Drag start and end points are identical.
    DegenerateDrag,
    /// Carriage returns are not part of the editor text path; use line feeds.
    CarriageReturnNotSupported,
}

impl std::fmt::Display for DesktopActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(error) => write!(f, "invalid desktop action: {}", error),
            Self::UnsupportedButton(button) => write!(f, "unsupported button: {:?}", button),
            Self::UnsupportedDragButton(button) => {
                write!(f, "drag requires the left button, not {:?}", button)
            }
            Self::UnsupportedScrollDirection(direction) => {
                write!(f, "unsupported scroll direction: {:?}", direction)
            }
            Self::UnsupportedModifier(modifier) => {
                write!(f, "unsupported modifier for this key: {:?}", modifier)
            }
            Self::UnsupportedKey => f.write_str("key is not in the scoped allowlist"),
            Self::DegenerateDrag => f.write_str("drag start and end points are identical"),
            Self::CarriageReturnNotSupported => {
                f.write_str("typed text must use line feeds, not carriage returns")
            }
        }
    }
}

impl std::error::Error for DesktopActionError {}

/// Validates the shape and allowlist of one structured desktop action.
///
/// This is a schema check only. It does not check scope, focus, visibility,
/// authorization, or target eligibility.
pub fn validate_desktop_action(action: &DesktopAction) -> Result<(), DesktopActionError> {
    match action {
        DesktopAction::MovePointer { .. } => Ok(()),
        DesktopAction::Click { button, .. } => {
            if *button == MouseButton::Middle {
                Err(DesktopActionError::UnsupportedButton(*button))
            } else {
                Ok(())
            }
        }
        DesktopAction::Scroll { direction, .. } => match direction {
            ScrollDirection::Up | ScrollDirection::Down => Ok(()),
            other => Err(DesktopActionError::UnsupportedScrollDirection(*other)),
        },
        DesktopAction::Drag { from, to, button } => {
            if *button != MouseButton::Left {
                return Err(DesktopActionError::UnsupportedDragButton(*button));
            }
            if from == to {
                return Err(DesktopActionError::DegenerateDrag);
            }
            Ok(())
        }
        DesktopAction::PressKey { key, modifiers } => validate_desktop_key(&key.0, modifiers),
        DesktopAction::TypeText { text } => {
            validate_action(&InputAction::TypeText { text: text.clone() })
                .map_err(DesktopActionError::Invalid)?;
            if text.contains('\r') {
                return Err(DesktopActionError::CarriageReturnNotSupported);
            }
            Ok(())
        }
    }
}

fn validate_desktop_key(key: &str, modifiers: &[Modifier]) -> Result<(), DesktopActionError> {
    const NAVIGATION: [&str; 8] = [
        "Left", "Right", "Up", "Down", "Home", "End", "PageUp", "PageDown",
    ];
    const UNSHIFTED: [&str; 5] = ["Enter", "Tab", "Backspace", "Delete", "Space"];
    validate_key_name(key).map_err(DesktopActionError::Invalid)?;
    validate_modifiers(modifiers).map_err(DesktopActionError::Invalid)?;
    for &modifier in modifiers {
        if modifier != Modifier::Shift {
            return Err(DesktopActionError::UnsupportedModifier(modifier));
        }
    }
    if NAVIGATION.contains(&key) {
        return Ok(());
    }
    if UNSHIFTED.contains(&key) && modifiers.is_empty() {
        return Ok(());
    }
    Err(DesktopActionError::UnsupportedKey)
}

impl DesktopAction {
    /// Stable 64-bit fingerprint used as the action component of an
    /// [`AttemptKey`]. Includes every field that changes OS behavior.
    pub fn fingerprint(&self) -> u64 {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        fn put(state: &mut u64, bytes: &[u8]) {
            for &byte in bytes {
                *state ^= u64::from(byte);
                *state = state.wrapping_mul(PRIME);
            }
        }
        fn num(state: &mut u64, value: i64) {
            put(state, &value.to_le_bytes());
        }
        fn point(state: &mut u64, point: Point) {
            num(state, i64::from(point.x));
            num(state, i64::from(point.y));
        }
        fn text(state: &mut u64, value: &str) {
            num(state, value.len() as i64);
            put(state, value.as_bytes());
        }
        let mut state = OFFSET;
        match self {
            Self::MovePointer { at } => {
                num(&mut state, 1);
                point(&mut state, *at);
            }
            Self::Click { at, button, count } => {
                num(&mut state, 2);
                point(&mut state, *at);
                num(
                    &mut state,
                    match button {
                        MouseButton::Left => 1,
                        MouseButton::Right => 2,
                        MouseButton::Middle => 3,
                    },
                );
                num(
                    &mut state,
                    match count {
                        ClickCount::Single => 1,
                        ClickCount::Double => 2,
                    },
                );
            }
            Self::Scroll { at, direction } => {
                num(&mut state, 3);
                point(&mut state, *at);
                num(
                    &mut state,
                    match direction {
                        ScrollDirection::Up => 1,
                        ScrollDirection::Down => 2,
                        ScrollDirection::Left => 3,
                        ScrollDirection::Right => 4,
                    },
                );
            }
            Self::Drag { from, to, button } => {
                num(&mut state, 4);
                point(&mut state, *from);
                point(&mut state, *to);
                num(
                    &mut state,
                    match button {
                        MouseButton::Left => 1,
                        MouseButton::Right => 2,
                        MouseButton::Middle => 3,
                    },
                );
            }
            Self::PressKey { key, modifiers } => {
                num(&mut state, 5);
                text(&mut state, &key.0);
                for &modifier in modifiers {
                    num(
                        &mut state,
                        match modifier {
                            Modifier::Control => 1,
                            Modifier::Alt => 2,
                            Modifier::Shift => 3,
                            Modifier::Windows => 4,
                        },
                    );
                }
            }
            Self::TypeText { text: value } => {
                num(&mut state, 6);
                text(&mut state, value);
            }
        }
        state
    }
}

/// Outcome category for one dispatched structured action.
///
/// `Confirmed` requires independent semantic evidence. `Dispatched` means the
/// call was delivered but the effect is not yet verified. `Uncertain` means
/// the request may have been delivered; the caller must observe before any
/// retry. `Failed` means the adapter knows the action did not take effect.
/// `NotDispatched` means no OS input was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeliveryStatus {
    /// No OS input was sent.
    NotDispatched,
    /// Input was delivered; the effect is not yet verified.
    Dispatched,
    /// Independent semantic evidence confirmed the required effect.
    Confirmed,
    /// Delivery failed and the adapter knows no effect occurred.
    Failed,
    /// Delivery or effect is uncertain. Observe again before retrying.
    Uncertain,
}

/// Non-sensitive reason code explaining why an action was not dispatched or
/// could not be confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DispatchBlock {
    /// Stop token was requested.
    StopRequested,
    /// Real user input occurred after the baseline snapshot.
    UserActivity,
    /// Foreground/active/focus window is not the approved target.
    FocusChanged,
    /// Target geometry or content binding changed.
    TargetChanged,
    /// Window handle or PID was reused by another process creation.
    IdentityReused,
    /// Display topology or scaling changed.
    TopologyChanged,
    /// Point, element, or region lies outside the approved scope.
    OutsideScope,
    /// Another window covers the target point or element.
    Occluded,
    /// Protected, elevated, secure, or unknown surface.
    Protected,
    /// UIA reports a password control.
    PasswordProtected,
    /// Target element or control is disabled.
    Disabled,
    /// Pattern or action kind is not supported by this target.
    Unsupported,
    /// Invoke requires an explicit verifiable effect expectation.
    MissingEffectSpec,
    /// Required effect already holds; dispatching would be a duplicate/no-op.
    EffectAlreadySatisfied,
    /// This observation revision already dispatched this action.
    Duplicate,
    /// Observation binding is stale or missing.
    StaleObservation,
    /// Scroll or navigation is already at the requested boundary.
    BoundaryReached,
    /// Action failed structural or allowlist validation.
    InvalidAction,
    /// Bounded attempt ledger has no remaining capacity.
    LedgerFull,
    /// No more specific reason is available.
    Unknown,
    /// Dispatch returned but the required semantic effect was not observed
    /// within the bounded verification window.
    EffectNotObserved,
}

impl std::fmt::Display for DispatchBlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::StopRequested => "stop requested",
            Self::UserActivity => "user input detected after the approved baseline",
            Self::FocusChanged => "foreground or focus changed",
            Self::TargetChanged => "target changed",
            Self::IdentityReused => "window identity changed or was reused",
            Self::TopologyChanged => "display topology or scaling changed",
            Self::OutsideScope => "action lies outside the approved scope",
            Self::Occluded => "target point is covered",
            Self::Protected => "protected, elevated, or unknown surface",
            Self::PasswordProtected => "password control is excluded",
            Self::Disabled => "target element is disabled",
            Self::Unsupported => "action or pattern is unsupported here",
            Self::MissingEffectSpec => "a verifiable effect expectation is required",
            Self::EffectAlreadySatisfied => "required effect already holds",
            Self::Duplicate => "this action was already attempted for this observation",
            Self::StaleObservation => "observation binding is stale",
            Self::BoundaryReached => "already at the requested scroll boundary",
            Self::InvalidAction => "invalid action",
            Self::LedgerFull => "attempt ledger is full",
            Self::Unknown => "delivery blocked for an unknown reason",
            Self::EffectNotObserved => "required effect was not observed before the timeout",
        })
    }
}

/// Truthful result of one structured dispatch attempt.
///
/// The report contains only status codes and counts; it never contains pixels,
/// typed text, element names, or credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchReport {
    /// Final status category for this attempt.
    pub status: DeliveryStatus,
    /// Reason code when the action was not dispatched or could not be confirmed.
    pub block: Option<DispatchBlock>,
    /// Observation revision the caller bound this attempt to.
    pub observation: ObservationRevision,
    /// `true` when any OS dispatch call was made.
    pub dispatched: bool,
}

impl DispatchReport {
    /// Creates a report for an action that was blocked before any dispatch.
    pub fn blocked(observation: ObservationRevision, block: DispatchBlock) -> Self {
        Self {
            status: DeliveryStatus::NotDispatched,
            block: Some(block),
            observation,
            dispatched: false,
        }
    }

    /// Creates a report for delivered input whose effect is not yet verified.
    pub fn delivered(observation: ObservationRevision) -> Self {
        Self {
            status: DeliveryStatus::Dispatched,
            block: None,
            observation,
            dispatched: true,
        }
    }

    /// Creates a report for delivered input whose effect is confirmed.
    pub fn confirmed(observation: ObservationRevision) -> Self {
        Self {
            status: DeliveryStatus::Confirmed,
            block: None,
            observation,
            dispatched: true,
        }
    }

    /// Creates a report for a dispatch whose delivery or effect is uncertain.
    pub fn uncertain(observation: ObservationRevision, block: DispatchBlock) -> Self {
        Self {
            status: DeliveryStatus::Uncertain,
            block: Some(block),
            observation,
            dispatched: true,
        }
    }
}

/// Identifier of one ledger attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AttemptId(pub u64);

/// Binding of an action attempt to the observation revision it was approved on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AttemptKey {
    /// Observation revision the action was derived from.
    pub observation: ObservationRevision,
    /// [`DesktopAction::fingerprint`] or adapter-specific action fingerprint.
    pub action: u64,
}

/// Refusal from [`DeliveryLedger`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LedgerError {
    /// The same observation revision and action were already recorded.
    Duplicate,
    /// The bounded ledger is full; no new attempt may start.
    Full,
    /// The attempt id is unknown to this ledger.
    UnknownAttempt,
    /// The attempt was already settled to a different status.
    AlreadySettled,
}

/// Hard upper bound on attempts retained by one ledger.
pub const DELIVERY_LEDGER_CAPACITY: usize = 64;

#[derive(Debug, Clone)]
struct AttemptEntry {
    id: AttemptId,
    key: AttemptKey,
    status: DeliveryStatus,
}

/// Bounded record of dispatch attempts bound to observation revisions.
///
/// An attempt is reserved with [`DeliveryLedger::begin`] immediately before an
/// OS dispatch call, then settled to `Confirmed`, `Failed`, `Uncertain`, or
/// `NotDispatched`. Any later attempt for the same observation revision and
/// action fingerprint is refused as a duplicate, including after an uncertain
/// or failed delivery. A fresh observation revision (with fresh approval) is
/// required before the same action may be attempted again. The ledger never
/// drops old entries automatically: once full it refuses new attempts.
#[derive(Debug, Clone)]
pub struct DeliveryLedger {
    entries: Vec<AttemptEntry>,
    next_id: u64,
    capacity: usize,
}

impl DeliveryLedger {
    /// Creates a ledger with capacity [`DELIVERY_LEDGER_CAPACITY`].
    pub fn new() -> Self {
        Self::with_capacity(DELIVERY_LEDGER_CAPACITY)
    }

    /// Creates a ledger bounded to `1..=4096` entries.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::new(),
            next_id: 0,
            capacity: capacity.clamp(1, 4096),
        }
    }

    /// Reserves one attempt for `key`.
    pub fn begin(&mut self, key: AttemptKey) -> Result<AttemptId, LedgerError> {
        if self.entries.iter().any(|entry| entry.key == key) {
            return Err(LedgerError::Duplicate);
        }
        if self.entries.len() >= self.capacity {
            return Err(LedgerError::Full);
        }
        self.next_id = self.next_id.saturating_add(1);
        let id = AttemptId(self.next_id);
        self.entries.push(AttemptEntry {
            id,
            key,
            status: DeliveryStatus::Dispatched,
        });
        Ok(id)
    }

    /// Settles a reserved attempt. Only `Confirmed`, `Failed`, `Uncertain`,
    /// and `NotDispatched` are terminal settlements. Repeating the same
    /// settlement is idempotent; changing it is refused.
    pub fn settle(&mut self, id: AttemptId, status: DeliveryStatus) -> Result<(), LedgerError> {
        if status == DeliveryStatus::Dispatched {
            return Err(LedgerError::UnknownAttempt);
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.id == id)
            .ok_or(LedgerError::UnknownAttempt)?;
        if entry.status == DeliveryStatus::Dispatched {
            entry.status = status;
            Ok(())
        } else if entry.status == status {
            Ok(())
        } else {
            Err(LedgerError::AlreadySettled)
        }
    }

    /// Returns `true` when an attempt for `key` was already recorded.
    pub fn contains(&self, key: AttemptKey) -> bool {
        self.entries.iter().any(|entry| entry.key == key)
    }

    /// Returns the current status recorded for `id`.
    pub fn status(&self, id: AttemptId) -> Option<DeliveryStatus> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.status)
    }

    /// Number of retained attempts, including settled ones.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no attempt has been recorded.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Configured upper bound on retained attempts.
    pub fn capacity(&self) -> usize {
        self.capacity
    }
}

impl Default for DeliveryLedger {
    fn default() -> Self {
        Self::new()
    }
}

/// One observation of user activity and foreground ownership.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActivitySnapshot {
    /// `GetLastInputInfo().dwTime` tick of the last real user input event.
    pub input_tick: u32,
    /// HWND of the current foreground window, or zero when unknown.
    pub foreground: WindowId,
}

/// Result of comparing a fresh [`ActivitySnapshot`] with an armed baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Intervention {
    /// No user input and no foreground change were detected.
    None,
    /// Real user input occurred after the baseline was armed.
    UserActivity,
    /// Foreground moved away from the expected window.
    FocusChanged {
        /// Expected foreground window.
        expected: WindowId,
        /// Observed foreground window.
        observed: WindowId,
    },
}

/// Platform-neutral detector for human intervention and focus loss.
///
/// The runtime arms a watch from fresh OS observations before dispatching,
/// evaluates it before every dispatch and during bounded verification, and
/// stops on any non-`None` result without moving the pointer or restoring
/// focus. Re-arming is an explicit action by the core after a fresh user
/// decision and new observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InterventionWatch {
    baseline: ActivitySnapshot,
    expected: WindowId,
}

impl InterventionWatch {
    /// Arms a watch with the expected foreground window and current activity.
    pub const fn arm(expected: WindowId, baseline: ActivitySnapshot) -> Self {
        Self { baseline, expected }
    }

    /// Returns the baseline snapshot captured when armed.
    pub const fn baseline(&self) -> ActivitySnapshot {
        self.baseline
    }

    /// Returns the expected foreground window.
    pub const fn expected(&self) -> WindowId {
        self.expected
    }

    /// Replaces the baseline after an explicit user re-approval. Focus change
    /// is checked first; an unrelated foreground is never accepted as quiet.
    pub fn rearm(&mut self, baseline: ActivitySnapshot) {
        self.baseline = baseline;
    }

    /// Evaluates a fresh snapshot. Focus loss takes precedence over activity.
    pub const fn evaluate(&self, now: ActivitySnapshot) -> Intervention {
        if now.foreground.0 != self.expected.0 {
            Intervention::FocusChanged {
                expected: self.expected,
                observed: now.foreground,
            }
        } else if now.input_tick != self.baseline.input_tick {
            Intervention::UserActivity
        } else {
            Intervention::None
        }
    }

    /// Returns `true` only when no intervention or focus change is present.
    pub const fn is_clear(&self, now: ActivitySnapshot) -> bool {
        matches!(self.evaluate(now), Intervention::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Point;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum MockError {
        ExecuteFailed,
        ReleaseFailed,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum MockEvent {
        Execute(InputAction),
        Press(HeldInput),
        Release(HeldInput),
        ReleaseAll { held_before: Vec<HeldInput> },
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ExecuteFault {
        BeforePress,
        AfterPress,
        DuringRelease,
    }

    /// In-memory stand-in for an adapter. It injects no OS input and makes no
    /// Windows calls; it only records calls and simulates physical holds.
    ///
    /// A successful `Click` presses then releases its button. A successful
    /// `PressKey` presses modifiers in listed order, presses the main key,
    /// releases the main key, then releases modifiers in reverse order.
    struct MockController {
        events: Vec<MockEvent>,
        held: Vec<HeldInput>,
        execute_fault: Option<ExecuteFault>,
        release_all_fails: bool,
    }

    impl MockController {
        fn new() -> Self {
            Self {
                events: Vec::new(),
                held: Vec::new(),
                execute_fault: None,
                release_all_fails: false,
            }
        }

        fn force_hold(&mut self, input: HeldInput) {
            if !self.held.contains(&input) {
                self.held.push(input);
            }
        }

        fn press(&mut self, input: HeldInput) {
            self.events.push(MockEvent::Press(input.clone()));
            if !self.held.contains(&input) {
                self.held.push(input);
            }
        }

        fn release(&mut self, input: &HeldInput) {
            let position = self
                .held
                .iter()
                .position(|held| held == input)
                .expect("mock released an input that was not held");
            self.held.remove(position);
            self.events.push(MockEvent::Release(input.clone()));
        }
    }

    impl InputController for MockController {
        type Error = MockError;

        fn execute(&mut self, action: &InputAction) -> Result<(), Self::Error> {
            self.events.push(MockEvent::Execute(action.clone()));
            let fault = self.execute_fault.take();
            if fault == Some(ExecuteFault::BeforePress) {
                return Err(MockError::ExecuteFailed);
            }
            match action {
                InputAction::MovePointer { .. } | InputAction::TypeText { .. } => match fault {
                    None => Ok(()),
                    Some(_) => Err(MockError::ExecuteFailed),
                },
                InputAction::Click { button, .. } => {
                    let input = HeldInput::MouseButton(*button);
                    self.press(input.clone());
                    match fault {
                        None => {
                            self.release(&input);
                            Ok(())
                        }
                        Some(_) => Err(MockError::ExecuteFailed),
                    }
                }
                InputAction::PressKey { key, modifiers } => {
                    for &modifier in modifiers {
                        self.press(HeldInput::Modifier(modifier));
                    }
                    let main_key = HeldInput::Key(key.clone());
                    self.press(main_key.clone());
                    match fault {
                        None => {
                            self.release(&main_key);
                            for &modifier in modifiers.iter().rev() {
                                self.release(&HeldInput::Modifier(modifier));
                            }
                            Ok(())
                        }
                        Some(ExecuteFault::DuringRelease) => {
                            self.release(&main_key);
                            Err(MockError::ExecuteFailed)
                        }
                        Some(_) => Err(MockError::ExecuteFailed),
                    }
                }
            }
        }

        fn release_all(&mut self) -> Result<(), Self::Error> {
            let held_before = self.held.clone();
            self.events.push(MockEvent::ReleaseAll { held_before });
            if self.release_all_fails {
                return Err(MockError::ReleaseFailed);
            }
            self.held.clear();
            Ok(())
        }
    }

    fn key(name: &str) -> KeyName {
        KeyName(name.to_string())
    }

    fn press_key(name: &str, modifiers: Vec<Modifier>) -> InputAction {
        InputAction::PressKey {
            key: key(name),
            modifiers,
        }
    }

    fn click(button: MouseButton, at: Point) -> InputAction {
        InputAction::Click { at, button }
    }

    #[test]
    fn valid_actions_pass_validation() {
        assert_eq!(
            validate_action(&InputAction::MovePointer {
                to: Point { x: -1920, y: 0 }
            }),
            Ok(())
        );
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            assert_eq!(
                validate_action(&InputAction::Click {
                    at: Point {
                        x: i32::MAX,
                        y: i32::MIN,
                    },
                    button,
                }),
                Ok(())
            );
        }
        assert_eq!(validate_action(&press_key("Enter", vec![])), Ok(()));
        assert_eq!(validate_action(&press_key("a", vec![])), Ok(()));
        assert_eq!(validate_action(&press_key("1", vec![])), Ok(()));
        assert_eq!(validate_action(&press_key("F11", vec![])), Ok(()));
        assert_eq!(validate_action(&press_key("Page_Down-1", vec![])), Ok(()));
        let longest_key = "A".repeat(MAX_KEY_NAME_BYTES);
        assert_eq!(validate_action(&press_key(&longest_key, vec![])), Ok(()));
        assert_eq!(
            validate_action(&press_key(
                "z",
                vec![
                    Modifier::Windows,
                    Modifier::Control,
                    Modifier::Alt,
                    Modifier::Shift,
                ],
            )),
            Ok(())
        );
        for text in ["a", " ", "  \t\n\r", "สวัสดี Orbit\n", "😀"] {
            assert_eq!(
                validate_action(&InputAction::TypeText {
                    text: text.to_string(),
                }),
                Ok(())
            );
        }
        let longest_text = "x".repeat(MAX_TYPE_TEXT_BYTES);
        assert_eq!(
            validate_action(&InputAction::TypeText { text: longest_text }),
            Ok(())
        );
    }

    #[test]
    fn rejects_malformed_key_names() {
        assert_eq!(
            validate_action(&press_key("", vec![])),
            Err(InputValidationError::EmptyKeyName)
        );
        let invalid_names = [
            " ",
            "Enter ",
            " PageDown",
            "Page Down",
            "Enter\n",
            "Tab\t",
            "Ctrl+A",
            "+",
            "é",
            "ก",
        ];
        for invalid in invalid_names {
            assert_eq!(
                validate_action(&press_key(invalid, vec![])),
                Err(InputValidationError::InvalidKeyName),
                "key name {:?} should be rejected",
                invalid
            );
        }
        let too_long = "A".repeat(MAX_KEY_NAME_BYTES + 1);
        assert_eq!(
            validate_action(&press_key(&too_long, vec![])),
            Err(InputValidationError::KeyNameTooLong {
                length: MAX_KEY_NAME_BYTES + 1,
                max: MAX_KEY_NAME_BYTES,
            })
        );
    }

    #[test]
    fn rejects_duplicate_modifiers() {
        assert_eq!(
            validate_action(&press_key("A", vec![Modifier::Control, Modifier::Control])),
            Err(InputValidationError::DuplicateModifier(Modifier::Control))
        );
        assert_eq!(
            validate_action(&press_key(
                "A",
                vec![
                    Modifier::Alt,
                    Modifier::Shift,
                    Modifier::Alt,
                    Modifier::Windows,
                ],
            )),
            Err(InputValidationError::DuplicateModifier(Modifier::Alt))
        );
        assert_eq!(
            validate_action(&press_key(
                "A",
                vec![
                    Modifier::Control,
                    Modifier::Alt,
                    Modifier::Shift,
                    Modifier::Windows,
                    Modifier::Windows,
                ],
            )),
            Err(InputValidationError::DuplicateModifier(Modifier::Windows))
        );
    }

    #[test]
    fn rejects_malformed_text() {
        let type_text = |text: &str| InputAction::TypeText {
            text: text.to_string(),
        };
        assert_eq!(
            validate_action(&type_text("")),
            Err(InputValidationError::EmptyText)
        );
        let disallowed = [
            ("a\0b", '\0'),
            ("\u{1b}", '\u{1b}'),
            ("bell\u{7}", '\u{7}'),
            ("del\u{7f}", '\u{7f}'),
            ("next\u{85}line", '\u{85}'),
        ];
        for (text, character) in disallowed {
            assert_eq!(
                validate_action(&type_text(text)),
                Err(InputValidationError::ControlCharacterInText { character }),
                "text {:?} should be rejected for {:?}",
                text,
                character
            );
        }
        let too_long = "x".repeat(MAX_TYPE_TEXT_BYTES + 1);
        assert_eq!(
            validate_action(&type_text(&too_long)),
            Err(InputValidationError::TextTooLong {
                length: MAX_TYPE_TEXT_BYTES + 1,
                max: MAX_TYPE_TEXT_BYTES,
            })
        );
        let thai_over = "ก".repeat(MAX_TYPE_TEXT_BYTES / 3 + 1);
        assert!(thai_over.chars().count() <= MAX_TYPE_TEXT_BYTES);
        assert!(thai_over.len() > MAX_TYPE_TEXT_BYTES);
        assert_eq!(
            validate_action(&type_text(&thai_over)),
            Err(InputValidationError::TextTooLong {
                length: thai_over.len(),
                max: MAX_TYPE_TEXT_BYTES,
            })
        );
    }

    #[test]
    fn validates_proposals_without_executing_them() {
        let valid = ActionProposal(press_key("A", vec![Modifier::Shift]));
        assert_eq!(validate_proposal(&valid), Ok(()));
        let invalid = ActionProposal(press_key("A", vec![Modifier::Shift, Modifier::Shift]));
        assert_eq!(
            validate_proposal(&invalid),
            Err(InputValidationError::DuplicateModifier(Modifier::Shift))
        );
    }

    #[test]
    fn click_presses_then_releases_the_same_button() {
        let mut coordinator = InputCoordinator::new(MockController::new());
        let action = InputAction::Click {
            at: Point { x: 10, y: 20 },
            button: MouseButton::Right,
        };
        assert_eq!(coordinator.execute(&action), Ok(()));
        assert_eq!(coordinator.state(), InputState::Active);
        assert!(coordinator.is_active());
        assert!(coordinator.held_inputs().is_empty());
        assert!(!coordinator.release_pending());
        assert!(coordinator.controller().held.is_empty());
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::Execute(action),
                MockEvent::Press(HeldInput::MouseButton(MouseButton::Right)),
                MockEvent::Release(HeldInput::MouseButton(MouseButton::Right)),
            ]
        );
    }

    #[test]
    fn press_key_presses_modifiers_in_order_and_releases_in_reverse() {
        let mut coordinator = InputCoordinator::new(MockController::new());
        let action = press_key(
            "K",
            vec![
                Modifier::Control,
                Modifier::Alt,
                Modifier::Shift,
                Modifier::Windows,
            ],
        );
        assert_eq!(coordinator.execute(&action), Ok(()));
        assert!(coordinator.controller().held.is_empty());
        assert!(coordinator.held_inputs().is_empty());
        let control = HeldInput::Modifier(Modifier::Control);
        let alt = HeldInput::Modifier(Modifier::Alt);
        let shift = HeldInput::Modifier(Modifier::Shift);
        let windows = HeldInput::Modifier(Modifier::Windows);
        let main_key = HeldInput::Key(key("K"));
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::Execute(action),
                MockEvent::Press(control.clone()),
                MockEvent::Press(alt.clone()),
                MockEvent::Press(shift.clone()),
                MockEvent::Press(windows.clone()),
                MockEvent::Press(main_key.clone()),
                MockEvent::Release(main_key),
                MockEvent::Release(windows),
                MockEvent::Release(shift),
                MockEvent::Release(alt),
                MockEvent::Release(control),
            ]
        );
    }

    #[test]
    fn executes_actions_in_submission_order() {
        let mut coordinator = InputCoordinator::new(MockController::new());
        let move_action = InputAction::MovePointer {
            to: Point { x: 1, y: 2 },
        };
        let key_action = press_key("Enter", vec![]);
        let text_action = InputAction::TypeText {
            text: "hi".to_string(),
        };
        assert_eq!(coordinator.execute(&move_action), Ok(()));
        assert_eq!(coordinator.execute(&key_action), Ok(()));
        assert_eq!(coordinator.execute(&text_action), Ok(()));
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::Execute(move_action),
                MockEvent::Execute(key_action),
                MockEvent::Press(HeldInput::Key(key("Enter"))),
                MockEvent::Release(HeldInput::Key(key("Enter"))),
                MockEvent::Execute(text_action),
            ]
        );
    }

    #[test]
    fn malformed_action_is_rejected_before_controller_and_leaves_no_side_effects() {
        let mut coordinator = InputCoordinator::new(MockController::new());
        let invalid_actions = [
            press_key("", vec![]),
            press_key("Ctrl+A", vec![]),
            press_key("A", vec![Modifier::Alt, Modifier::Alt]),
            InputAction::TypeText {
                text: String::new(),
            },
            InputAction::TypeText {
                text: "bad\0text".to_string(),
            },
        ];
        let expected_errors = vec![
            InputValidationError::EmptyKeyName,
            InputValidationError::InvalidKeyName,
            InputValidationError::DuplicateModifier(Modifier::Alt),
            InputValidationError::EmptyText,
            InputValidationError::ControlCharacterInText { character: '\0' },
        ];
        for (action, expected) in invalid_actions.iter().zip(expected_errors) {
            assert_eq!(
                coordinator.execute(action),
                Err(InputError::Invalid(expected))
            );
        }
        assert_eq!(
            coordinator.execute_proposal(&ActionProposal(press_key(
                "A",
                vec![Modifier::Shift, Modifier::Shift],
            ))),
            Err(InputError::Invalid(
                InputValidationError::DuplicateModifier(Modifier::Shift)
            ))
        );
        assert!(coordinator.controller().events.is_empty());
        assert_eq!(coordinator.state(), InputState::Active);
        assert!(coordinator.held_inputs().is_empty());
        assert!(!coordinator.release_pending());
        assert!(coordinator.controller().held.is_empty());

        let valid = press_key("Enter", vec![]);
        assert_eq!(coordinator.execute(&valid), Ok(()));
        assert_eq!(coordinator.controller().events.len(), 3);
    }

    #[test]
    fn valid_proposal_executes_through_controller() {
        let mut coordinator = InputCoordinator::new(MockController::new());
        let action = click(MouseButton::Left, Point { x: 5, y: 6 });
        let proposal = ActionProposal(action.clone());
        assert_eq!(coordinator.execute_proposal(&proposal), Ok(()));
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::Execute(action),
                MockEvent::Press(HeldInput::MouseButton(MouseButton::Left)),
                MockEvent::Release(HeldInput::MouseButton(MouseButton::Left)),
            ]
        );
    }

    #[test]
    fn failure_before_any_press_still_halts_and_attempts_release() {
        let mut mock = MockController::new();
        mock.execute_fault = Some(ExecuteFault::BeforePress);
        let mut coordinator = InputCoordinator::new(mock);
        let action = press_key("A", vec![Modifier::Control]);
        assert_eq!(
            coordinator.execute(&action),
            Err(InputError::Controller(MockError::ExecuteFailed))
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::ControllerFailed)
        );
        assert!(coordinator.controller().held.is_empty());
        assert!(!coordinator.release_pending());
        assert!(coordinator.held_inputs().is_empty());
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::Execute(action),
                MockEvent::ReleaseAll {
                    held_before: Vec::new(),
                },
            ]
        );
        assert_eq!(
            coordinator.execute(&InputAction::MovePointer {
                to: Point { x: 0, y: 0 }
            }),
            Err(InputError::Halted(InputHaltReason::ControllerFailed))
        );
        assert_eq!(coordinator.controller().events.len(), 2);
    }

    #[test]
    fn controller_failure_after_press_releases_immediately_and_halts() {
        let mut mock = MockController::new();
        mock.execute_fault = Some(ExecuteFault::AfterPress);
        let mut coordinator = InputCoordinator::new(mock);
        let action = press_key("A", vec![Modifier::Shift]);
        assert_eq!(
            coordinator.execute(&action),
            Err(InputError::Controller(MockError::ExecuteFailed))
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::ControllerFailed)
        );
        assert!(coordinator.held_inputs().is_empty());
        assert!(!coordinator.release_pending());
        assert!(coordinator.controller().held.is_empty());
        let released = vec![
            HeldInput::Modifier(Modifier::Shift),
            HeldInput::Key(key("A")),
        ];
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::Execute(action),
                MockEvent::Press(HeldInput::Modifier(Modifier::Shift)),
                MockEvent::Press(HeldInput::Key(key("A"))),
                MockEvent::ReleaseAll {
                    held_before: released,
                },
            ]
        );
        let event_count = coordinator.controller().events.len();

        let follow_up = InputAction::TypeText {
            text: "later".to_string(),
        };
        assert_eq!(
            coordinator.execute(&follow_up),
            Err(InputError::Halted(InputHaltReason::ControllerFailed))
        );
        assert_eq!(
            coordinator.execute(&press_key("", vec![])),
            Err(InputError::Halted(InputHaltReason::ControllerFailed))
        );
        assert_eq!(coordinator.controller().events.len(), event_count);
        assert!(coordinator.controller().held.is_empty());

        assert_eq!(coordinator.resume(), Ok(()));
        assert_eq!(coordinator.state(), InputState::Active);
        assert_eq!(coordinator.execute(&follow_up), Ok(()));
        assert_eq!(coordinator.controller().events.len(), event_count + 1);
    }

    #[test]
    fn failed_release_keeps_held_state_tracked_and_blocks_until_release_succeeds() {
        let mut mock = MockController::new();
        mock.execute_fault = Some(ExecuteFault::DuringRelease);
        mock.release_all_fails = true;
        let mut coordinator = InputCoordinator::new(mock);
        let action = press_key("A", vec![Modifier::Control, Modifier::Shift]);
        assert_eq!(
            coordinator.execute(&action),
            Err(InputError::ControllerRelease {
                execute: MockError::ExecuteFailed,
                release: MockError::ReleaseFailed,
            })
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::ControllerFailed)
        );
        assert!(coordinator.release_pending());
        let tracked = vec![
            HeldInput::Modifier(Modifier::Control),
            HeldInput::Modifier(Modifier::Shift),
            HeldInput::Key(key("A")),
        ];
        assert_eq!(coordinator.held_inputs(), tracked.as_slice());
        assert_eq!(
            coordinator.controller().held,
            vec![
                HeldInput::Modifier(Modifier::Control),
                HeldInput::Modifier(Modifier::Shift),
            ]
        );
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::Execute(action),
                MockEvent::Press(HeldInput::Modifier(Modifier::Control)),
                MockEvent::Press(HeldInput::Modifier(Modifier::Shift)),
                MockEvent::Press(HeldInput::Key(key("A"))),
                MockEvent::Release(HeldInput::Key(key("A"))),
                MockEvent::ReleaseAll {
                    held_before: vec![
                        HeldInput::Modifier(Modifier::Control),
                        HeldInput::Modifier(Modifier::Shift),
                    ],
                },
            ]
        );
        let event_count = coordinator.controller().events.len();

        assert_eq!(
            coordinator.execute(&InputAction::MovePointer {
                to: Point { x: 0, y: 0 }
            }),
            Err(InputError::Halted(InputHaltReason::ControllerFailed))
        );
        assert_eq!(coordinator.controller().events.len(), event_count);

        assert_eq!(
            coordinator.resume(),
            Err(InputError::Release(MockError::ReleaseFailed))
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::ControllerFailed)
        );
        assert!(coordinator.release_pending());
        assert_eq!(coordinator.held_inputs(), tracked.as_slice());
        assert_eq!(coordinator.controller().events.len(), event_count + 1);
        assert!(matches!(
            coordinator.controller().events.last(),
            Some(MockEvent::ReleaseAll { .. })
        ));

        coordinator.controller.release_all_fails = false;
        assert_eq!(coordinator.resume(), Ok(()));
        assert_eq!(coordinator.state(), InputState::Active);
        assert!(!coordinator.release_pending());
        assert!(coordinator.held_inputs().is_empty());
        assert!(coordinator.controller().held.is_empty());

        let next = InputAction::MovePointer {
            to: Point { x: 3, y: 4 },
        };
        assert_eq!(coordinator.execute(&next), Ok(()));
        assert_eq!(
            coordinator.controller().events.last(),
            Some(&MockEvent::Execute(next))
        );
    }

    #[test]
    fn failed_action_without_named_keys_still_tracks_pending_release() {
        let mut mock = MockController::new();
        mock.execute_fault = Some(ExecuteFault::AfterPress);
        mock.release_all_fails = true;
        let mut coordinator = InputCoordinator::new(mock);
        let action = InputAction::TypeText {
            text: "hello".to_string(),
        };
        assert_eq!(
            coordinator.execute(&action),
            Err(InputError::ControllerRelease {
                execute: MockError::ExecuteFailed,
                release: MockError::ReleaseFailed,
            })
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::ControllerFailed)
        );
        assert!(coordinator.held_inputs().is_empty());
        assert!(coordinator.release_pending());
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::Execute(action),
                MockEvent::ReleaseAll {
                    held_before: Vec::new(),
                },
            ]
        );
        assert_eq!(
            coordinator.resume(),
            Err(InputError::Release(MockError::ReleaseFailed))
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::ControllerFailed)
        );
        assert!(coordinator.release_pending());
        coordinator.controller.release_all_fails = false;
        assert_eq!(coordinator.resume(), Ok(()));
        assert_eq!(coordinator.state(), InputState::Active);
        assert!(!coordinator.release_pending());
    }

    fn assert_halt_releases_and_blocks<F>(halt: F, expected_reason: InputHaltReason)
    where
        F: FnOnce(&mut InputCoordinator<MockController>) -> Result<(), InputError<MockError>>,
    {
        let mut coordinator = InputCoordinator::new(MockController::new());
        let first = click(MouseButton::Left, Point { x: 1, y: 2 });
        assert_eq!(coordinator.execute(&first), Ok(()));

        // Simulate an adapter still holding input when the halt arrives. The
        // coordinator's own ledger does not know about these holds.
        coordinator
            .controller
            .force_hold(HeldInput::MouseButton(MouseButton::Left));
        coordinator
            .controller
            .force_hold(HeldInput::Key(key("Space")));
        let before = vec![
            HeldInput::MouseButton(MouseButton::Left),
            HeldInput::Key(key("Space")),
        ];
        assert_eq!(coordinator.state(), InputState::Active);
        assert!(coordinator.held_inputs().is_empty());

        assert_eq!(halt(&mut coordinator), Ok(()));
        assert_eq!(coordinator.state(), InputState::Halted(expected_reason));
        assert!(!coordinator.release_pending());
        assert!(coordinator.held_inputs().is_empty());
        assert!(coordinator.controller.held.is_empty());
        assert_eq!(
            coordinator.controller.events.last(),
            Some(&MockEvent::ReleaseAll {
                held_before: before,
            })
        );
        let event_count = coordinator.controller.events.len();

        let pending = InputAction::TypeText {
            text: "must not be typed".to_string(),
        };
        assert_eq!(
            coordinator.execute(&pending),
            Err(InputError::Halted(expected_reason))
        );
        assert_eq!(
            coordinator.execute_proposal(&ActionProposal(press_key("", vec![]))),
            Err(InputError::Halted(expected_reason))
        );
        assert_eq!(coordinator.controller.events.len(), event_count);
        assert!(coordinator.controller.held.is_empty());

        assert_eq!(coordinator.resume(), Ok(()));
        assert_eq!(coordinator.state(), InputState::Active);
        assert_eq!(coordinator.execute(&pending), Ok(()));
        assert_eq!(
            coordinator.controller.events.last(),
            Some(&MockEvent::Execute(pending))
        );
    }

    #[test]
    fn stop_releases_held_input_and_blocks_later_actions() {
        assert_halt_releases_and_blocks(
            |coordinator: &mut InputCoordinator<MockController>| coordinator.stop(),
            InputHaltReason::StopRequested,
        );
    }

    #[test]
    fn cancel_releases_held_input_and_blocks_later_actions() {
        assert_halt_releases_and_blocks(
            |coordinator: &mut InputCoordinator<MockController>| coordinator.cancel(),
            InputHaltReason::Cancelled,
        );
    }

    #[test]
    fn focus_loss_releases_held_input_and_blocks_later_actions() {
        assert_halt_releases_and_blocks(
            |coordinator: &mut InputCoordinator<MockController>| coordinator.focus_lost(),
            InputHaltReason::FocusLost,
        );
    }

    #[test]
    fn stop_calls_release_all_even_when_nothing_is_tracked() {
        let mut coordinator = InputCoordinator::new(MockController::new());
        assert_eq!(coordinator.stop(), Ok(()));
        assert_eq!(
            coordinator.controller().events,
            vec![MockEvent::ReleaseAll {
                held_before: Vec::new(),
            }]
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::StopRequested)
        );
        assert!(!coordinator.release_pending());
        assert!(coordinator.held_inputs().is_empty());

        let mut active = InputCoordinator::new(MockController::new());
        assert_eq!(active.resume(), Ok(()));
        assert!(active.controller().events.is_empty());
    }

    #[test]
    fn stop_while_input_is_still_held_retries_release_until_it_succeeds() {
        let mut mock = MockController::new();
        mock.execute_fault = Some(ExecuteFault::AfterPress);
        mock.release_all_fails = true;
        let mut coordinator = InputCoordinator::new(mock);
        let action = click(MouseButton::Middle, Point { x: 7, y: 8 });
        let held_button = HeldInput::MouseButton(MouseButton::Middle);
        assert_eq!(
            coordinator.execute(&action),
            Err(InputError::ControllerRelease {
                execute: MockError::ExecuteFailed,
                release: MockError::ReleaseFailed,
            })
        );
        assert_eq!(
            coordinator.held_inputs(),
            vec![held_button.clone()].as_slice()
        );
        assert_eq!(coordinator.controller.held, vec![held_button.clone()]);

        assert_eq!(
            coordinator.stop(),
            Err(InputError::Release(MockError::ReleaseFailed))
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::StopRequested)
        );
        assert!(coordinator.release_pending());
        assert_eq!(coordinator.controller.held, vec![held_button]);

        coordinator.controller.release_all_fails = false;
        assert_eq!(coordinator.stop(), Ok(()));
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::StopRequested)
        );
        assert!(!coordinator.release_pending());
        assert!(coordinator.held_inputs().is_empty());
        assert!(coordinator.controller.held.is_empty());
        assert_eq!(
            coordinator.execute(&InputAction::MovePointer {
                to: Point { x: 0, y: 0 }
            }),
            Err(InputError::Halted(InputHaltReason::StopRequested))
        );
        assert_eq!(coordinator.resume(), Ok(()));
        assert_eq!(coordinator.state(), InputState::Active);
    }

    #[test]
    fn failed_release_on_stop_leaves_coordinator_halted_and_resume_retries() {
        let mut mock = MockController::new();
        mock.release_all_fails = true;
        let mut coordinator = InputCoordinator::new(mock);
        assert_eq!(
            coordinator.cancel(),
            Err(InputError::Release(MockError::ReleaseFailed))
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::Cancelled)
        );
        assert!(coordinator.release_pending());
        assert_eq!(
            coordinator.resume(),
            Err(InputError::Release(MockError::ReleaseFailed))
        );
        assert_eq!(
            coordinator.state(),
            InputState::Halted(InputHaltReason::Cancelled)
        );
        assert!(coordinator.release_pending());
        coordinator.controller.release_all_fails = false;
        assert_eq!(coordinator.resume(), Ok(()));
        assert_eq!(coordinator.state(), InputState::Active);
        assert!(!coordinator.release_pending());
        assert_eq!(
            coordinator.controller().events,
            vec![
                MockEvent::ReleaseAll {
                    held_before: Vec::new(),
                },
                MockEvent::ReleaseAll {
                    held_before: Vec::new(),
                },
                MockEvent::ReleaseAll {
                    held_before: Vec::new(),
                },
            ]
        );
        assert_eq!(coordinator.execute(&press_key("Enter", vec![])), Ok(()));
    }
}

#[cfg(test)]
mod structured_v2_tests {
    use super::*;
    use crate::screen::{ObservationRevision, Point, WindowId};

    fn key(name: &str) -> KeyName {
        KeyName(name.into())
    }

    fn observation(value: u64) -> ObservationRevision {
        ObservationRevision(value)
    }

    #[test]
    fn desktop_actions_accept_only_the_scoped_vocabulary() {
        let at = Point::new(-100, 240);
        let valid = [
            DesktopAction::MovePointer { at },
            DesktopAction::Click {
                at,
                button: MouseButton::Left,
                count: ClickCount::Single,
            },
            DesktopAction::Click {
                at,
                button: MouseButton::Right,
                count: ClickCount::Double,
            },
            DesktopAction::Scroll {
                at,
                direction: ScrollDirection::Up,
            },
            DesktopAction::Scroll {
                at,
                direction: ScrollDirection::Down,
            },
            DesktopAction::Drag {
                from: Point::new(0, 0),
                to: Point::new(10, 10),
                button: MouseButton::Left,
            },
            DesktopAction::PressKey {
                key: key("Left"),
                modifiers: vec![Modifier::Shift],
            },
            DesktopAction::PressKey {
                key: key("Enter"),
                modifiers: vec![],
            },
            DesktopAction::PressKey {
                key: key("PageDown"),
                modifiers: vec![],
            },
        ];
        for action in &valid {
            assert_eq!(validate_desktop_action(action), Ok(()), "{action:?}");
        }
        // Unicode Thai, English, newline, and tab are accepted.
        let thai = format!("ทดสอบ Orbit ไทย 123{}Orbit line 2{}!", '\n', '\t');
        assert_eq!(
            validate_desktop_action(&DesktopAction::TypeText { text: thai }),
            Ok(())
        );

        assert_eq!(
            validate_desktop_action(&DesktopAction::Click {
                at,
                button: MouseButton::Middle,
                count: ClickCount::Single,
            }),
            Err(DesktopActionError::UnsupportedButton(MouseButton::Middle))
        );
        assert_eq!(
            validate_desktop_action(&DesktopAction::Scroll {
                at,
                direction: ScrollDirection::Left,
            }),
            Err(DesktopActionError::UnsupportedScrollDirection(
                ScrollDirection::Left
            ))
        );
        assert_eq!(
            validate_desktop_action(&DesktopAction::Drag {
                from: at,
                to: at,
                button: MouseButton::Left,
            }),
            Err(DesktopActionError::DegenerateDrag)
        );
        assert_eq!(
            validate_desktop_action(&DesktopAction::Drag {
                from: at,
                to: Point::new(10, 10),
                button: MouseButton::Right,
            }),
            Err(DesktopActionError::UnsupportedDragButton(
                MouseButton::Right
            ))
        );
        assert_eq!(
            validate_desktop_action(&DesktopAction::PressKey {
                key: key("Left"),
                modifiers: vec![Modifier::Alt],
            }),
            Err(DesktopActionError::UnsupportedModifier(Modifier::Alt))
        );
        assert_eq!(
            validate_desktop_action(&DesktopAction::PressKey {
                key: key("Enter"),
                modifiers: vec![Modifier::Shift],
            }),
            Err(DesktopActionError::UnsupportedKey)
        );
        assert_eq!(
            validate_desktop_action(&DesktopAction::PressKey {
                key: key("F4"),
                modifiers: vec![],
            }),
            Err(DesktopActionError::UnsupportedKey)
        );
        assert_eq!(
            validate_desktop_action(&DesktopAction::PressKey {
                key: key("a+b"),
                modifiers: vec![],
            }),
            Err(DesktopActionError::Invalid(
                InputValidationError::InvalidKeyName
            ))
        );
        assert_eq!(
            validate_desktop_action(&DesktopAction::TypeText { text: "".into() }),
            Err(DesktopActionError::Invalid(InputValidationError::EmptyText))
        );
        let carriage = format!("a{}b", char::from(13));
        assert_eq!(
            validate_desktop_action(&DesktopAction::TypeText { text: carriage }),
            Err(DesktopActionError::CarriageReturnNotSupported)
        );
        let oversized = "a".repeat(MAX_TYPE_TEXT_BYTES + 1);
        assert!(matches!(
            validate_desktop_action(&DesktopAction::TypeText { text: oversized }),
            Err(DesktopActionError::Invalid(
                InputValidationError::TextTooLong { .. }
            ))
        ));
        assert!(format!("{}", DesktopActionError::DegenerateDrag).contains("identical"));
        assert!(format!("{}", DispatchBlock::UserActivity).contains("user input"));
    }

    #[test]
    fn v1_schema_is_preserved_for_existing_callers() {
        // F4/Alt were always structurally valid for the v1 InputAction contract.
        // The widened v2 backend is stricter without breaking v1 callers.
        let action = InputAction::PressKey {
            key: key("F4"),
            modifiers: vec![Modifier::Alt],
        };
        assert_eq!(validate_action(&action), Ok(()));
        assert!(validate_desktop_action(&DesktopAction::PressKey {
            key: key("F4"),
            modifiers: vec![Modifier::Alt],
        })
        .is_err());
    }

    #[test]
    fn fingerprints_cover_every_behavioral_field() {
        let base = DesktopAction::Click {
            at: Point::new(10, 20),
            button: MouseButton::Left,
            count: ClickCount::Single,
        };
        assert_eq!(base.fingerprint(), base.clone().fingerprint());
        let mut seen = vec![base.fingerprint()];
        let variants = [
            DesktopAction::Click {
                at: Point::new(11, 20),
                button: MouseButton::Left,
                count: ClickCount::Single,
            },
            DesktopAction::Click {
                at: Point::new(10, 20),
                button: MouseButton::Right,
                count: ClickCount::Single,
            },
            DesktopAction::Click {
                at: Point::new(10, 20),
                button: MouseButton::Left,
                count: ClickCount::Double,
            },
            DesktopAction::TypeText { text: "a".into() },
            DesktopAction::TypeText { text: "b".into() },
            DesktopAction::PressKey {
                key: key("Left"),
                modifiers: vec![],
            },
            DesktopAction::PressKey {
                key: key("Left"),
                modifiers: vec![Modifier::Shift],
            },
            DesktopAction::PressKey {
                key: key("Right"),
                modifiers: vec![Modifier::Shift],
            },
            DesktopAction::Drag {
                from: Point::new(0, 0),
                to: Point::new(5, 5),
                button: MouseButton::Left,
            },
            DesktopAction::MovePointer {
                at: Point::new(0, 0),
            },
        ];
        for variant in variants {
            let fingerprint = variant.fingerprint();
            assert!(!seen.contains(&fingerprint), "collision for {variant:?}");
            seen.push(fingerprint);
        }
    }

    #[test]
    fn delivery_ledger_refuses_duplicates_and_bounds_memory() {
        let mut ledger = DeliveryLedger::new();
        assert!(ledger.is_empty());
        assert_eq!(ledger.capacity(), DELIVERY_LEDGER_CAPACITY);
        let key = AttemptKey {
            observation: observation(7),
            action: 42,
        };
        let first = ledger.begin(key).unwrap();
        assert_eq!(ledger.status(first), Some(DeliveryStatus::Dispatched));
        assert_eq!(ledger.begin(key), Err(LedgerError::Duplicate));
        assert_eq!(ledger.len(), 1);

        // An uncertain delivery is recorded and cannot be retried under the
        // same observation revision.
        ledger.settle(first, DeliveryStatus::Uncertain).unwrap();
        assert_eq!(ledger.status(first), Some(DeliveryStatus::Uncertain));
        assert_eq!(ledger.settle(first, DeliveryStatus::Uncertain), Ok(()));
        assert_eq!(
            ledger.settle(first, DeliveryStatus::Confirmed),
            Err(LedgerError::AlreadySettled)
        );
        assert_eq!(
            ledger.settle(first, DeliveryStatus::Dispatched),
            Err(LedgerError::UnknownAttempt)
        );
        assert_eq!(ledger.begin(key), Err(LedgerError::Duplicate));

        // A fresh observation revision may attempt the same action again.
        let fresh = ledger
            .begin(AttemptKey {
                observation: observation(8),
                action: 42,
            })
            .unwrap();
        assert_ne!(fresh, first);
        ledger.settle(fresh, DeliveryStatus::Confirmed).unwrap();
        assert_eq!(ledger.status(fresh), Some(DeliveryStatus::Confirmed));

        // Existing entries are never evicted: a full ledger refuses work.
        let mut small = DeliveryLedger::with_capacity(2);
        assert_eq!(small.capacity(), 2);
        small
            .begin(AttemptKey {
                observation: observation(1),
                action: 1,
            })
            .unwrap();
        small
            .begin(AttemptKey {
                observation: observation(1),
                action: 2,
            })
            .unwrap();
        assert_eq!(
            small.begin(AttemptKey {
                observation: observation(1),
                action: 3,
            }),
            Err(LedgerError::Full)
        );
        assert_eq!(small.len(), 2);
        assert_eq!(
            small.settle(AttemptId(999), DeliveryStatus::Failed),
            Err(LedgerError::UnknownAttempt)
        );
        assert_eq!(DeliveryLedger::with_capacity(0).capacity(), 1);
        assert_eq!(DeliveryLedger::with_capacity(usize::MAX).capacity(), 4096);
        assert_eq!(
            DeliveryLedger::default().capacity(),
            DELIVERY_LEDGER_CAPACITY
        );
    }

    #[test]
    fn intervention_watch_detects_activity_focus_loss_and_rearm() {
        let expected = WindowId(10);
        let baseline = ActivitySnapshot {
            input_tick: 100,
            foreground: expected,
        };
        let mut watch = InterventionWatch::arm(expected, baseline);
        assert_eq!(watch.expected(), expected);
        assert_eq!(watch.baseline(), baseline);
        assert_eq!(watch.evaluate(baseline), Intervention::None);
        assert!(watch.is_clear(baseline));

        let activity = ActivitySnapshot {
            input_tick: 101,
            foreground: expected,
        };
        assert_eq!(watch.evaluate(activity), Intervention::UserActivity);
        assert!(!watch.is_clear(activity));

        let decoy = ActivitySnapshot {
            input_tick: 100,
            foreground: WindowId(11),
        };
        assert_eq!(
            watch.evaluate(decoy),
            Intervention::FocusChanged {
                expected,
                observed: WindowId(11)
            }
        );
        // Focus loss takes precedence when both changed.
        let both = ActivitySnapshot {
            input_tick: 200,
            foreground: WindowId(0),
        };
        assert_eq!(
            watch.evaluate(both),
            Intervention::FocusChanged {
                expected,
                observed: WindowId(0)
            }
        );

        // Rearming accepts a new baseline only through this explicit call.
        watch.rearm(activity);
        assert_eq!(watch.evaluate(activity), Intervention::None);
        assert_eq!(watch.evaluate(baseline), Intervention::UserActivity);

        // Tick wrap-around is still detected as new input.
        let wrapped = InterventionWatch::arm(
            expected,
            ActivitySnapshot {
                input_tick: u32::MAX,
                foreground: expected,
            },
        );
        assert_eq!(
            wrapped.evaluate(ActivitySnapshot {
                input_tick: 0,
                foreground: expected,
            }),
            Intervention::UserActivity
        );
    }

    #[test]
    fn dispatch_reports_are_truthful_about_dispatch_and_confirmation() {
        let blocked = DispatchReport::blocked(observation(3), DispatchBlock::Occluded);
        assert_eq!(blocked.status, DeliveryStatus::NotDispatched);
        assert_eq!(blocked.block, Some(DispatchBlock::Occluded));
        assert!(!blocked.dispatched);
        assert_eq!(blocked.observation, observation(3));

        let delivered = DispatchReport::delivered(observation(3));
        assert_eq!(delivered.status, DeliveryStatus::Dispatched);
        assert!(delivered.dispatched && delivered.block.is_none());

        let confirmed = DispatchReport::confirmed(observation(4));
        assert_eq!(confirmed.status, DeliveryStatus::Confirmed);
        assert!(confirmed.dispatched && confirmed.block.is_none());

        let uncertain = DispatchReport::uncertain(observation(5), DispatchBlock::TargetChanged);
        assert_eq!(uncertain.status, DeliveryStatus::Uncertain);
        assert!(uncertain.dispatched);
        assert_eq!(uncertain.block, Some(DispatchBlock::TargetChanged));

        // The debug form carries no media or typed text.
        assert!(!format!("{uncertain:?}").contains("Orbit"));
    }
}
