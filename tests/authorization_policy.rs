//! Negative integration tests for Orbit Desktop's authorization policy contract.
//!
//! These tests use only the public, in-memory `PermissionLedger` API and
//! synthetic values. They do not call the runtime, inject input, capture a
//! screen, contact a provider, or access credentials.
//!
//! The API currently has no wall-clock expiry/TTL and no partial-confirmation
//! token. Job closure (`end_job`) and explicit denial/revocation are tested
//! here as the lifecycle and withdrawal operations that actually exist.

use orbit_desktop::authorization::{
    ActionReview, AuthorizationError, PermissionLedger, PermissionPolicy, PolicyDecision,
    ScreenShareRequest,
};
use orbit_desktop::input::{
    validate_proposal, ActionProposal, InputAction, KeyName, Modifier, MouseButton,
    MAX_KEY_NAME_BYTES, MAX_TYPE_TEXT_BYTES,
};
use orbit_desktop::job::JobId;
use orbit_desktop::provider::{ModelId, ProviderId, ProviderSelection};
use orbit_desktop::screen::{CaptureTarget, DisplayId, Point, Rect, WindowId};

fn job(id: u64) -> JobId {
    JobId(id)
}

fn destination(provider: &str, model: &str) -> ProviderSelection {
    ProviderSelection {
        provider: ProviderId(provider.to_owned()),
        model: ModelId(model.to_owned()),
    }
}

fn click(x: i32, y: i32) -> ActionProposal {
    click_with(x, y, MouseButton::Left)
}

fn click_with(x: i32, y: i32, button: MouseButton) -> ActionProposal {
    ActionProposal(InputAction::Click {
        at: Point::new(x, y),
        button,
    })
}

fn move_pointer(x: i32, y: i32) -> ActionProposal {
    ActionProposal(InputAction::MovePointer {
        to: Point::new(x, y),
    })
}

fn press_key(key: &str, modifiers: Vec<Modifier>) -> ActionProposal {
    ActionProposal(InputAction::PressKey {
        key: KeyName(key.to_owned()),
        modifiers,
    })
}

fn type_text(text: &str) -> ActionProposal {
    ActionProposal(InputAction::TypeText {
        text: text.to_owned(),
    })
}

fn display(id: u64) -> CaptureTarget {
    CaptureTarget::Display(DisplayId(id))
}

fn window(id: u64) -> CaptureTarget {
    CaptureTarget::Window(WindowId(id))
}

fn region(display_id: u64, x: i32, y: i32, width: u32, height: u32) -> CaptureTarget {
    CaptureTarget::Region {
        display: DisplayId(display_id),
        bounds: Rect::new(x, y, width, height),
    }
}

fn action_review(job_id: u64, proposal: ActionProposal) -> ActionReview {
    ActionReview {
        job_id: job(job_id),
        proposal,
    }
}

fn share_request(
    job_id: u64,
    target: CaptureTarget,
    destination: ProviderSelection,
) -> ScreenShareRequest {
    ScreenShareRequest {
        job_id: job(job_id),
        target,
        destination,
    }
}

fn review_action(ledger: &mut PermissionLedger, review: &ActionReview) -> PolicyDecision {
    ledger
        .review_action(review)
        .expect("PermissionLedger::review_action is infallible")
}

fn review_screen(ledger: &mut PermissionLedger, request: &ScreenShareRequest) -> PolicyDecision {
    ledger
        .review_screen_share(request)
        .expect("PermissionLedger::review_screen_share is infallible")
}

