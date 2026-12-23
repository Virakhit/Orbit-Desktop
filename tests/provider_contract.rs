//! Offline contract tests for provider fixtures, capability mismatches,
//! malformed replies, and explicit mock failure paths.
//!
//! Everything here runs in-process with synthetic data. No provider endpoint,
//! credential, network, OS input, screen capture, or runtime is used.
//! `Verified` reports below are caller-supplied fixture inputs, not evidence
//! about any real provider or model. Passing these tests covers only the
//! offline mock contract in `orbit_desktop::provider`; it does not establish
//! provider readiness or satisfy end-to-end acceptance requirements.

use std::collections::BTreeSet;
use std::convert::Infallible;
use std::error::Error;

use orbit_desktop::input::{
    validate_proposal, ActionProposal, InputAction, InputValidationError, KeyName, Modifier,
    MAX_TYPE_TEXT_BYTES,
};
use orbit_desktop::job::JobId;
use orbit_desktop::provider::{
    CapabilityOutcome, CapabilityReport, CapabilityRequirements, CapabilityStatus,
    CheckedMockProvider, MalformedReply, MockProvider, MockProviderError, MockProviderFault,
    ModelCapability, ModelId, ModelImage, ModelInfo, ModelReply, ModelRequest, Provider,
    ProviderChoices, ProviderId, ProviderOffering, ProviderSelection,
};

const PROVIDER: &str = "fixture-provider";
const BOTH: &str = "fixture-both";

fn provider_id(value: &str) -> ProviderId {
    ProviderId(value.to_owned())
}

fn model_id(value: &str) -> ModelId {
    ModelId(value.to_owned())
}

fn selection(provider: &str, model: &str) -> ProviderSelection {
    ProviderSelection {
        provider: provider_id(provider),
        model: model_id(model),
    }
}

fn report(capability: ModelCapability, status: CapabilityStatus) -> CapabilityReport {
    CapabilityReport {
        capability,
        status,
        detail: None,
    }
}

fn detailed_report(
    capability: ModelCapability,
    status: CapabilityStatus,
    detail: &str,
) -> CapabilityReport {
    CapabilityReport {
        capability,
        status,
        detail: Some(detail.to_owned()),
    }
}

fn verified(capability: ModelCapability) -> CapabilityReport {
    report(capability, CapabilityStatus::Verified)
}

fn model(id: &str, capabilities: Vec<CapabilityReport>) -> ModelInfo {
    ModelInfo {
        id: model_id(id),
        name: format!("{} fixture", id),
        capabilities,
    }
}

fn fully_capable_model(id: &str) -> ModelInfo {
    model(
        id,
        vec![
            verified(ModelCapability::ImageInput),
            verified(ModelCapability::ActionProposals),
        ],
    )
}

fn request(provider: &str, model: &str) -> ModelRequest {
    ModelRequest {
        job_id: JobId(41),
        selection: selection(provider, model),
        prompt: "synthetic fixture prompt".to_owned(),
        images: Vec::new(),
    }
}

fn image_request(provider: &str, model: &str) -> ModelRequest {
    let mut request = request(provider, model);
    request.images = vec![ModelImage {
        media_type: "image/png".to_owned(),
        bytes: vec![0x66, 0x69, 0x78, 0x74, 0x75, 0x72, 0x65],
    }];
    request
}

fn text_reply(text: &str) -> ModelReply {
    ModelReply {
        text: Some(text.to_owned()),
        proposed_actions: Vec::new(),
    }
}

fn type_text(text: &str) -> ActionProposal {
    ActionProposal(InputAction::TypeText {
        text: text.to_owned(),
    })
}

fn assert_reply(result: Result<ModelReply, MockProviderError>, expected: &ModelReply) {
    match result {
        Ok(reply) => assert!(
            reply == expected.clone(),
            "mock returned a different reply than the supplied fixture"
        ),
        Err(error) => panic!("expected the fixture reply, but the mock returned: {error}"),
    }
}

