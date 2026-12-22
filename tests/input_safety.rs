//! Regression tests for held-input bookkeeping and backend failure handling.
//!
//! These tests use only the public input API and an in-memory mock controller.
//! They inject no operating-system input, make no Windows calls, and do not
//! claim that a real backend releases physical buttons or keys.

use orbit_desktop::input::{
    HeldInput, InputAction, InputController, InputCoordinator, InputError, InputHaltReason,
    InputState, KeyName, Modifier, MouseButton,
};
use orbit_desktop::screen::Point;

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
    /// Press only the first `usize` inputs, then fail.
    AfterPresses(usize),
    /// Press every input, release the first `usize` inputs in normal release
    /// order, then fail.
    AfterReleases(usize),
}

/// In-memory stand-in for an input backend.
///
/// It records calls and keeps its own mock `held` list, separate from the
/// coordinator's conservative `held_inputs` ledger. A failing `release_all`
/// leaves the mock holds untouched, like a backend that could not release them.
struct MockBackend {
    events: Vec<MockEvent>,
    held: Vec<HeldInput>,
    execute_fault: Option<ExecuteFault>,
    release_all_failures_remaining: usize,
}

impl MockBackend {
    fn new() -> Self {
        Self {
            events: Vec::new(),
            held: Vec::new(),
            execute_fault: None,
            release_all_failures_remaining: 0,
        }
    }

    fn holding(held: &[HeldInput]) -> Self {
        Self {
            held: held.to_vec(),
            ..Self::new()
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
            .expect("mock released an input that it was not holding");
        self.held.remove(position);
        self.events.push(MockEvent::Release(input.clone()));
    }
}

impl InputController for MockBackend {
    type Error = MockError;

    fn execute(&mut self, action: &InputAction) -> Result<(), Self::Error> {
        self.events.push(MockEvent::Execute(action.clone()));
        let fault = self.execute_fault.take();
        let (presses, releases): (Vec<HeldInput>, Vec<HeldInput>) = match action {
            InputAction::MovePointer { .. } | InputAction::TypeText { .. } => {
                return match fault {
                    None => Ok(()),
                    Some(_) => Err(MockError::ExecuteFailed),
                };
            }
            InputAction::Click { button, .. } => {
                let input = HeldInput::MouseButton(*button);
                (vec![input.clone()], vec![input])
            }
            InputAction::PressKey { key, modifiers } => {
                let mut presses = Vec::with_capacity(modifiers.len() + 1);
                for &modifier in modifiers {
                    presses.push(HeldInput::Modifier(modifier));
                }
                presses.push(HeldInput::Key(key.clone()));
                let releases = presses.iter().rev().cloned().collect();
                (presses, releases)
            }
        };

        match fault {
            None => {
                for input in presses {
                    self.press(input);
                }
                for input in &releases {
                    self.release(input);
                }
                Ok(())
            }
            Some(ExecuteFault::AfterPresses(count)) => {
                assert!(
                    count <= presses.len(),
                    "fault cannot press more inputs than the action contains"
                );
                for input in presses.into_iter().take(count) {
                    self.press(input);
                }
                Err(MockError::ExecuteFailed)
            }
            Some(ExecuteFault::AfterReleases(count)) => {
                assert!(
                    count <= releases.len(),
                    "fault cannot release more inputs than the action contains"
                );
                for input in presses {
                    self.press(input);
                }
                for input in releases.iter().take(count) {
                    self.release(input);
                }
                Err(MockError::ExecuteFailed)
            }
        }
    }