#[test]
fn repeated_reviews_without_an_explicit_decision_never_allow() {
    let action = action_review(1, click(10, 20));
    let screen = share_request(1, display(1), destination("provider-a", "model-a"));

    let mut fresh = PermissionLedger::new();
    for _ in 0..3 {
        assert_eq!(
            review_action(&mut fresh, &action),
            PolicyDecision::NeedsConfirmation
        );
        assert_eq!(
            review_screen(&mut fresh, &screen),
            PolicyDecision::NeedsConfirmation
        );
    }

    let mut defaulted = PermissionLedger::default();
    assert_eq!(
        review_action(&mut defaulted, &action),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_screen(&mut defaulted, &screen),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn action_and_screen_permissions_do_not_cross_authorize() {
    let mut action_only = PermissionLedger::new();
    let proposal = click(5, 6);
    action_only.grant_action(job(1), proposal.clone()).unwrap();
    assert_eq!(
        review_action(&mut action_only, &action_review(1, proposal)),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut action_only,
            &share_request(1, display(1), destination("provider-a", "model-a"))
        ),
        PolicyDecision::NeedsConfirmation
    );

    let mut screen_only = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    screen_only
        .grant_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut screen_only,
            &share_request(1, display(1), destination_a)
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(&mut screen_only, &action_review(1, click(5, 6))),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn incomplete_or_malformed_actions_are_denied_and_never_grantable() {
    let allowed = click(7, 7);
    let mut ledger = PermissionLedger::new();
    ledger.grant_action(job(1), allowed.clone()).unwrap();

    let malformed = [
        ActionProposal(InputAction::PressKey {
            key: KeyName(String::new()),
            modifiers: vec![],
        }),
        ActionProposal(InputAction::PressKey {
            key: KeyName(" \t ".to_owned()),
            modifiers: vec![],
        }),
        ActionProposal(InputAction::PressKey {
            key: KeyName("A+B".to_owned()),
            modifiers: vec![Modifier::Alt],
        }),
        ActionProposal(InputAction::PressKey {
            key: KeyName("Enter".to_owned()),
            modifiers: vec![Modifier::Control, Modifier::Control],
        }),
        ActionProposal(InputAction::PressKey {
            key: KeyName("k".repeat(MAX_KEY_NAME_BYTES + 1)),
            modifiers: vec![],
        }),
        ActionProposal(InputAction::TypeText {
            text: String::new(),
        }),
        ActionProposal(InputAction::TypeText {
            text: "bad\0text".to_owned(),
        }),
        ActionProposal(InputAction::TypeText {
            text: "x".repeat(MAX_TYPE_TEXT_BYTES + 1),
        }),
    ];

    for proposal in malformed {
        assert!(
            validate_proposal(&proposal).is_err(),
            "fixture must be structurally incomplete: {proposal:?}"
        );
        let review = action_review(1, proposal.clone());
        assert_eq!(
            review_action(&mut ledger, &review),
            PolicyDecision::Deny
        );
        assert_eq!(
            ledger.grant_action(job(1), proposal.clone()),
            Err(AuthorizationError::IncompleteAction)
        );
        assert_eq!(
            ledger.deny_action(job(1), proposal.clone()),
            Err(AuthorizationError::IncompleteAction)
        );
        assert_eq!(
            ledger.revoke_action(job(1), proposal.clone()),
            Err(AuthorizationError::IncompleteAction)
        );
        assert_eq!(
            review_action(&mut ledger, &review),
            PolicyDecision::Deny
        );
    }

    // Failed attempts to record decisions leave unrelated explicit grants intact.
    assert_eq!(
        review_action(&mut ledger, &action_review(1, allowed)),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, click(8, 8))),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn incomplete_screen_scopes_are_denied_and_never_grantable() {
    let valid_destination = destination("provider-a", "model-a");
    let mut ledger = PermissionLedger::new();
    ledger
        .grant_screen_share(job(1), display(1), valid_destination.clone())
        .unwrap();

    let incomplete = [
        share_request(1, display(1), destination("", "model-a")),
        share_request(1, display(1), destination(" \t\n", "model-a")),
        share_request(1, display(1), destination("provider-a", "")),
        share_request(1, display(1), destination("provider-a", " \t")),
        share_request(
            1,
            region(1, 10, 10, 0, 10),
            valid_destination.clone(),
        ),
        share_request(
            1,
            region(1, 10, 10, 10, 0),
            valid_destination.clone(),
        ),
        share_request(
            1,
            region(1, 10, 10, 0, 0),
            valid_destination.clone(),
        ),
    ];

    for request in incomplete {
        assert_eq!(
            review_screen(&mut ledger, &request),
            PolicyDecision::Deny
        );
        assert_eq!(
            ledger.grant_screen_share(
                request.job_id,
                request.target,
                request.destination.clone()
            ),
            Err(AuthorizationError::IncompleteScreenShareScope)
        );
        assert_eq!(
            ledger.deny_screen_share(
                request.job_id,
                request.target,
                request.destination.clone()
            ),
            Err(AuthorizationError::IncompleteScreenShareScope)
        );
        assert_eq!(
            ledger.revoke_screen_share(
                request.job_id,
                request.target,
                request.destination.clone()
            ),
            Err(AuthorizationError::IncompleteScreenShareScope)
        );
        assert_eq!(
            review_screen(&mut ledger, &request),
            PolicyDecision::Deny
        );
    }

    // Failed attempts to record decisions leave the valid grant intact.
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), valid_destination.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(2), valid_destination)
        ),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn action_grant_matches_only_the_same_job_and_exact_proposal() {
    let mut ledger = PermissionLedger::new();
    let approved = click(10, 20);
    ledger.grant_action(job(1), approved.clone()).unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, approved.clone())),
        PolicyDecision::Allow
    );

    let mismatches = [
        action_review(2, approved.clone()),
        action_review(1, click(11, 20)),
        action_review(1, click(10, 21)),
        action_review(1, click_with(10, 20, MouseButton::Right)),
        action_review(1, move_pointer(10, 20)),
        action_review(1, press_key("Enter", vec![])),
        action_review(1, type_text("click")),
    ];
    for review in &mismatches {
        assert_eq!(
            review_action(&mut ledger, review),
            PolicyDecision::NeedsConfirmation,
            "unexpected reuse of an action grant for {review:?}"
        );
    }

    let typed = type_text("hello");
    ledger.grant_action(job(1), typed.clone()).unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, typed.clone())),
        PolicyDecision::Allow
    );
    for review in [
        action_review(1, type_text("hello!")),
        action_review(1, type_text("Hello")),
        action_review(2, typed),
    ] {
        assert_eq!(
            review_action(&mut ledger, &review),
            PolicyDecision::NeedsConfirmation,
            "unexpected reuse of a text grant for {review:?}"
        );
    }

    let shortcut = press_key("Enter", vec![Modifier::Control, Modifier::Shift]);
    ledger.grant_action(job(1), shortcut.clone()).unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, shortcut)),
        PolicyDecision::Allow
    );
    for proposal in [
        press_key("Enter", vec![Modifier::Shift, Modifier::Control]),
        press_key("Enter", vec![Modifier::Control]),
        press_key("Tab", vec![Modifier::Control, Modifier::Shift]),
    ] {
        assert_eq!(
            review_action(&mut ledger, &action_review(1, proposal.clone())),
            PolicyDecision::NeedsConfirmation,
            "unexpected reuse of a key grant for {proposal:?}"
        );
    }

    assert_eq!(
        review_action(&mut ledger, &action_review(1, click(10, 20))),
        PolicyDecision::Allow
    );
}