fn expect_error(result: Result<ModelReply, MockProviderError>) -> MockProviderError {
    match result {
        Ok(_) => panic!("expected an explicit error, but the mock returned a reply"),
        Err(error) => error,
    }
}

#[test]
fn plain_text_requests_work_for_text_only_models_without_capability_reports() {
    let models = vec![
        model("fixture-no-reports", Vec::new()),
        model(
            "fixture-unsupported",
            vec![
                report(ModelCapability::ImageInput, CapabilityStatus::Unsupported),
                report(
                    ModelCapability::ActionProposals,
                    CapabilityStatus::Unsupported,
                ),
            ],
        ),
    ];
    let reply = text_reply("synthetic plain-text reply");

    for listed in &models {
        let mut mock =
            CheckedMockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply.clone());

        assert_reply(
            Provider::complete(&mut mock, request(PROVIDER, &listed.id.0)),
            &reply,
        );
        assert_eq!(mock.complete_calls(), 1);
    }
}

#[test]
fn image_request_is_rejected_when_image_input_is_unsupported() {
    let listed = model(
        "fixture-text-only",
        vec![
            report(ModelCapability::ImageInput, CapabilityStatus::Unsupported),
            report(
                ModelCapability::ActionProposals,
                CapabilityStatus::Unsupported,
            ),
        ],
    );
    let reply = text_reply("SYNTHETIC_REPLY_MUST_NOT_ESCAPE_ON_MISMATCH");
    let mut mock =
        CheckedMockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply.clone());
    let offering_before = mock.offering();

    let error = expect_error(Provider::complete(
        &mut mock,
        image_request(PROVIDER, "fixture-text-only"),
    ));

    assert_eq!(
        error,
        MockProviderError::CapabilityMismatch {
            capability: ModelCapability::ImageInput,
            report: report(ModelCapability::ImageInput, CapabilityStatus::Unsupported),
        }
    );
    assert_eq!(
        error.to_string(),
        "selected model does not have a verified image input capability: unsupported"
    );
    assert!(!error
        .to_string()
        .contains("SYNTHETIC_REPLY_MUST_NOT_ESCAPE"));
    assert_eq!(mock.offering(), offering_before);
    assert_eq!(mock.complete_calls(), 1);

    // The same selected text-only fixture remains usable for plain-text work.
    assert_reply(
        Provider::complete(&mut mock, request(PROVIDER, "fixture-text-only")),
        &reply,
    );
    assert_eq!(mock.complete_calls(), 2);
}

#[test]
fn image_requests_require_image_input_to_resolve_to_verified() {
    let cases = vec![
        (
            model("fixture-missing", Vec::new()),
            CapabilityStatus::Unverified,
            false,
        ),
        (
            model(
                "fixture-explicit-unverified",
                vec![detailed_report(
                    ModelCapability::ImageInput,
                    CapabilityStatus::Unverified,
                    "fixture evidence note is not proof",
                )],
            ),
            CapabilityStatus::Unverified,
            true,
        ),
        (
            model(
                "fixture-conflicting",
                vec![
                    verified(ModelCapability::ImageInput),
                    report(ModelCapability::ImageInput, CapabilityStatus::Unsupported),
                ],
            ),
            CapabilityStatus::Unverified,
            true,
        ),
    ];
    let reply = text_reply("synthetic reply that must wait for verified capability");
    let requirements = CapabilityRequirements::new().require(ModelCapability::ImageInput);

    for (listed, expected_status, has_detail) in cases {
        let id = listed.id.0.clone();
        let expected_report = listed.capability_report(ModelCapability::ImageInput);
        assert_eq!(expected_report.capability, ModelCapability::ImageInput);
        assert_eq!(expected_report.status, expected_status);
        assert_eq!(expected_report.detail.is_some(), has_detail);

        // Existing catalog assessment and the checked mock resolve the same
        // reports and both refuse to treat unverified evidence as support.
        let mut choices = ProviderChoices::new();
        choices
            .add_offering(ProviderOffering {
                provider: provider_id(PROVIDER),
                models: vec![listed.clone()],
            })
            .unwrap();
        let chosen = selection(PROVIDER, &id);
        choices.select(chosen.clone()).unwrap();
        let assessment = choices.assess_selected(requirements).unwrap();
        assert_eq!(assessment.outcome, CapabilityOutcome::Unverified);
        assert_eq!(assessment.findings, vec![expected_report.clone()]);
        assert_eq!(choices.selected(), Some(&chosen));

        let mut mock =
            CheckedMockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply.clone());
        let error = expect_error(Provider::complete(&mut mock, image_request(PROVIDER, &id)));
        assert_eq!(
            error,
            MockProviderError::CapabilityMismatch {
                capability: ModelCapability::ImageInput,
                report: expected_report.clone(),
            }
        );
        assert_eq!(choices.selected(), Some(&chosen));
        assert_eq!(mock.complete_calls(), 1);

        let message = error.to_string();
        assert!(message.contains("image input"));
        assert!(message.contains("unverified"));
        assert!(!message.contains("fixture evidence note"));
    }
}

