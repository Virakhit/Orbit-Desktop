//! Offline contract tests for held-input cleanup through the public input API.
//!
//! These tests use only `orbit_desktop::input` (plus `screen::Point` for
//! coordinates) and an in-memory `InputController`. They make no operating
//! system calls, inject no input, and do not show that any real Windows
//! backend releases physical mouse buttons or keys.
//!
//! REQUIREMENTS.md asks Orbit to release held mouse buttons and keys when a
//! job is stopped, cancelled, or unexpectedly changes focus; to stop sending
//! new input while that cleanup is unconfirmed; and to resume only after an
//! explicit caller decision and fresh checks. `InputCoordinator` exposes the
//! mock-observable part of that contract through `stop`, `cancel`,
//! `focus_lost`, `resume`, `held_inputs`, and `release_pending`.
//!
//! These tests exercise `InputCoordinator` in isolation; runtime/job
//! orchestration has separate owners and is not covered here. The input API
//! itself has no focus detector (a caller must invoke `focus_lost`), and it
//! cannot express a deliberate press-and-hold action, queue not-yet-started
//! actions for cancellation, or observe real OS key/button state. Those
//! uncovered cases are reported as gaps/test proposals instead of being
//! asserted as if the mock implemented them. A seeded hold below models a
//! backend that is still holding input; it is not evidence that the public
//! action vocabulary can create such a hold.

use orbit_desktop::input::{
    ActionProposal, HeldInput, InputAction, InputController, InputCoordinator, InputError,
    InputHaltReason, InputState, InputValidationError, KeyName, Modifier, MouseButton,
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

/// How the next `execute` call should fail. The fault is consumed by that call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExecuteFault {
    /// Fail before pressing anything.
    BeforePress,
    /// Press the first `usize` planned inputs, then fail.
    AfterPresses(usize),
    /// Press everything, release the first `usize` planned releases, then fail.
    AfterReleases(usize),
}

/// In-memory stand-in for an input backend.
///
/// It records calls and keeps its own mock `held` list. A failed `release_all`
/// leaves the mock holds in place, like a backend that could not release them.
/// `held` is private to the mock; the coordinator's `held_inputs` is only a
/// conservative record of inputs a failed action may have left down.
struct MockBackend {
    events: Vec<MockEvent>,
    held: Vec<HeldInput>,
    execute_fault: Option<ExecuteFault>,
    release_failures_remaining: usize,
}

impl MockBackend {
    fn new() -> Self {
        Self {
            events: Vec::new(),
            held: Vec::new(),
            execute_fault: None,
            release_failures_remaining: 0,
        }
    }

    /// Starts with holds that exist only in the mock backend, as input held
    /// before this coordinator observed it, or by a backend that drifted.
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

/// Presses and releases a successful action in the documented order.
fn press_plan(action: &InputAction) -> (Vec<HeldInput>, Vec<HeldInput>) {
    match action {
        InputAction::MovePointer { .. } | InputAction::TypeText { .. } => (Vec::new(), Vec::new()),
        InputAction::Click { button, .. } => {
            let input = HeldInput::MouseButton(*button);
            (vec![input.clone()], vec![input])
        }
        InputAction::PressKey { key, modifiers } => {
            let mut presses: Vec<HeldInput> =
                modifiers.iter().copied().map(HeldInput::Modifier).collect();
            presses.push(HeldInput::Key(key.clone()));
            let releases = presses.iter().rev().cloned().collect();
            (presses, releases)
        }
    }
}

impl InputController for MockBackend {
    type Error = MockError;