#[test]
fn screen_grant_matches_only_the_same_job_target_and_destination() {
    let mut ledger = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    ledger
        .grant_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::Allow
    );

    let mismatches = [
        share_request(2, display(1), destination_a.clone()),
        share_request(1, display(2), destination_a.clone()),
        share_request(1, window(1), destination_a.clone()),
        share_request(1, region(2, 0, 0, 10, 10), destination_a.clone()),
        share_request(
            1,
            display(1),
            destination("provider-b", "model-a"),
        ),
        share_request(
            1,
            display(1),
            destination("provider-a", "model-b"),
        ),
    ];
    for request in &mismatches {
        assert_eq!(
            review_screen(&mut ledger, request),
            PolicyDecision::NeedsConfirmation,
            "unexpected reuse of a screen grant for {request:?}"
        );
    }

    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a)
        ),
        PolicyDecision::Allow
    );
}

#[test]
fn approved_region_does_not_cover_expansions_or_other_scopes() {
    let mut ledger = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    let approved = region(1, 100, 100, 200, 150);
    ledger
        .grant_screen_share(job(1), approved, destination_a.clone())
        .unwrap();

    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, approved, destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(
                1,
                region(1, 150, 120, 150, 100),
                destination_a.clone()
            )
        ),
        PolicyDecision::Allow
    );

    // One pixel beyond any edge is an expansion, not reuse of the approval.
    for target in [
        region(1, 99, 100, 200, 150),
        region(1, 100, 99, 200, 150),
        region(1, 100, 100, 201, 150),
        region(1, 100, 100, 200, 151),
    ] {
        assert_eq!(
            review_screen(
                &mut ledger,
                &share_request(1, target, destination_a.clone())
            ),
            PolicyDecision::NeedsConfirmation,
            "expanded region {target:?} reused the approval"
        );
    }

    let other_scopes = [
        share_request(2, approved, destination_a.clone()),
        share_request(1, display(1), destination_a.clone()),
        share_request(1, window(1), destination_a.clone()),
        share_request(
            1,
            region(2, 100, 100, 200, 150),
            destination_a.clone(),
        ),
        share_request(
            1,
            approved,
            destination("provider-b", "model-a"),
        ),
    ];
    for request in &other_scopes {
        assert_eq!(
            review_screen(&mut ledger, request),
            PolicyDecision::NeedsConfirmation,
            "region approval leaked to {request:?}"
        );
    }

    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, approved, destination_a)
        ),
        PolicyDecision::Allow
    );
}