#[test]
fn consistent_verified_image_reports_allow_image_requests() {
    let listed = model(
        "fixture-duplicate-verified",
        vec![
            detailed_report(
                ModelCapability::ImageInput,
                CapabilityStatus::Verified,
                "first fixture evidence summary",
            ),
            detailed_report(
                ModelCapability::ImageInput,
                CapabilityStatus::Verified,
                "second fixture evidence summary",
            ),
        ],
    );
    let summarized = listed.capability_report(ModelCapability::ImageInput);
    assert_eq!(summarized.status, CapabilityStatus::Verified);
    assert_eq!(
        summarized.detail.as_deref(),
        Some("first fixture evidence summary")
    );

    let reply = text_reply("synthetic reply after verified image input");
    let mut mock = CheckedMockProvider::new(provider_id(PROVIDER), vec![listed], reply.clone());

    assert_reply(
        Provider::complete(
            &mut mock,
            image_request(PROVIDER, "fixture-duplicate-verified"),
        ),
        &reply,
    );
    assert_eq!(mock.complete_calls(), 1);
}

#[test]
fn replies_with_proposed_actions_require_verified_action_proposals() {
    let cases = vec![
        (
            model(
                "fixture-missing-actions",
                vec![verified(ModelCapability::ImageInput)],
            ),
            CapabilityStatus::Unverified,
        ),
        (
            model(
                "fixture-unsupported-actions",
                vec![report(
                    ModelCapability::ActionProposals,
                    CapabilityStatus::Unsupported,
                )],
            ),
            CapabilityStatus::Unsupported,
        ),
        (
            model(
                "fixture-unverified-actions",
                vec![report(
                    ModelCapability::ActionProposals,
                    CapabilityStatus::Unverified,
                )],
            ),
            CapabilityStatus::Unverified,
        ),
        (
            model(
                "fixture-conflicting-actions",
                vec![
                    report(ModelCapability::ActionProposals, CapabilityStatus::Verified),
                    report(
                        ModelCapability::ActionProposals,
                        CapabilityStatus::Unverified,
                    ),
                ],
            ),
            CapabilityStatus::Unverified,
        ),
    ];
    let reply_with_action = ModelReply {
        text: Some("synthetic reply with one proposal".to_owned()),
        proposed_actions: vec![type_text("fixture action")],
    };
    let text_only_reply = text_reply("synthetic reply without proposals");
    let requirements = CapabilityRequirements::new().require(ModelCapability::ActionProposals);

    for (listed, expected_status) in cases {
        let id = listed.id.0.clone();
        let expected_report = listed.capability_report(ModelCapability::ActionProposals);
        assert_eq!(expected_report.status, expected_status);

        let mut choices = ProviderChoices::new();
        choices
            .add_offering(ProviderOffering {
                provider: provider_id(PROVIDER),
                models: vec![listed.clone()],
            })
            .unwrap();
        let chosen = selection(PROVIDER, &id);
        choices.select(chosen.clone()).unwrap();
        let assessment = choices.assess_selected(requirements).unwrap();
        let expected_outcome = if expected_status == CapabilityStatus::Unsupported {
            CapabilityOutcome::Unsupported
        } else {
            CapabilityOutcome::Unverified
        };
        assert_eq!(assessment.outcome, expected_outcome);
        assert_eq!(assessment.findings, vec![expected_report.clone()]);

        let mut mock = CheckedMockProvider::new(
            provider_id(PROVIDER),
            vec![listed.clone()],
            reply_with_action.clone(),
        );
        let error = expect_error(Provider::complete(&mut mock, request(PROVIDER, &id)));
        assert_eq!(
            error,
            MockProviderError::CapabilityMismatch {
                capability: ModelCapability::ActionProposals,
                report: expected_report,
            }
        );
        assert_eq!(choices.selected(), Some(&chosen));
        assert_eq!(mock.complete_calls(), 1);

        // Without proposed actions the same model can still return plain text.
        let mut text_only_mock =
            CheckedMockProvider::new(provider_id(PROVIDER), vec![listed], text_only_reply.clone());
        assert_reply(
            Provider::complete(&mut text_only_mock, request(PROVIDER, &id)),
            &text_only_reply,
        );
    }
}

