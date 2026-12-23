//! Negative integration tests for Orbit Desktop's authorization policy contract.
//!
//! These tests use only the public, in-memory `PermissionLedger` API and
//! synthetic values. They do not call the runtime, inject input, capture a
//! screen, contact a provider, or access credentials.
//!
//! The API currently has no wall-clock expiry/TTL and no partial-confirmation
//! token. Job closure (`end_job`) and explicit denial/revocation are tested
//! here as the lifecycle and withdrawal operations that actually exist.
//!
//! The purpose-bound screen-sharing tests use the additive
//! `ScreenShareConsentRequest` API. Per REQUIREMENTS.md, continuous images
//! within the same job, area, and destination may reuse the original
//! permission, so screen-share consent is reusable rather than a one-time
//! token. No one-time screen-share approval is part of that contract.

use orbit_desktop::authorization::{
    ActionReview, ActionTargetScope, AuthorizationError, PermissionLedger, PermissionPolicy,
    PolicyDecision, ScreenShareConsentError, ScreenShareConsentRequest, ScreenSharePurpose,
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
        target: Some(scope()),
    }
}

fn scope() -> ActionTargetScope {
    scope_with(7, 3, 1, 1)
}

fn scope_with(
    window_id: u64,
    display_id: u64,
    topology_revision: u64,
    target_revision: u64,
) -> ActionTargetScope {
    ActionTargetScope {
        window: WindowId(window_id),
        display: DisplayId(display_id),
        topology_revision,
        target_revision,
    }
}

fn action_review_with_scope(
    job_id: u64,
    proposal: ActionProposal,
    target: Option<ActionTargetScope>,
) -> ActionReview {
    ActionReview {
        job_id: job(job_id),
        proposal,
        target,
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

fn purpose(value: &str) -> ScreenSharePurpose {
    ScreenSharePurpose(value.to_owned())
}

fn consent_request(
    job_id: u64,
    purpose_text: &str,
    target: CaptureTarget,
    destination: ProviderSelection,
) -> ScreenShareConsentRequest {
    ScreenShareConsentRequest {
        job_id: job(job_id),
        purpose: purpose(purpose_text),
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
    action_only
        .grant_action(job(1), proposal.clone(), scope())
        .unwrap();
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
    ledger
        .grant_action(job(1), allowed.clone(), scope())
        .unwrap();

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
            ledger.grant_action(job(1), proposal.clone(), scope()),
            Err(AuthorizationError::IncompleteAction)
        );
        assert_eq!(
            ledger.deny_action(job(1), proposal.clone(), scope()),
            Err(AuthorizationError::IncompleteAction)
        );
        assert_eq!(
            ledger.revoke_action(job(1), proposal.clone(), scope()),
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
    ledger
        .grant_action(job(1), approved.clone(), scope())
        .unwrap();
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
    ledger
        .grant_action(job(1), typed.clone(), scope())
        .unwrap();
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
    ledger
        .grant_action(job(1), shortcut.clone(), scope())
        .unwrap();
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
    ledger
        .grant_action(job(1), proposal.clone(), scope())
        .unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal.clone())),
        PolicyDecision::Allow
    );

    ledger
        .deny_action(job(1), proposal.clone(), scope())
        .unwrap();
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
        .deny_action(job(1), refused_without_grant.clone(), scope())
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
    ledger
        .grant_action(job(1), shortcut.clone(), scope())
        .unwrap();
    ledger
        .grant_action(job(2), shortcut.clone(), scope())
        .unwrap();
    assert_eq!(
        review_action(&mut ledger, &action_review(1, shortcut.clone())),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(2, shortcut.clone())),
        PolicyDecision::Allow
    );

    ledger
        .revoke_action(job(1), shortcut.clone(), scope())
        .unwrap();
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
        .revoke_action(job(3), revoked_without_grant.clone(), scope())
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

    ledger
        .grant_action(job(1), shortcut.clone(), scope())
        .unwrap();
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
    ledger
        .grant_action(job(1), proposal.clone(), scope())
        .unwrap();
    ledger
        .grant_action(job(2), proposal.clone(), scope())
        .unwrap();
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
        ledger.grant_action(job(1), click(9, 9), scope()),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        ledger.deny_action(job(1), proposal.clone(), scope()),
        Err(AuthorizationError::JobEnded)
    );
    assert_eq!(
        ledger.revoke_action(job(1), proposal.clone(), scope()),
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
        ledger.grant_action(job(1), proposal.clone(), scope()),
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

#[test]
fn purpose_bound_screen_share_requires_the_same_job_purpose_target_and_destination() {
    let mut ledger = PermissionLedger::new();
    let destination_a = destination("provider-a", "model-a");
    let approved_purpose = "read the display calibration from Settings to answer the user";
    let approved = consent_request(1, approved_purpose, display(1), destination_a.clone());

    assert_eq!(
        ledger.review_screen_share_consent(&approved),
        PolicyDecision::NeedsConfirmation
    );
    ledger.grant_screen_share_consent(&approved).unwrap();
    assert_eq!(
        ledger.review_screen_share_consent(&approved),
        PolicyDecision::Allow
    );
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            approved_purpose,
            region(1, 10, 20, 100, 50),
            destination_a.clone()
        )),
        PolicyDecision::Allow,
        "an approved display must cover regions on that display"
    );

    let mismatches = [
        consent_request(2, approved_purpose, display(1), destination_a.clone()),
        consent_request(
            1,
            "type the display calibration into another app",
            display(1),
            destination_a.clone(),
        ),
        // Purpose text is compared verbatim: whitespace and case are significant.
        consent_request(
            1,
            " read the display calibration from Settings to answer the user",
            display(1),
            destination_a.clone(),
        ),
        consent_request(
            1,
            "Read the display calibration from Settings to answer the user",
            display(1),
            destination_a.clone(),
        ),
        consent_request(1, approved_purpose, display(2), destination_a.clone()),
        consent_request(1, approved_purpose, window(1), destination_a.clone()),
        consent_request(
            1,
            approved_purpose,
            region(2, 10, 20, 100, 50),
            destination_a.clone(),
        ),
        consent_request(
            1,
            approved_purpose,
            display(1),
            destination("provider-b", "model-a"),
        ),
        consent_request(
            1,
            approved_purpose,
            display(1),
            destination("provider-a", "model-b"),
        ),
    ];
    for request in &mismatches {
        assert_eq!(
            ledger.review_screen_share_consent(request),
            PolicyDecision::NeedsConfirmation,
            "a purpose-bound grant was reused for {request:?}"
        );
    }

    // Rejecting all those mismatches leaves the exact consent intact.
    assert_eq!(
        ledger.review_screen_share_consent(&approved),
        PolicyDecision::Allow
    );
}