#[test]
fn approved_window_covers_only_that_exact_window() {
    let mut ledger = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    ledger
        .grant_screen_share(job(1), window(7), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, window(7), destination_a.clone())
        ),
        PolicyDecision::Allow
    );

    let mismatches = [
        share_request(1, window(8), destination_a.clone()),
        share_request(1, display(1), destination_a.clone()),
        share_request(1, region(1, 0, 0, 10, 10), destination_a.clone()),
        share_request(2, window(7), destination_a.clone()),
        share_request(
            1,
            window(7),
            destination("provider-a", "model-b"),
        ),
    ];
    for request in &mismatches {
        assert_eq!(
            review_screen(&mut ledger, request),
            PolicyDecision::NeedsConfirmation,
            "window approval leaked to {request:?}"
        );
    }

    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, window(7), destination_a)
        ),
        PolicyDecision::Allow
    );
}

#[test]
fn explicit_action_denial_blocks_only_its_exact_job_and_proposal() {
    let mut ledger = PermissionLedger::new();
    let proposal = click(3, 4);
    ledger.grant_action(job(1), proposal.clone()).unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal.clone())),
        PolicyDecision::Allow
    );

    ledger.deny_action(job(1), proposal.clone()).unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal.clone())),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal.clone())),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, click(3, 5))),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(2, proposal)),
        PolicyDecision::NeedsConfirmation
    );

    let refused_without_grant = type_text("not approved");
    ledger
        .deny_action(job(1), refused_without_grant.clone())
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review(1, refused_without_grant.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(2, refused_without_grant)),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn action_revocation_requires_a_new_grant_and_never_widens() {
    let mut ledger = PermissionLedger::new();
    let shortcut = press_key("Enter", vec![Modifier::Control]);
    ledger.grant_action(job(1), shortcut.clone()).unwrap();
    ledger.grant_action(job(2), shortcut.clone()).unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, shortcut.clone())),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(2, shortcut.clone())),
        PolicyDecision::Allow
    );

    ledger.revoke_action(job(1), shortcut.clone()).unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, shortcut.clone())),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, shortcut.clone())),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, click(1, 1))),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(2, shortcut.clone())),
        PolicyDecision::Allow
    );

    let revoked_without_grant = type_text("withdrawn");
    ledger
        .revoke_action(job(3), revoked_without_grant.clone())
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review(3, revoked_without_grant.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(2, revoked_without_grant)),
        PolicyDecision::NeedsConfirmation
    );

    ledger.grant_action(job(1), shortcut.clone()).unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, shortcut)),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, click(1, 1))),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn revoking_a_display_share_denies_contained_scopes_without_affecting_others() {
    let mut ledger = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    let destination_b = destination("provider-b", "model-b");
    ledger
        .grant_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    ledger
        .grant_screen_share(job(1), display(1), destination_b.clone())
        .unwrap();
    ledger
        .grant_screen_share(job(2), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 0, 0, 20, 20), destination_a.clone())
        ),
        PolicyDecision::Allow
    );

    ledger
        .revoke_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 0, 0, 20, 20), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(
                1,
                region(1, -1920, -1080, 1920, 1080),
                destination_a.clone()
            )
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, window(1), destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(2), destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );
    // Other jobs and other destinations retain their own decisions.
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_b.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(2, display(1), destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(3, display(1), destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );

    // A narrower grant is valid, but it must not restore the wider approval.
    let narrower = region(1, 0, 0, 100, 100);
    ledger
        .grant_screen_share(job(1), narrower, destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, narrower, destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 10, 10, 20, 20), destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 150, 0, 10, 10), destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, window(1), destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(2, display(1), destination_a.clone())
        ),
        PolicyDecision::Allow
    );
}