#[test]
fn verified_action_capability_allows_reply_with_valid_proposals_unchanged() {
    let listed = model(
        BOTH,
        vec![
            verified(ModelCapability::ImageInput),
            verified(ModelCapability::ActionProposals),
        ],
    );
    let reply = ModelReply {
        text: Some("synthetic reply with proposals".to_owned()),
        proposed_actions: vec![
            type_text("fixture action one"),
            ActionProposal(InputAction::PressKey {
                key: KeyName("Enter".to_owned()),
                modifiers: vec![Modifier::Control],
            }),
        ],
    };
    let mut mock = CheckedMockProvider::new(provider_id(PROVIDER), vec![listed], reply.clone());

    assert_reply(
        Provider::complete(&mut mock, image_request(PROVIDER, BOTH)),
        &reply,
    );
    assert_reply(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)),
        &reply,
    );
    assert_eq!(mock.complete_calls(), 2);
}

#[test]
fn empty_replies_are_rejected_as_malformed_not_returned_as_success() {
    let listed = fully_capable_model(BOTH);
    let empty_replies = vec![
        ModelReply {
            text: None,
            proposed_actions: Vec::new(),
        },
        ModelReply {
            text: Some(String::new()),
            proposed_actions: Vec::new(),
        },
        ModelReply {
            text: Some(" \t\r\n ".to_owned()),
            proposed_actions: Vec::new(),
        },
    ];

    for reply in empty_replies {
        let mut mock = CheckedMockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply);
        let error = expect_error(Provider::complete(&mut mock, request(PROVIDER, BOTH)));

        assert_eq!(
            error,
            MockProviderError::MalformedReply(MalformedReply::Empty)
        );
        assert_eq!(
            error.to_string(),
            "malformed model reply: reply has no text and no proposed actions"
        );
        let source = error
            .source()
            .and_then(|source| source.downcast_ref::<MalformedReply>())
            .expect("malformed reply should be the error source");
        assert_eq!(source, &MalformedReply::Empty);
        assert!(source.source().is_none());
        assert_eq!(mock.complete_calls(), 1);
    }

    // A reply may omit text when it contains at least one proposed action.
    let action_only = ModelReply {
        text: None,
        proposed_actions: vec![type_text("fixture action")],
    };
    let mut mock =
        CheckedMockProvider::new(provider_id(PROVIDER), vec![listed], action_only.clone());
    assert_reply(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)),
        &action_only,
    );
}