#[test]
fn purpose_bound_screen_share_coverage_is_bounded_by_the_approved_area() {
    let destination_a = destination("provider-a", "model-a");
    let purpose_text = "summarize the visible error dialog";

    let mut display_ledger = PermissionLedger::new();
    let display_approval = consent_request(1, purpose_text, display(1), destination_a.clone());
    display_ledger
        .grant_screen_share_consent(&display_approval)
        .unwrap();
    for target in [
        display(1),
        region(1, 10, 20, 100, 50),
        region(1, -1920, -1080, 1920, 1080),
    ] {
        assert_eq!(
            display_ledger.review_screen_share_consent(&consent_request(
                1,
                purpose_text,
                target,
                destination_a.clone()
            )),
            PolicyDecision::Allow,
            "approved display should cover {target:?}"
        );
    }
    for target in [display(2), region(2, 10, 20, 100, 50), window(1), window(7)] {
        assert_eq!(
            display_ledger.review_screen_share_consent(&consent_request(
                1,
                purpose_text,
                target,
                destination_a.clone()
            )),
            PolicyDecision::NeedsConfirmation,
            "approved display must not cover {target:?}"
        );
    }

    let mut region_ledger = PermissionLedger::new();
    let approved = region(1, 100, 100, 200, 150);
    let region_approval = consent_request(1, purpose_text, approved, destination_a.clone());
    region_ledger
        .grant_screen_share_consent(&region_approval)
        .unwrap();
    for target in [approved, region(1, 150, 120, 150, 100)] {
        assert_eq!(
            region_ledger.review_screen_share_consent(&consent_request(
                1,
                purpose_text,
                target,
                destination_a.clone()
            )),
            PolicyDecision::Allow,
            "approved region should cover {target:?}"
        );
    }
    for target in [
        region(1, 99, 100, 200, 150),
        region(1, 100, 100, 201, 150),
        region(1, 100, 100, 200, 151),
        region(2, 100, 100, 200, 150),
        display(1),
        window(1),
    ] {
        assert_eq!(
            region_ledger.review_screen_share_consent(&consent_request(
                1,
                purpose_text,
                target,
                destination_a.clone()
            )),
            PolicyDecision::NeedsConfirmation,
            "approved region must not cover {target:?}"
        );
    }

    let mut window_ledger = PermissionLedger::new();
    let window_approval = consent_request(1, purpose_text, window(7), destination_a.clone());
    window_ledger
        .grant_screen_share_consent(&window_approval)
        .unwrap();
    assert_eq!(
        window_ledger.review_screen_share_consent(&window_approval),
        PolicyDecision::Allow
    );
    for target in [window(8), display(1), region(1, 0, 0, 10, 10)] {
        assert_eq!(
            window_ledger.review_screen_share_consent(&consent_request(
                1,
                purpose_text,
                target,
                destination_a.clone()
            )),
            PolicyDecision::NeedsConfirmation,
            "approved window must not cover {target:?}"
        );
    }
}