#[test]
fn revoking_a_subregion_drops_the_wider_grant_without_resurrecting_it() {
    let mut ledger = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    let outer = region(1, 0, 0, 300, 300);
    let patch = region(1, 100, 100, 50, 50);
    ledger
        .grant_screen_share(job(1), outer, destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, outer, destination_a.clone())
        ),
        PolicyDecision::Allow
    );

    ledger
        .revoke_screen_share(job(1), patch, destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, patch, destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 110, 110, 10, 10), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, outer, destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 0, 0, 50, 50), destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::NeedsConfirmation
    );

    ledger
        .grant_screen_share(job(1), patch, destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, patch, destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 125, 125, 10, 10), destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    for request in [
        share_request(1, outer, destination_a.clone()),
        share_request(1, region(1, 0, 0, 50, 50), destination_a.clone()),
        share_request(1, display(1), destination_a.clone()),
        share_request(1, window(7), destination_a.clone()),
    ] {
        assert_eq!(
            review_screen(&mut ledger, &request),
            PolicyDecision::NeedsConfirmation,
            "narrow re-grant restored a wider scope for {request:?}"
        );
    }
}

#[test]
fn revoking_a_screen_scope_drops_potentially_overlapping_grants() {
    let destination_a = destination("provider-a", "model-a");
    let patch = region(1, 100, 100, 50, 50);

    // Window geometry is unknown, so revoking a region must also drop a window grant.
    let mut region_ledger = PermissionLedger::new();
    region_ledger
        .grant_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    region_ledger
        .grant_screen_share(job(1), window(7), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut region_ledger,
            &share_request(1, region(1, 125, 125, 10, 10), destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut region_ledger,
            &share_request(1, window(7), destination_a.clone())
        ),
        PolicyDecision::Allow
    );

    region_ledger
        .revoke_screen_share(job(1), patch, destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut region_ledger,
            &share_request(1, patch, destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut region_ledger,
            &share_request(1, region(1, 110, 110, 10, 10), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    for request in [
        share_request(1, display(1), destination_a.clone()),
        share_request(1, window(7), destination_a.clone()),
        share_request(1, region(1, 0, 0, 50, 50), destination_a.clone()),
    ] {
        assert_eq!(
            review_screen(&mut region_ledger, &request),
            PolicyDecision::NeedsConfirmation,
            "an overlapping grant survived revocation for {request:?}"
        );
    }

    // Conversely, revoking a window drops grants that might overlap it.
    let mut window_ledger = PermissionLedger::new();
    for target in [
        display(1),
        window(7),
        region(1, 0, 0, 30, 30),
        window(8),
    ] {
        window_ledger
            .grant_screen_share(job(1), target, destination_a.clone())
            .unwrap();
    }
    window_ledger
        .revoke_screen_share(job(1), window(7), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut window_ledger,
            &share_request(1, window(7), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    for request in [
        share_request(1, window(8), destination_a.clone()),
        share_request(1, display(1), destination_a.clone()),
        share_request(1, region(1, 0, 0, 30, 30), destination_a.clone()),
    ] {
        assert_eq!(
            review_screen(&mut window_ledger, &request),
            PolicyDecision::NeedsConfirmation,
            "a potentially overlapping grant survived window revocation for {request:?}"
        );
    }
}

#[test]
fn explicit_screen_denial_is_scoped_and_drops_overlapping_grants() {
    let mut ledger = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    let refused = region(1, 100, 100, 50, 50);
    ledger
        .grant_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, refused, destination_a.clone())
        ),
        PolicyDecision::Allow
    );

    ledger
        .deny_screen_share(job(1), refused, destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, refused, destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 110, 110, 10, 10), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    for request in [
        share_request(1, display(1), destination_a.clone()),
        share_request(1, window(7), destination_a.clone()),
        share_request(1, region(1, 0, 0, 50, 50), destination_a.clone()),
        share_request(2, refused, destination_a.clone()),
        share_request(
            1,
            refused,
            destination("provider-b", "model-a"),
        ),
    ] {
        assert_eq!(
            review_screen(&mut ledger, &request),
            PolicyDecision::NeedsConfirmation,
            "screen denial leaked outside its scope for {request:?}"
        );
    }
}

#[test]
fn ended_job_denies_all_later_reviews_and_rejects_new_decisions() {
    let mut ledger = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    let proposal = click(4, 5);
    ledger.grant_action(job(1), proposal.clone()).unwrap();
    ledger.grant_action(job(2), proposal.clone()).unwrap();
    ledger
        .grant_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    ledger
        .grant_screen_share(job(2), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal.clone())),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::Allow
    );

    ledger.end_job(job(1));
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal.clone())),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, type_text("after end"))),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, region(1, 0, 0, 20, 20), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, window(7), destination_a.clone())
        ),
        PolicyDecision::Deny
    );

    assert_eq!(
        ledger.grant_action(job(1), click(9, 9)),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        ledger.deny_action(job(1), proposal.clone()),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        ledger.revoke_action(job(1), proposal.clone()),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        ledger.grant_screen_share(job(1), display(1), destination_a.clone()),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        ledger.deny_screen_share(job(1), display(1), destination_a.clone()),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        ledger.revoke_screen_share(job(1), display(1), destination_a.clone()),
        Err(AuthorizationError::JobEnded)
    );

    // Ending is idempotent and stays closed to both reviews and decisions.
    ledger.end_job(job(1));
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal.clone())),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        ledger.grant_action(job(1), proposal.clone()),
        Err(AuthorizationError::JobEnded)
    );

    // Ending one job does not revoke another job's explicit decisions.
    assert_eq!(
        review_action(&mut ledger, &action_review(2, proposal.clone())),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(2, display(1), destination_a.clone())
        ),
        PolicyDecision::Allow
    );

    // A job with no grants also becomes permanently denied when it ends.
    ledger.end_job(job(3));
    assert_eq!(
        review_action(&mut ledger, &action_review(3, proposal)),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(
            &mut ledger,
            &share_request(3, display(1), destination_a.clone())
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        ledger.grant_screen_share(job(3), display(1), destination_a),
        Err(AuthorizationError::JobEnded)
    );
}