#[test]
fn shape_invalid_proposals_are_rejected_with_index_and_existing_validation_error() {
    const INVALID_TEXT_MARKER: &str = "SYNTHETIC_INVALID_ACTION_MARKER_";
    let listed = fully_capable_model(BOTH);
    let overlong_text = format!("{}{}", INVALID_TEXT_MARKER, "x".repeat(4097));
    let overlong_length = overlong_text.len();
    let invalid_cases = vec![
        (type_text(""), InputValidationError::EmptyText),
        (
            ActionProposal(InputAction::PressKey {
                key: KeyName("Ctrl+C".to_owned()),
                modifiers: Vec::new(),
            }),
            InputValidationError::InvalidKeyName,
        ),
        (
            ActionProposal(InputAction::PressKey {
                key: KeyName("Enter".to_owned()),
                modifiers: vec![Modifier::Shift, Modifier::Shift],
            }),
            InputValidationError::DuplicateModifier(Modifier::Shift),
        ),
        (
            type_text(&overlong_text),
            InputValidationError::TextTooLong {
                length: overlong_length,
                max: MAX_TYPE_TEXT_BYTES,
            },
        ),
    ];
    let valid_proposal = type_text("fixture valid proposal");

    for (invalid_proposal, expected_validation_error) in invalid_cases {
        assert_eq!(
            validate_proposal(&invalid_proposal),
            Err(expected_validation_error)
        );
        let reply = ModelReply {
            text: Some("SYNTHETIC_PARTIAL_REPLY_MARKER".to_owned()),
            proposed_actions: vec![
                valid_proposal.clone(),
                valid_proposal.clone(),
                invalid_proposal.clone(),
            ],
        };
        let mut mock = CheckedMockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply);

        let error = expect_error(Provider::complete(&mut mock, request(PROVIDER, BOTH)));

        assert_eq!(
            error,
            MockProviderError::MalformedReply(MalformedReply::InvalidProposal {
                index: 2,
                error: expected_validation_error,
            })
        );
        let message = error.to_string();
        assert!(message.contains("malformed model reply"));
        assert!(message.contains("index 2"));
        assert!(message.contains(expected_validation_error.to_string().as_str()));
        assert!(!message.contains("SYNTHETIC_PARTIAL_REPLY_MARKER"));
        assert!(!message.contains(INVALID_TEXT_MARKER));

        let source = error
            .source()
            .and_then(|source| source.downcast_ref::<MalformedReply>())
            .expect("malformed reply should be the error source");
        assert_eq!(
            source,
            &MalformedReply::InvalidProposal {
                index: 2,
                error: expected_validation_error,
            }
        );
        assert_eq!(
            source.source().map(|error| error.to_string()),
            Some(expected_validation_error.to_string())
        );
        assert_eq!(mock.complete_calls(), 1);
    }
}