#[test]
fn purpose_bound_screen_share_denies_and_rejects_incomplete_purpose_or_scope() {
    let destination_a = destination("provider-a", "model-a");
    let purpose_text = "read the error message in the test app";
    let valid = consent_request(1, purpose_text, display(1), destination_a.clone());
    let mut ledger = PermissionLedger::new();
    ledger.grant_screen_share_consent(&valid).unwrap();

    for blank in ["", " ", "\t\n", "\u{2003}"] {
        let mut request = valid.clone();
        request.purpose = purpose(blank);
        assert_eq!(
            ledger.review_screen_share_consent(&request),
            PolicyDecision::Deny,
            "blank purpose {blank:?} was not denied"
        );
        assert_eq!(
            ledger.grant_screen_share_consent(&request),
            Err(ScreenShareConsentError::IncompletePurpose)
        );
        assert_eq!(
            ledger.deny_screen_share_consent(&request),
            Err(ScreenShareConsentError::IncompletePurpose)
        );
        assert_eq!(
            ledger.revoke_screen_share_consent(&request),
            Err(ScreenShareConsentError::IncompletePurpose)
        );
    }

    let invalid_scopes = [
        consent_request(1, purpose_text, display(1), destination("", "model-a")),
        consent_request(1, purpose_text, display(1), destination(" \t\n", "model-a")),
        consent_request(1, purpose_text, display(1), destination("provider-a", "")),
        consent_request(
            1,
            purpose_text,
            display(1),
            destination("provider-a", " \t"),
        ),
        consent_request(
            1,
            purpose_text,
            region(1, 10, 10, 0, 10),
            destination_a.clone(),
        ),
        consent_request(
            1,
            purpose_text,
            region(1, 10, 10, 10, 0),
            destination_a.clone(),
        ),
        consent_request(
            1,
            purpose_text,
            region(1, 10, 10, 0, 0),
            destination_a.clone(),
        ),
    ];
    for request in &invalid_scopes {
        assert_eq!(
            ledger.review_screen_share_consent(request),
            PolicyDecision::Deny,
            "incomplete scope {request:?} was not denied"
        );
        assert_eq!(
            ledger.grant_screen_share_consent(request),
            Err(ScreenShareConsentError::IncompleteScope)
        );
        assert_eq!(
            ledger.deny_screen_share_consent(request),
            Err(ScreenShareConsentError::IncompleteScope)
        );
        assert_eq!(
            ledger.revoke_screen_share_consent(request),
            Err(ScreenShareConsentError::IncompleteScope)
        );
    }

    // Failed decision attempts leave the valid grant and unrelated scopes intact.
    assert_eq!(
        ledger.review_screen_share_consent(&valid),
        PolicyDecision::Allow
    );
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            "another purpose",
            display(1),
            destination_a,
        )),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn purpose_bound_denial_is_scoped_to_job_purpose_destination_and_area() {
    let destination_a = destination("provider-a", "model-a");
    let destination_b = destination("provider-b", "model-b");
    let first_purpose = "check the settings page layout";
    let second_purpose = "confirm which test prompt is visible";

    let mut ledger = PermissionLedger::new();
    let approved = consent_request(1, first_purpose, display(1), destination_a.clone());
    let other_purpose = consent_request(1, second_purpose, display(1), destination_a.clone());
    let other_destination = consent_request(1, first_purpose, display(1), destination_b);
    let other_job = consent_request(2, first_purpose, display(1), destination_a.clone());
    for request in [&approved, &other_purpose, &other_destination, &other_job] {
        ledger.grant_screen_share_consent(request).unwrap();
    }

    ledger.deny_screen_share_consent(&approved).unwrap();
    assert_eq!(
        ledger.review_screen_share_consent(&approved),
        PolicyDecision::Deny
    );
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            first_purpose,
            region(1, 10, 10, 20, 20),
            destination_a.clone()
        )),
        PolicyDecision::Deny
    );
    // Window containment is unknown: a display refusal neither covers nor is
    // covered by a window request.
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            first_purpose,
            window(7),
            destination_a.clone()
        )),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            first_purpose,
            display(2),
            destination_a.clone()
        )),
        PolicyDecision::NeedsConfirmation
    );
    for unaffected in [&other_purpose, &other_destination, &other_job] {
        assert_eq!(
            ledger.review_screen_share_consent(unaffected),
            PolicyDecision::Allow,
            "denial leaked to {unaffected:?}"
        );
    }

    // An explicit new approval for a contained area replaces the overlapping
    // refusal, but it does not restore the dropped approval of the full display.
    let patch = consent_request(
        1,
        first_purpose,
        region(1, 0, 0, 50, 50),
        destination_a.clone(),
    );
    ledger.grant_screen_share_consent(&patch).unwrap();
    assert_eq!(
        ledger.review_screen_share_consent(&patch),
        PolicyDecision::Allow
    );
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            first_purpose,
            region(1, 10, 10, 10, 10),
            destination_a.clone()
        )),
        PolicyDecision::Allow
    );
    for not_restored in [
        approved,
        consent_request(1, first_purpose, region(1, 100, 100, 10, 10), destination_a),
    ] {
        assert_eq!(
            ledger.review_screen_share_consent(&not_restored),
            PolicyDecision::NeedsConfirmation,
            "a revoked wider scope was reused for {not_restored:?}"
        );
    }
    assert_eq!(
        ledger.review_screen_share_consent(&other_purpose),
        PolicyDecision::Allow
    );
}