    fn execute(&mut self, action: &InputAction) -> Result<(), Self::Error> {
        self.events.push(MockEvent::Execute(action.clone()));
        let fault = self.execute_fault.take();
        let (presses, releases) = press_plan(action);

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
            Some(ExecuteFault::BeforePress) => Err(MockError::ExecuteFailed),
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
        if self.release_failures_remaining > 0 {
            self.release_failures_remaining -= 1;
            return Err(MockError::ReleaseFailed);
        }
        self.held.clear();
        Ok(())
    }
}

fn key(name: &str) -> KeyName {
    KeyName(name.to_owned())
}

fn press_key(name: &str, modifiers: &[Modifier]) -> InputAction {
    InputAction::PressKey {
        key: key(name),
        modifiers: modifiers.to_vec(),
    }
}

fn click(button: MouseButton, x: i32, y: i32) -> InputAction {
    InputAction::Click {
        at: Point { x, y },
        button,
    }
}

fn type_text(text: &str) -> InputAction {
    InputAction::TypeText {
        text: text.to_owned(),
    }
}

fn held_button(button: MouseButton) -> HeldInput {
    HeldInput::MouseButton(button)
}

fn held_modifier(modifier: Modifier) -> HeldInput {
    HeldInput::Modifier(modifier)
}

fn held_key(name: &str) -> HeldInput {
    HeldInput::Key(key(name))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Halt {
    Stop,
    Cancel,
    FocusLost,
}

impl Halt {
    fn reason(self) -> InputHaltReason {
        match self {
            Self::Stop => InputHaltReason::StopRequested,
            Self::Cancel => InputHaltReason::Cancelled,
            Self::FocusLost => InputHaltReason::FocusLost,
        }
    }

    fn invoke(
        self,
        coordinator: &mut InputCoordinator<MockBackend>,
    ) -> Result<(), InputError<MockError>> {
        match self {
            Self::Stop => coordinator.stop(),
            Self::Cancel => coordinator.cancel(),
            Self::FocusLost => coordinator.focus_lost(),
        }
    }
}

#[test]
fn stop_cancel_and_focus_loss_release_mixed_holds_and_block_new_actions() {
    let backend_holds = vec![
        held_button(MouseButton::Left),
        held_modifier(Modifier::Control),
        held_key("Space"),
    ];

    for halt in [Halt::Stop, Halt::Cancel, Halt::FocusLost] {
        let mut coordinator = InputCoordinator::new(MockBackend::holding(&backend_holds));
        assert!(coordinator.is_active());
        // The mock holds were never recorded by a failed action, so the
        // coordinator's conservative ledger is empty. Empty is not evidence
        // that the backend released anything.
        assert!(coordinator.held_inputs().is_empty());
        assert!(!coordinator.release_pending());
        assert_eq!(coordinator.controller().held, backend_holds);

        assert_eq!(
            halt.invoke(&mut coordinator),
            Ok(()),
            "{halt:?} should report a confirmed mock release"
        );
        assert_eq!(coordinator.state(), InputState::Halted(halt.reason()));
        assert!(!coordinator.is_active());
        assert!(!coordinator.release_pending());
        assert!(coordinator.held_inputs().is_empty());
        assert!(coordinator.controller().held.is_empty());
        assert_eq!(
            coordinator.controller().events,
            vec![MockEvent::ReleaseAll {
                held_before: backend_holds.clone(),
            }],
            "{halt:?} must call release_all immediately, even with an empty ledger"
        );

        let blocked = click(MouseButton::Left, 40, 50);
        let event_count = coordinator.controller().events.len();
        assert_eq!(
            coordinator.execute(&blocked),
            Err(InputError::Halted(halt.reason())),
            "{halt:?} must suppress later actions"
        );
        assert_eq!(coordinator.controller().events.len(), event_count);

        // Calling resume is the explicit caller decision. Only after it does
        // the coordinator accept another action.
        assert_eq!(coordinator.resume(), Ok(()));
        assert_eq!(coordinator.state(), InputState::Active);
        assert_eq!(coordinator.execute(&blocked), Ok(()));
        assert!(coordinator.controller().held.is_empty());
    }
}

#[test]
fn failed_proposal_click_with_failed_release_is_not_resent_and_stop_retry_clears_it() {
    let proposal = ActionProposal(click(MouseButton::Left, 120, 240));
    let button = held_button(MouseButton::Left);
    let mut backend = MockBackend::new();
    backend.execute_fault = Some(ExecuteFault::AfterPresses(1));
    backend.release_failures_remaining = 1;
    let mut coordinator = InputCoordinator::new(backend);

    assert_eq!(
        coordinator.execute_proposal(&proposal),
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
    // A failed click is recorded as possibly holding its button even though
    // the coordinator cannot know how far the backend got.
    assert_eq!(coordinator.held_inputs(), std::slice::from_ref(&button));
    assert_eq!(coordinator.controller().held, vec![button.clone()]);
    assert_eq!(
        coordinator.controller().events,
        vec![
            MockEvent::Execute(proposal.0.clone()),
            MockEvent::Press(button.clone()),
            MockEvent::ReleaseAll {
                held_before: vec![button.clone()],
            },
        ]
    );
    let after_failure = coordinator.controller().events.len();

    let blocked = type_text("must not run while release is pending");
    assert_eq!(
        coordinator.execute(&blocked),
        Err(InputError::Halted(InputHaltReason::ControllerFailed))
    );
    assert_eq!(coordinator.controller().events.len(), after_failure);
    assert_eq!(coordinator.controller().held, vec![button.clone()]);

    // A later stop retries release_all, succeeds, and clears both the ledger
    // and the mock hold. It must not replay the failed click.
    assert_eq!(coordinator.stop(), Ok(()));
    assert_eq!(
        coordinator.state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!coordinator.release_pending());
    assert!(coordinator.held_inputs().is_empty());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(
        coordinator.controller().events,
        vec![
            MockEvent::Execute(proposal.0.clone()),
            MockEvent::Press(button.clone()),
            MockEvent::ReleaseAll {
                held_before: vec![button.clone()],
            },
            MockEvent::ReleaseAll {
                held_before: vec![button],
            },
        ]
    );
    assert_eq!(
        coordinator
            .controller()
            .events
            .iter()
            .filter(|event| matches!(event, MockEvent::Execute(_)))
            .count(),
        1,
        "the failed proposal must be executed at most once"
    );

    assert_eq!(coordinator.resume(), Ok(()));
    assert_eq!(coordinator.execute(&blocked), Ok(()));
    assert_eq!(
        coordinator.controller().events.last(),
        Some(&MockEvent::Execute(blocked))
    );
}

#[test]
fn failed_click_with_immediate_release_success_still_halts_until_explicit_resume() {
    let action = click(MouseButton::Right, 7, 8);
    let button = held_button(MouseButton::Right);
    let mut backend = MockBackend::new();
    backend.execute_fault = Some(ExecuteFault::AfterReleases(0));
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
    // Blast radius is contained only for the mock: release_all succeeded.
    assert!(coordinator.held_inputs().is_empty());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(
        coordinator.controller().events,
        vec![
            MockEvent::Execute(action),
            MockEvent::Press(button.clone()),
            MockEvent::ReleaseAll {
                held_before: vec![button],
            },
        ]
    );
    let event_count = coordinator.controller().events.len();

    let blocked = click(MouseButton::Middle, 9, 10);
    assert_eq!(
        coordinator.execute(&blocked),
        Err(InputError::Halted(InputHaltReason::ControllerFailed))
    );
    assert_eq!(coordinator.controller().events.len(), event_count);
    assert!(coordinator.controller().held.is_empty());

    assert_eq!(coordinator.resume(), Ok(()));
    assert_eq!(coordinator.state(), InputState::Active);
    assert_eq!(coordinator.execute(&blocked), Ok(()));
    assert!(coordinator.controller().held.is_empty());
}

#[test]
fn failed_key_before_any_press_stays_possibly_held_until_release_retries_succeed() {
    let action = press_key("A", &[Modifier::Control]);
    let possible_holds = vec![held_modifier(Modifier::Control), held_key("A")];
    let mut backend = MockBackend::new();
    backend.execute_fault = Some(ExecuteFault::BeforePress);
    backend.release_failures_remaining = 2;
    let mut coordinator = InputCoordinator::new(backend);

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
    // The mock never pressed a key, but a failed execute is treated as
    // possibly partially applied. The ledger is conservative, not physical.
    assert_eq!(coordinator.held_inputs(), possible_holds.as_slice());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(
        coordinator.controller().events,
        vec![
            MockEvent::Execute(action),
            MockEvent::ReleaseAll {
                held_before: Vec::new(),
            },
        ]
    );

    let blocked = click(MouseButton::Left, 1, 2);
    assert_eq!(
        coordinator.execute(&blocked),
        Err(InputError::Halted(InputHaltReason::ControllerFailed))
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
    assert_eq!(coordinator.held_inputs(), possible_holds.as_slice());
    assert_eq!(coordinator.controller().events.len(), 3);
    assert_eq!(
        coordinator.controller().events.last(),
        Some(&MockEvent::ReleaseAll {
            held_before: Vec::new(),
        })
    );

    assert_eq!(coordinator.resume(), Ok(()));
    assert_eq!(coordinator.state(), InputState::Active);
    assert!(!coordinator.release_pending());
    assert!(coordinator.held_inputs().is_empty());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(coordinator.controller().events.len(), 4);
    assert_eq!(coordinator.execute(&blocked), Ok(()));
}

#[test]
fn failed_text_action_with_no_named_holds_still_requires_confirmed_release_before_resume() {
    let action = type_text("hello");
    let mut backend = MockBackend::new();
    backend.execute_fault = Some(ExecuteFault::AfterPresses(0));
    backend.release_failures_remaining = 2;
    let mut coordinator = InputCoordinator::new(backend);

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
    // TypeText names no held inputs, yet a failed text action still requires
    // a release attempt and cannot resume until one is confirmed.
    assert!(coordinator.held_inputs().is_empty());
    assert!(coordinator.release_pending());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(
        coordinator.controller().events,
        vec![
            MockEvent::Execute(action),
            MockEvent::ReleaseAll {
                held_before: Vec::new(),
            },
        ]
    );

    let blocked = InputAction::MovePointer {
        to: Point { x: 3, y: 4 },
    };
    let event_count = coordinator.controller().events.len();
    assert_eq!(
        coordinator.execute(&blocked),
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
    assert_eq!(coordinator.controller().events.len(), event_count + 1);

    assert_eq!(coordinator.resume(), Ok(()));
    assert_eq!(coordinator.state(), InputState::Active);
    assert!(!coordinator.release_pending());
    assert_eq!(coordinator.controller().events.len(), event_count + 2);
    assert_eq!(coordinator.execute(&blocked), Ok(()));
}

#[test]
fn invalid_actions_and_proposals_never_reach_controller_or_release_all() {
    let mut coordinator = InputCoordinator::new(MockBackend::new());
    let invalid_actions = [
        (press_key("", &[]), InputValidationError::EmptyKeyName),
        (
            press_key("Ctrl+A", &[]),
            InputValidationError::InvalidKeyName,
        ),
        (
            press_key("A", &[Modifier::Alt, Modifier::Alt]),
            InputValidationError::DuplicateModifier(Modifier::Alt),
        ),
        (type_text(""), InputValidationError::EmptyText),
        (
            type_text("bad\0text"),
            InputValidationError::ControlCharacterInText { character: '\0' },
        ),
    ];

    for (action, expected_error) in invalid_actions.iter() {
        assert_eq!(
            coordinator.execute(action),
            Err(InputError::Invalid(*expected_error)),
            "malformed action {action:?} must be rejected"
        );
        assert_eq!(coordinator.state(), InputState::Active);
        assert!(!coordinator.release_pending());
        assert!(coordinator.held_inputs().is_empty());
        assert!(coordinator.controller().events.is_empty());
        assert!(coordinator.controller().held.is_empty());
    }

    let invalid_proposal = ActionProposal(press_key("A", &[Modifier::Shift, Modifier::Shift]));
    assert_eq!(
        coordinator.execute_proposal(&invalid_proposal),
        Err(InputError::Invalid(
            InputValidationError::DuplicateModifier(Modifier::Shift)
        ))
    );
    assert!(coordinator.is_active());
    assert!(coordinator.controller().events.is_empty());
    assert!(coordinator.controller().held.is_empty());

    assert_eq!(coordinator.stop(), Ok(()));
    assert_eq!(
        coordinator.controller().events,
        vec![MockEvent::ReleaseAll {
            held_before: Vec::new(),
        }]
    );
    let event_count = coordinator.controller().events.len();

    // While halted, `execute` reports the halt before validation, so even a
    // malformed action or proposal cannot be sent or trigger any cleanup.
    assert_eq!(
        coordinator.execute(&press_key("", &[])),
        Err(InputError::Halted(InputHaltReason::StopRequested))
    );
    assert_eq!(
        coordinator.execute_proposal(&ActionProposal(press_key(
            "A",
            &[Modifier::Control, Modifier::Control],
        ))),
        Err(InputError::Halted(InputHaltReason::StopRequested))
    );
    assert_eq!(coordinator.controller().events.len(), event_count);
    assert_eq!(
        coordinator.state(),
        InputState::Halted(InputHaltReason::StopRequested)
    );
    assert!(!coordinator.release_pending());
}

#[test]
fn focus_loss_keeps_reason_and_pending_holds_across_failed_resume_retries() {
    let backend_holds = vec![held_button(MouseButton::Right), held_key("Space")];
    let mut backend = MockBackend::holding(&backend_holds);
    backend.release_failures_remaining = 2;
    let mut coordinator = InputCoordinator::new(backend);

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

    // Suppress typing into whatever window now has focus while release is
    // still unconfirmed.
    let blocked = type_text("must not be typed into the new window");
    assert_eq!(
        coordinator.execute(&blocked),
        Err(InputError::Halted(InputHaltReason::FocusLost))
    );
    assert_eq!(coordinator.controller().events.len(), 1);

    assert_eq!(
        coordinator.resume(),
        Err(InputError::Release(MockError::ReleaseFailed))
    );
    assert_eq!(
        coordinator.state(),
        InputState::Halted(InputHaltReason::FocusLost)
    );
    assert!(coordinator.release_pending());
    assert_eq!(coordinator.controller().held, backend_holds);
    assert_eq!(coordinator.controller().events.len(), 2);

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
                held_before: backend_holds.clone(),
            },
            MockEvent::ReleaseAll {
                held_before: backend_holds,
            },
        ]
    );

    assert_eq!(coordinator.execute(&blocked), Ok(()));
    assert_eq!(
        coordinator.controller().events.last(),
        Some(&MockEvent::Execute(blocked))
    );
}

#[test]
fn partial_release_failure_keeps_all_possible_holds_until_a_later_halt_succeeds() {
    let action = press_key("A", &[Modifier::Control, Modifier::Shift]);
    let control = held_modifier(Modifier::Control);
    let shift = held_modifier(Modifier::Shift);
    let main_key = held_key("A");
    let possible_holds = vec![control.clone(), shift.clone(), main_key.clone()];

    let mut backend = MockBackend::new();
    backend.execute_fault = Some(ExecuteFault::AfterReleases(2));
    backend.release_failures_remaining = 1;
    let mut coordinator = InputCoordinator::new(backend);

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
    // The mock released Shift and A before failing, but the coordinator still
    // records every input of the action until a release_all is confirmed.
    assert_eq!(coordinator.held_inputs(), possible_holds.as_slice());
    assert_eq!(coordinator.controller().held, vec![control.clone()]);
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
                held_before: vec![control.clone()],
            },
        ]
    );

    let blocked = type_text("stay halted");
    assert_eq!(
        coordinator.execute(&blocked),
        Err(InputError::Halted(InputHaltReason::ControllerFailed))
    );

    assert_eq!(coordinator.focus_lost(), Ok(()));
    assert_eq!(
        coordinator.state(),
        InputState::Halted(InputHaltReason::FocusLost)
    );
    assert!(!coordinator.release_pending());
    assert!(coordinator.held_inputs().is_empty());
    assert!(coordinator.controller().held.is_empty());
    assert_eq!(
        coordinator.controller().events.last(),
        Some(&MockEvent::ReleaseAll {
            held_before: vec![control],
        })
    );
    assert_eq!(
        coordinator
            .controller()
            .events
            .iter()
            .filter(|event| matches!(event, MockEvent::Execute(_)))
            .count(),
        1,
        "cleanup must not retry the failed action"
    );

    assert_eq!(coordinator.resume(), Ok(()));
    assert_eq!(coordinator.state(), InputState::Active);
    assert_eq!(coordinator.execute(&blocked), Ok(()));
}