#[test]
fn preflight_capability_checks_precede_faults_and_reply_shape_checks() {
    let actions_missing = model(
        "fixture-no-actions",
        vec![verified(ModelCapability::ImageInput)],
    );
    let malformed_action_reply = ModelReply {
        text: Some("synthetic partial reply".to_owned()),
        proposed_actions: vec![type_text("")],
    };
    let mut mock = CheckedMockProvider::new(
        provider_id(PROVIDER),
        vec![actions_missing],
        malformed_action_reply,
    );

    let error = expect_error(Provider::complete(
        &mut mock,
        request(PROVIDER, "fixture-no-actions"),
    ));
    assert_eq!(
        error,
        MockProviderError::CapabilityMismatch {
            capability: ModelCapability::ActionProposals,
            report: report(
                ModelCapability::ActionProposals,
                CapabilityStatus::Unverified
            ),
        }
    );
    assert_eq!(mock.complete_calls(), 1);

    // An image-input mismatch is reported first and does not consume a queued
    // fault; a valid plain-text request later consumes that fault.
    let text_only = model(
        "fixture-text-only",
        vec![report(
            ModelCapability::ImageInput,
            CapabilityStatus::Unsupported,
        )],
    );
    let action_reply = ModelReply {
        text: Some("synthetic reply with proposal".to_owned()),
        proposed_actions: vec![type_text("fixture action")],
    };
    let mut mock =
        CheckedMockProvider::new(provider_id(PROVIDER), vec![text_only], action_reply.clone());
    mock.fail_next_complete(MockProviderFault::Timeout);
    assert_eq!(mock.pending_complete_faults(), 1);

    let error = expect_error(Provider::complete(
        &mut mock,
        image_request(PROVIDER, "fixture-text-only"),
    ));
    assert_eq!(
        error,
        MockProviderError::CapabilityMismatch {
            capability: ModelCapability::ImageInput,
            report: report(ModelCapability::ImageInput, CapabilityStatus::Unsupported),
        }
    );
    assert_eq!(mock.pending_complete_faults(), 1);
    assert_eq!(mock.complete_calls(), 1);

    // The fault is checked before the reply's ActionProposals mismatch.
    let error = expect_error(Provider::complete(
        &mut mock,
        request(PROVIDER, "fixture-text-only"),
    ));
    assert_eq!(
        error,
        MockProviderError::Injected(MockProviderFault::Timeout)
    );
    assert_eq!(mock.pending_complete_faults(), 0);
    assert_eq!(mock.complete_calls(), 2);

    // With no fault left, the reply's unsupported proposal capability surfaces.
    let error = expect_error(Provider::complete(
        &mut mock,
        request(PROVIDER, "fixture-text-only"),
    ));
    assert_eq!(
        error,
        MockProviderError::CapabilityMismatch {
            capability: ModelCapability::ActionProposals,
            report: report(
                ModelCapability::ActionProposals,
                CapabilityStatus::Unverified
            ),
        }
    );
    assert_eq!(mock.complete_calls(), 3);
}

#[test]
fn every_scripted_complete_fault_is_explicit_one_shot_and_non_mutating() {
    let listed = fully_capable_model(BOTH);
    let reply = text_reply("synthetic reply after an injected fault");
    let faults = [
        MockProviderFault::AuthenticationRejected,
        MockProviderFault::RateLimited,
        MockProviderFault::Timeout,
        MockProviderFault::Disconnected,
        MockProviderFault::ServerError,
    ];
    let mut messages = BTreeSet::new();

    for fault in faults {
        let mut mock =
            CheckedMockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply.clone());
        let offering_before = mock.offering();
        let listed_models = Provider::models(&mock).unwrap();
        mock.fail_next_complete(fault);
        assert_eq!(mock.pending_complete_faults(), 1);

        let error = expect_error(Provider::complete(&mut mock, request(PROVIDER, BOTH)));

        assert_eq!(error, MockProviderError::Injected(fault));
        assert!(error.source().is_none());
        let message = error.to_string();
        assert!(message.contains("mock provider"));
        assert!(!message.to_lowercase().contains("secret"));
        assert!(
            messages.insert(message),
            "fault messages should be distinct"
        );
        assert_eq!(mock.pending_complete_faults(), 0);
        assert_eq!(mock.complete_calls(), 1);
        assert_eq!(mock.offering(), offering_before);
        assert_eq!(Provider::models(&mock).unwrap(), listed_models);

        assert_reply(
            Provider::complete(&mut mock, request(PROVIDER, BOTH)),
            &reply,
        );
        assert_eq!(mock.complete_calls(), 2);
    }
    assert_eq!(messages.len(), 5);
}

#[test]
fn queued_complete_faults_are_fifo_and_never_retried_automatically() {
    let listed = fully_capable_model(BOTH);
    let reply = text_reply("synthetic reply after queued faults");
    let mut mock = CheckedMockProvider::new(provider_id(PROVIDER), vec![listed], reply.clone());
    mock.fail_next_complete(MockProviderFault::Timeout);
    mock.fail_next_complete(MockProviderFault::RateLimited);
    assert_eq!(mock.pending_complete_faults(), 2);

    assert_eq!(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)).err(),
        Some(MockProviderError::Injected(MockProviderFault::Timeout))
    );
    assert_eq!(mock.complete_calls(), 1);
    assert_eq!(mock.pending_complete_faults(), 1);

    assert_eq!(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)).err(),
        Some(MockProviderError::Injected(MockProviderFault::RateLimited))
    );
    assert_eq!(mock.complete_calls(), 2);
    assert_eq!(mock.pending_complete_faults(), 0);

    assert_reply(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)),
        &reply,
    );
    assert_eq!(mock.complete_calls(), 3);
    assert_reply(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)),
        &reply,
    );
    assert_eq!(mock.complete_calls(), 4);
}