#[test]
fn purpose_bound_revocation_drops_only_overlapping_grants_for_that_consent() {
    let destination_a = destination("provider-a", "model-a");
    let destination_b = destination("provider-b", "model-b");
    let purpose_text = "read the timestamp from the log window";
    let other_purpose_text = "check whether the save button is enabled";
    let outer = region(1, 0, 0, 300, 300);
    let patch = region(1, 100, 100, 50, 50);

    let mut ledger = PermissionLedger::new();
    let active = consent_request(1, purpose_text, outer, destination_a.clone());
    let other_purpose = consent_request(1, other_purpose_text, outer, destination_a.clone());
    let other_destination = consent_request(1, purpose_text, outer, destination_b);
    let other_job = consent_request(2, purpose_text, outer, destination_a.clone());
    for request in [&active, &other_purpose, &other_destination, &other_job] {
        ledger.grant_screen_share_consent(request).unwrap();
    }

    let withdrawn = consent_request(1, purpose_text, patch, destination_a.clone());
    ledger.revoke_screen_share_consent(&withdrawn).unwrap();

    for denied in [
        withdrawn.clone(),
        consent_request(
            1,
            purpose_text,
            region(1, 110, 110, 10, 10),
            destination_a.clone(),
        ),
    ] {
        assert_eq!(
            ledger.review_screen_share_consent(&denied),
            PolicyDecision::Deny,
            "withdrawn scope was not denied: {denied:?}"
        );
    }
    for outside in [
        active.clone(),
        consent_request(1, purpose_text, display(1), destination_a.clone()),
        consent_request(
            1,
            purpose_text,
            region(1, 0, 0, 50, 50),
            destination_a.clone(),
        ),
        consent_request(1, purpose_text, window(7), destination_a.clone()),
    ] {
        assert_eq!(
            ledger.review_screen_share_consent(&outside),
            PolicyDecision::NeedsConfirmation,
            "withdrawing a patch left or created permission for {outside:?}"
        );
    }
    for unaffected in [&other_purpose, &other_destination, &other_job] {
        assert_eq!(
            ledger.review_screen_share_consent(unaffected),
            PolicyDecision::Allow,
            "revocation leaked to {unaffected:?}"
        );
    }

    // Re-approving only the revoked patch cannot reactivate the old wider grant.
    ledger.grant_screen_share_consent(&withdrawn).unwrap();
    assert_eq!(
        ledger.review_screen_share_consent(&withdrawn),
        PolicyDecision::Allow
    );
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            purpose_text,
            region(1, 125, 125, 10, 10),
            destination_a.clone()
        )),
        PolicyDecision::Allow
    );
    for still_unapproved in [
        active,
        consent_request(1, purpose_text, display(1), destination_a.clone()),
        consent_request(1, purpose_text, window(7), destination_a.clone()),
    ] {
        assert_eq!(
            ledger.review_screen_share_consent(&still_unapproved),
            PolicyDecision::NeedsConfirmation,
            "old approval resurrected for {still_unapproved:?}"
        );
    }
    assert_eq!(
        ledger.review_screen_share_consent(&other_purpose),
        PolicyDecision::Allow
    );
}