    fn release_all(&mut self) -> Result<(), Self::Error> {
        let held_before = self.held.clone();
        self.events.push(MockEvent::ReleaseAll { held_before });
        if self.release_all_failures_remaining > 0 {
            self.release_all_failures_remaining -= 1;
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

fn click(button: MouseButton, x: i32, y: i32) -> InputAction {
    InputAction::Click {
        at: Point { x, y },
        button,
    }
}

#[test]
fn partial_press_failure_keeps_conservative_holds_pending_across_failed_retries() {
    let action = press_key("A", vec![Modifier::Control, Modifier::Shift]);
    let control = HeldInput::Modifier(Modifier::Control);
    let shift = HeldInput::Modifier(Modifier::Shift);
    let main_key = HeldInput::Key(key("A"));
    let possible_holds = vec![control.clone(), shift.clone(), main_key];

    let mut backend = MockBackend::new();
    backend.execute_fault = Some(ExecuteFault::AfterPresses(1));
    backend.release_all_failures_remaining = 2;
    let mut coordinator = InputCoordinator::new(backend);
    assert!(coordinator.is_active());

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
    assert!(!coordinator.is_active());
    assert!(coordinator.release_pending());
    // The coordinator records the whole failed action, although the mock only
    // pressed the first modifier before failing.
    assert_eq!(coordinator.held_inputs(), possible_holds.as_slice());
    assert_eq!(coordinator.controller().held, vec![control.clone()]);
    assert_eq!(
        coordinator.controller().events,
        vec![
            MockEvent::Execute(action.clone()),
            MockEvent::Press(control.clone()),
            MockEvent::ReleaseAll {
                held_before: vec![control.clone()],
            },
        ]
    );

    let blocked = InputAction::TypeText {
        text: "must not be typed".to_string(),
    };
    assert_eq!(
        coordinator.execute(&blocked),
        Err(InputError::Halted(InputHaltReason::ControllerFailed))
    );
    assert_eq!(coordinator.controller().events.len(), 3);
    assert_eq!(coordinator.controller().held, vec![control.clone()]);

    // Another halt retries release_all. The backend still fails, so neither
    // the pending flag nor the tracked holds may be cleared.
    assert_eq!(
        coordinator.cancel(),
        Err(InputError::Release(MockError::ReleaseFailed))
    );
    assert_eq!(
        coordinator.state(),
        InputState::Halted(InputHaltReason::Cancelled)
    );
    assert!(coordinator.release_pending());
    assert_eq!(coordinator.held_inputs(), possible_holds.as_slice());
    assert_eq!(coordinator.controller().held, vec![control.clone()]);
    assert_eq!(coordinator.controller().events.len(), 4);
    assert_eq!(
        coordinator.controller().events.last(),
        Some(&MockEvent::ReleaseAll {
            held_before: vec![control.clone()],
        })
    );

    // A later halt succeeds in releasing the mock hold. Only now is the
    // conservative ledger cleared, and the coordinator remains halted.
    assert_eq!(coordinator.stop(), Ok(()));
    assert_eq!(
        coordinator.state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!coordinator.release_pending());
    assert!(coordinator.held_inputs().is_empty());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(coordinator.controller().events.len(), 5);
    assert_eq!(
        coordinator.controller().events.last(),
        Some(&MockEvent::ReleaseAll {
            held_before: vec![control],
        })
    );

    assert_eq!(
        coordinator.execute(&blocked),
        Err(InputError::Halted(InputHaltReason::StopRequested))
    );
    assert_eq!(coordinator.controller().events.len(), 5);
    assert_eq!(coordinator.resume(), Ok(()));
    assert_eq!(coordinator.state(), InputState::Active);
    assert_eq!(coordinator.execute(&blocked), Ok(()));
}

#[test]
fn partial_release_failure_still_halts_and_clears_holds_after_release_all_succeeds() {
    let action = press_key("A", vec![Modifier::Control, Modifier::Shift]);
    let control = HeldInput::Modifier(Modifier::Control);
    let shift = HeldInput::Modifier(Modifier::Shift);
    let main_key = HeldInput::Key(key("A"));

    let mut backend = MockBackend::new();
    backend.execute_fault = Some(ExecuteFault::AfterReleases(2));
    let mut coordinator = InputCoordinator::new(backend);

    assert_eq!(
        coordinator.execute(&action),
        Err(InputError::Controller(MockError::ExecuteFailed))
    );
    assert_eq!(
        coordinator.state(),
        InputState::Halted(InputHaltReason::ControllerFailed)
    );
    assert!(!coordinator.release_pending());
    assert!(coordinator.held_inputs().is_empty());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(
        coordinator.controller().events,
        vec![
            MockEvent::Execute(action),
            MockEvent::Press(control.clone()),
            MockEvent::Press(shift.clone()),
            MockEvent::Press(main_key.clone()),
            MockEvent::Release(main_key),
            MockEvent::Release(shift),
            MockEvent::ReleaseAll {
                held_before: vec![control],
            },
        ]
    );

    let next = click(MouseButton::Left, 4, 5);
    let event_count = coordinator.controller().events.len();
    assert_eq!(
        coordinator.execute(&next),
        Err(InputError::Halted(InputHaltReason::ControllerFailed))
    );
    assert_eq!(coordinator.controller().events.len(), event_count);
    assert_eq!(coordinator.resume(), Ok(()));
    assert_eq!(coordinator.state(), InputState::Active);
    assert_eq!(coordinator.execute(&next), Ok(()));
}

#[test]
fn focus_loss_with_existing_backend_holds_is_pending_until_release_all_succeeds() {
    let right = HeldInput::MouseButton(MouseButton::Right);
    let space = HeldInput::Key(key("Space"));
    let backend_holds = vec![right, space];

    let mut backend = MockBackend::holding(&backend_holds);
    backend.release_all_failures_remaining = 1;
    let mut coordinator = InputCoordinator::new(backend);
    assert!(coordinator.is_active());
    // These holds exist only in the mock backend, so the coordinator's ledger
    // is empty. Empty held_inputs does not mean the backend released anything.
    assert!(coordinator.held_inputs().is_empty());
    assert!(!coordinator.release_pending());

    assert_eq!(
        coordinator.focus_lost(),
        Err(InputError::Release(MockError::ReleaseFailed))
    );
    assert_eq!(
        coordinator.state(),
        InputState::Halted(InputHaltReason::FocusLost)
    );
    assert!(coordinator.release_pending());
    assert!(coordinator.held_inputs().is_empty());
    assert_eq!(coordinator.controller().held, backend_holds);
    assert_eq!(
        coordinator.controller().events,
        vec![MockEvent::ReleaseAll {
            held_before: backend_holds.clone(),
        }]
    );

    let pending = click(MouseButton::Left, 9, 10);
    let event_count = coordinator.controller().events.len();
    assert_eq!(
        coordinator.execute(&pending),
        Err(InputError::Halted(InputHaltReason::FocusLost))
    );
    assert_eq!(coordinator.controller().events.len(), event_count);
    assert_eq!(coordinator.controller().held, backend_holds);

    // resume retries release_all. It becomes active only after the mock
    // backend reports that the release succeeded.
    assert_eq!(coordinator.resume(), Ok(()));
    assert_eq!(coordinator.state(), InputState::Active);
    assert!(!coordinator.release_pending());
    assert!(coordinator.held_inputs().is_empty());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(
        coordinator.controller().events,
        vec![
            MockEvent::ReleaseAll {
                held_before: backend_holds.clone(),
            },
            MockEvent::ReleaseAll {
                held_before: backend_holds,
            },
        ]
    );

    assert_eq!(coordinator.execute(&pending), Ok(()));
    assert_eq!(
        coordinator.controller().events.last(),
        Some(&MockEvent::Release(HeldInput::MouseButton(
            MouseButton::Left
        )))
    );
}