#[test]
fn models_faults_are_explicit_one_shot_and_independent_of_complete() {
    let listed = fully_capable_model(BOTH);
    let reply = text_reply("synthetic reply while catalog is healthy");
    let mut mock =
        CheckedMockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply.clone());
    mock.fail_next_models(MockProviderFault::RateLimited);
    mock.fail_next_complete(MockProviderFault::Timeout);

    assert_eq!(
        Provider::models(&mock).err(),
        Some(MockProviderError::Injected(MockProviderFault::RateLimited))
    );
    assert_eq!(mock.models_calls(), 1);
    assert_eq!(mock.complete_calls(), 0);
    assert_eq!(mock.pending_complete_faults(), 1);

    assert_eq!(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)).err(),
        Some(MockProviderError::Injected(MockProviderFault::Timeout))
    );
    assert_eq!(mock.complete_calls(), 1);
    assert_eq!(mock.pending_complete_faults(), 0);
    assert_eq!(mock.models_calls(), 1);

    assert_eq!(Provider::models(&mock).unwrap(), vec![listed.clone()]);
    assert_eq!(mock.models_calls(), 2);
    assert_reply(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)),
        &reply,
    );

    // Arming another models fault before the pending one is consumed replaces it.
    mock.fail_next_models(MockProviderFault::ServerError);
    mock.fail_next_models(MockProviderFault::Disconnected);
    assert_eq!(
        Provider::models(&mock).err(),
        Some(MockProviderError::Injected(MockProviderFault::Disconnected))
    );
    assert_eq!(mock.models_calls(), 3);
    assert_eq!(Provider::models(&mock).unwrap(), vec![listed]);
    assert_eq!(mock.models_calls(), 4);
}

#[test]
fn selections_outside_the_mocks_offering_are_rejected_without_fallback() {
    let listed = fully_capable_model(BOTH);
    let reply = text_reply("synthetic reply after selection check");
    let mut mock =
        CheckedMockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply.clone());
    mock.fail_next_complete(MockProviderFault::RateLimited);

    let invalid_selections = [
        selection("other-fixture-provider", BOTH),
        selection(PROVIDER, "fixture-not-listed"),
    ];
    for invalid in &invalid_selections {
        let mut bad_request = request(PROVIDER, BOTH);
        bad_request.selection = invalid.clone();
        let error = expect_error(Provider::complete(&mut mock, bad_request));

        assert_eq!(
            error,
            MockProviderError::SelectionNotOffered(invalid.clone())
        );
        assert!(error.to_string().contains("does not offer"));
        assert_eq!(mock.pending_complete_faults(), 1);
        assert_eq!(mock.offering().models, vec![listed.clone()]);
    }
    assert_eq!(mock.complete_calls(), 2);

    // The queued fault was not consumed by rejected selections.
    assert_eq!(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)).err(),
        Some(MockProviderError::Injected(MockProviderFault::RateLimited))
    );
    assert_reply(
        Provider::complete(&mut mock, request(PROVIDER, BOTH)),
        &reply,
    );
    assert_eq!(mock.complete_calls(), 4);
}