#[test]
fn purpose_bound_screen_share_consent_is_reusable_for_continuous_frames_within_scope() {
    // REQUIREMENTS.md allows continuous images within the same scope to reuse
    // the original permission. Screen-share consent is therefore not a
    // one-time token and must remain usable for later frames until withdrawn.
    let destination_a = destination("provider-a", "model-a");
    let purpose_text = "follow the progress bar on the test page";
    let mut ledger = PermissionLedger::new();
    let approved = consent_request(1, purpose_text, display(1), destination_a.clone());
    ledger.grant_screen_share_consent(&approved).unwrap();

    for frame in 0..5 {
        assert_eq!(
            ledger.review_screen_share_consent(&approved),
            PolicyDecision::Allow,
            "continuous frame {frame} lost its reusable approval"
        );
        assert_eq!(
            ledger.review_screen_share_consent(&consent_request(
                1,
                purpose_text,
                region(1, 0, 0, 40, 40),
                destination_a.clone()
            )),
            PolicyDecision::Allow,
            "continuous frame {frame} lost its contained-region approval"
        );
    }

    // Reuse is still limited to the exact disclosed purpose.
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            "follow the progress bar on the test page ",
            display(1),
            destination_a,
        )),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn ending_a_job_closes_purpose_bound_consents_without_affecting_other_jobs() {
    let destination_a = destination("provider-a", "model-a");
    let purpose_text = "read the error message in the test app";
    let other_purpose_text = "check the status message in the test app";
    let mut ledger = PermissionLedger::new();
    for job_id in [1, 2] {
        ledger
            .grant_screen_share_consent(&consent_request(
                job_id,
                purpose_text,
                display(1),
                destination_a.clone(),
            ))
            .unwrap();
    }
    ledger
        .grant_screen_share_consent(&consent_request(
            1,
            other_purpose_text,
            display(1),
            destination_a.clone(),
        ))
        .unwrap();

    ledger.end_job(job(1));
    for request in [
        consent_request(1, purpose_text, display(1), destination_a.clone()),
        consent_request(1, other_purpose_text, display(1), destination_a.clone()),
        consent_request(
            1,
            purpose_text,
            region(1, 0, 0, 20, 20),
            destination_a.clone(),
        ),
        consent_request(
            1,
            "a purpose that was never granted",
            display(1),
            destination_a.clone(),
        ),
    ] {
        assert_eq!(
            ledger.review_screen_share_consent(&request),
            PolicyDecision::Deny,
            "an ended job did not deny {request:?}"
        );
    }
    assert_eq!(
        ledger.grant_screen_share_consent(&consent_request(
            1,
            purpose_text,
            display(1),
            destination_a.clone()
        )),
        Err(ScreenShareConsentError::JobEnded)
    );
    assert_eq!(
        ledger.deny_screen_share_consent(&consent_request(
            1,
            purpose_text,
            display(1),
            destination_a.clone()
        )),
        Err(ScreenShareConsentError::JobEnded)
    );
    assert_eq!(
        ledger.revoke_screen_share_consent(&consent_request(
            1,
            other_purpose_text,
            display(1),
            destination_a.clone()
        )),
        Err(ScreenShareConsentError::JobEnded)
    );

    // Ending is idempotent and does not touch another job's purpose-bound consent.
    ledger.end_job(job(1));
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            2,
            purpose_text,
            display(1),
            destination_a.clone()
        )),
        PolicyDecision::Allow
    );
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            2,
            other_purpose_text,
            display(1),
            destination_a.clone()
        )),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            1,
            purpose_text,
            display(1),
            destination_a.clone()
        )),
        PolicyDecision::Deny
    );

    // A job with no consent decisions is closed to review and new decisions too.
    ledger.end_job(job(3));
    assert_eq!(
        ledger.review_screen_share_consent(&consent_request(
            3,
            purpose_text,
            display(1),
            destination_a.clone()
        )),
        PolicyDecision::Deny
    );
    assert_eq!(
        ledger.grant_screen_share_consent(&consent_request(
            3,
            purpose_text,
            display(1),
            destination_a
        )),
        Err(ScreenShareConsentError::JobEnded)
    );
}

