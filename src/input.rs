//! Structured input contracts for controlling the desktop.
//!
//! Nothing here sends mouse or keyboard input. The distinction between a
//! proposal and an executable action is a design boundary, not enforcement.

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