#[test]
fn capability_mismatch_preserves_the_users_selected_pair_and_catalog() {
    let text_only = model(
        "fixture-text-only",
        vec![
            report(ModelCapability::ImageInput, CapabilityStatus::Unsupported),
            report(
                ModelCapability::ActionProposals,
                CapabilityStatus::Unsupported,
            ),
        ],
    );
    let vision = fully_capable_model("fixture-vision");
    let reply = text_reply("synthetic reply after explicit user reselection");

    let mut choices = ProviderChoices::new();
    choices
        .add_offering(ProviderOffering {
            provider: provider_id(PROVIDER),
            models: vec![text_only.clone(), vision.clone()],
        })
        .unwrap();
    let chosen = selection(PROVIDER, "fixture-text-only");
    choices.select(chosen.clone()).unwrap();
    let offerings_before = choices.offerings().to_vec();

    let requirements = CapabilityRequirements::new().require(ModelCapability::ImageInput);
    let assessment = choices.assess_selected(requirements).unwrap();
    assert_eq!(assessment.outcome, CapabilityOutcome::Unsupported);
    assert_eq!(choices.selected(), Some(&chosen));
    assert_eq!(choices.offerings(), offerings_before.as_slice());

    let mut mock = CheckedMockProvider::new(
        provider_id(PROVIDER),
        vec![text_only, vision],
        reply.clone(),
    );
    let error = expect_error(Provider::complete(
        &mut mock,
        image_request(PROVIDER, "fixture-text-only"),
    ));
    assert_eq!(
        error,
        MockProviderError::CapabilityMismatch {
            capability: ModelCapability::ImageInput,
            report: report(ModelCapability::ImageInput, CapabilityStatus::Unsupported),
        }
    );
    assert_eq!(choices.selected(), Some(&chosen));
    assert_eq!(choices.offerings(), offerings_before.as_slice());

    // Choosing another offered model only happens through an explicit user action.
    let replacement = selection(PROVIDER, "fixture-vision");
    choices.select(replacement.clone()).unwrap();
    assert_eq!(choices.selected(), Some(&replacement));
    assert_eq!(
        choices.assess_selected(requirements).unwrap().outcome,
        CapabilityOutcome::RequirementsMet
    );
    assert_reply(
        Provider::complete(&mut mock, image_request(PROVIDER, "fixture-vision")),
        &reply,
    );

    // The originally selected text-only fixture still handles plain text.
    assert_reply(
        Provider::complete(&mut mock, request(PROVIDER, "fixture-text-only")),
        &reply,
    );
}

#[test]
fn existing_mock_provider_remains_infallible_and_returns_its_reply_unchanged() {
    fn call_through_infallible_port<P: Provider<Error = Infallible>>(
        provider: &mut P,
        request: ModelRequest,
    ) -> Result<ModelReply, Infallible> {
        provider.complete(request)
    }

    let listed = model(
        "fixture-legacy-text-only",
        vec![report(
            ModelCapability::ImageInput,
            CapabilityStatus::Unsupported,
        )],
    );
    let reply = ModelReply {
        text: Some("legacy fixture reply".to_owned()),
        proposed_actions: vec![type_text("")],
    };
    let legacy = MockProvider::new(provider_id(PROVIDER), vec![listed.clone()], reply.clone());
    assert_eq!(legacy.provider_id(), &provider_id(PROVIDER));
    assert_eq!(
        legacy.offering(),
        ProviderOffering {
            provider: provider_id(PROVIDER),
            models: vec![listed.clone()],
        }
    );

    let mut legacy = legacy;
    let returned = call_through_infallible_port(
        &mut legacy,
        image_request(PROVIDER, "fixture-legacy-text-only"),
    )
    .expect("MockProvider::Error is still Infallible");
    assert!(returned == reply);
    assert_eq!(Provider::models(&legacy).unwrap(), vec![listed.clone()]);

    // The opt-in checked wrapper starts from the same supplied data.
    let checked = CheckedMockProvider::from_mock(MockProvider::new(
        provider_id(PROVIDER),
        vec![listed.clone()],
        reply,
    ));
    assert_eq!(checked.provider_id(), &provider_id(PROVIDER));
    assert_eq!(
        checked.offering(),
        ProviderOffering {
            provider: provider_id(PROVIDER),
            models: vec![listed],
        }
    );
}