#[test]
fn purpose_unaware_and_purpose_bound_screen_approvals_do_not_cross_authorize() {
    let destination_a = destination("provider-a", "model-a");
    let purpose_text = "read the status message in the test app";
    let purpose_request = consent_request(1, purpose_text, display(1), destination_a.clone());

    let mut legacy_grant = PermissionLedger::new();
    legacy_grant
        .grant_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        review_screen(
            &mut legacy_grant,
            &share_request(1, display(1), destination_a.clone())
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        legacy_grant.review_screen_share_consent(&purpose_request),
        PolicyDecision::NeedsConfirmation,
        "a purpose-unaware approval must not satisfy purpose-bound review"
    );

    let mut purpose_grant = PermissionLedger::new();
    purpose_grant
        .grant_screen_share_consent(&purpose_request)
        .unwrap();
    assert_eq!(
        purpose_grant.review_screen_share_consent(&purpose_request),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(
            &mut purpose_grant,
            &share_request(1, display(1), destination_a)
        ),
        PolicyDecision::NeedsConfirmation,
        "a purpose-bound approval must not satisfy purpose-unaware review"
    );
}

#[test]
fn screen_share_revocation_and_reapproval_are_conservative_across_both_apis() {
    let destination_a = destination("provider-a", "model-a");
    let purpose_text = "read the status message in the test app";
    let purpose_request = consent_request(1, purpose_text, display(1), destination_a.clone());
    let legacy_request = share_request(1, display(1), destination_a.clone());

    // A purpose-unaware revocation withdraws the overlapping purpose-bound
    // grant and its refusal block denies the purpose-bound review as well.
    let mut legacy_withdrawal = PermissionLedger::new();
    legacy_withdrawal
        .grant_screen_share_consent(&purpose_request)
        .unwrap();
    legacy_withdrawal
        .revoke_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        legacy_withdrawal.review_screen_share_consent(&purpose_request),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(&mut legacy_withdrawal, &legacy_request),
        PolicyDecision::Deny
    );

    // A purpose-bound revocation withdraws a purpose-unaware grant for the
    // same job and destination, and its block also denies legacy review.
    let mut purpose_withdrawal = PermissionLedger::new();
    purpose_withdrawal
        .grant_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    purpose_withdrawal
        .grant_screen_share_consent(&purpose_request)
        .unwrap();
    purpose_withdrawal
        .revoke_screen_share_consent(&purpose_request)
        .unwrap();
    assert_eq!(
        purpose_withdrawal.review_screen_share_consent(&purpose_request),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_screen(&mut purpose_withdrawal, &legacy_request),
        PolicyDecision::Deny
    );

    // A new explicit purpose-bound approval clears the overlapping legacy
    // refusal block, but does not create a legacy approval.
    let mut purpose_reapproval = PermissionLedger::new();
    purpose_reapproval
        .deny_screen_share(job(1), display(1), destination_a.clone())
        .unwrap();
    assert_eq!(
        purpose_reapproval.review_screen_share_consent(&purpose_request),
        PolicyDecision::Deny
    );
    purpose_reapproval
        .grant_screen_share_consent(&purpose_request)
        .unwrap();
    assert_eq!(
        purpose_reapproval.review_screen_share_consent(&purpose_request),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_screen(&mut purpose_reapproval, &legacy_request),
        PolicyDecision::NeedsConfirmation
    );

    // Conversely, a new explicit legacy approval clears overlapping
    // purpose-bound refusal blocks, but does not create purpose-bound approval.
    let mut legacy_reapproval = PermissionLedger::new();
    legacy_reapproval
        .grant_screen_share_consent(&purpose_request)
        .unwrap();
    legacy_reapproval
        .revoke_screen_share_consent(&purpose_request)
        .unwrap();
    legacy_reapproval
        .grant_screen_share(job(1), display(1), destination_a)
        .unwrap();
    assert_eq!(
        review_screen(&mut legacy_reapproval, &legacy_request),
        PolicyDecision::Allow
    );
    assert_eq!(
        legacy_reapproval.review_screen_share_consent(&purpose_request),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn action_grant_is_bound_to_the_exact_target_scope_and_never_a_different_target() {
    let mut ledger = PermissionLedger::new();
    let proposal = click(10, 20);
    let target_a = scope_with(11, 3, 1, 1);
    let target_b = scope_with(22, 3, 1, 1);

    ledger
        .grant_action(job(1), proposal.clone(), target_a)
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_a))
        ),
        PolicyDecision::Allow
    );

    for changed in [
        target_b,
        scope_with(11, 4, 1, 1),
        scope_with(11, 3, 2, 1),
        scope_with(11, 3, 1, 2),
    ] {
        assert_eq!(
            review_action(
                &mut ledger,
                &action_review_with_scope(1, proposal.clone(), Some(changed))
            ),
            PolicyDecision::NeedsConfirmation,
            "a grant for target A must not authorize changed target/state scope {changed:?}"
        );
    }

    // The mismatched reviews did not consume or widen the exact grant.
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_a))
        ),
        PolicyDecision::Allow
    );
    ledger
        .grant_action(job(1), proposal.clone(), target_b)
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_b))
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(2, proposal.clone(), Some(target_a))
        ),
        PolicyDecision::NeedsConfirmation
    );
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, click(10, 21), Some(target_a))
        ),
        PolicyDecision::NeedsConfirmation
    );
}

