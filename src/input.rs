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
                        Some(_) => {
                            Err(MockError::ExecuteFailed)
                        }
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
            validate_action(&press_key(
                "A",
                vec![Modifier::Control, Modifier::Control]
            )),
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
        let invalid_actions = vec![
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
            coordinator.execute(&InputAction::MovePointer { to: Point { x: 0, y: 0 } }),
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
            coordinator.execute(&InputAction::MovePointer { to: Point { x: 0, y: 0 } }),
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

        let next = InputAction::MovePointer { to: Point { x: 3, y: 4 } };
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
        assert_eq!(
            coordinator.state(),
            InputState::Halted(expected_reason)
        );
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
        assert_eq!(coordinator.held_inputs(), vec![held_button.clone()].as_slice());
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
            coordinator.execute(&InputAction::MovePointer { to: Point { x: 0, y: 0 } }),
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