#[test]
fn missing_action_scope_is_denied_and_never_matches_a_scoped_grant() {
    let mut ledger = PermissionLedger::new();
    let proposal = click(10, 20);
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), None)
        ),
        PolicyDecision::Deny,
        "an unscoped review must fail closed rather than request or receive a grant"
    );

    ledger
        .grant_action(job(1), proposal.clone(), scope())
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), None)
        ),
        PolicyDecision::Deny,
        "a scoped grant must never authorize a review presented without a scope"
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal.clone())),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(&mut ledger, &action_review(1, proposal)),
        PolicyDecision::Allow,
        "denying the missing-scope review must not create a block for the scoped grant"
    );
}

#[test]
fn action_deny_and_revoke_are_scope_bound_and_require_matching_regrants() {
    let mut ledger = PermissionLedger::new();
    let proposal = click(1, 1);
    let target_a = scope_with(11, 3, 1, 1);
    let target_b = scope_with(22, 3, 1, 1);
    let target_c = scope_with(33, 3, 1, 1);
    ledger
        .grant_action(job(1), proposal.clone(), target_a)
        .unwrap();
    ledger
        .grant_action(job(1), proposal.clone(), target_b)
        .unwrap();

    ledger
        .revoke_action(job(1), proposal.clone(), target_a)
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_a))
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_b))
        ),
        PolicyDecision::Allow,
        "revoking the A scope must not silently withdraw the separately granted B scope"
    );
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_c))
        ),
        PolicyDecision::NeedsConfirmation,
        "an unauthorized target needs its own matching grant"
    );

    ledger
        .deny_action(job(1), proposal.clone(), target_b)
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_b))
        ),
        PolicyDecision::Deny
    );
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_a))
        ),
        PolicyDecision::Deny
    );

    ledger
        .grant_action(job(1), proposal.clone(), target_a)
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_a))
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_b))
        ),
        PolicyDecision::Deny,
        "regranting A must not clear the separate denial for B"
    );
    ledger
        .grant_action(job(1), proposal.clone(), target_b)
        .unwrap();
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_b))
        ),
        PolicyDecision::Allow
    );
    assert_eq!(
        review_action(
            &mut ledger,
            &action_review_with_scope(1, proposal.clone(), Some(target_a))
        ),
        PolicyDecision::Allow
    );
}
