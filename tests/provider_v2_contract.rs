//! Offline v2 provider contracts: wire shapes, strict parsing, incremental
//! streaming, cancellation, capability bindings, usage budgets, Go metadata.
//! All data is synthetic/in-memory. No network, credentials, or real provider.

use orbit_desktop::provider::*;
use orbit_desktop::runtime::StopToken;
use serde_json::{json, Value};
use std::cell::Cell;

fn step_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "operation": {"type": "string", "enum": ["answer", "ask"]},
            "text": {"type": "string"}
        },
        "required": ["operation", "text"],
        "additionalProperties": false
    })
}

fn tool_options() -> CompletionOptions {
    CompletionOptions {
        tool_schema: Some(step_schema()),
        ..CompletionOptions::text()
    }
}

fn sse(events: &[(&str, Value)]) -> Vec<u8> {
    let mut text = String::new();
    for (name, data) in events {
        text.push_str("event: ");
        text.push_str(name);
        text.push_str("\ndata: ");
        text.push_str(&data.to_string());
        text.push_str("\n\n");
    }
    text.into_bytes()
}

fn text_parser(protocol: ApiProtocol) -> StreamParser {
    StreamParser::new(protocol, ReplyMode::Text, StreamLimits::default())
}

fn structured_parser(protocol: ApiProtocol) -> StreamParser {
    StreamParser::with_schema(
        protocol,
        ReplyMode::StructuredStep,
        step_schema(),
        StreamLimits::default(),
    )
}

fn openai_completed(args: &str) -> Value {
    json!({
        "type": "response.completed",
        "response": {
            "id": "resp_fixture",
            "service_tier":"priority",
            "status": "completed",
            "output": [{
                "type": "function_call",
                "id": "fc_1",
                "call_id": "call_1",
                "name": "orbit_step",
                "arguments": args
            }],
            "usage": {"input_tokens": 13, "output_tokens": 7, "total_tokens": 20}
        }
    })
}

#[test]
fn openai_image_payload_is_responses_foreground_store_false_strict_inline() {
    let options = CompletionOptions {
        reasoning: Some(ReasoningEffort::Medium),
        fast: false,
        stream: false,
        tool_schema: Some(step_schema()),
        max_output_tokens: 1536,
        instructions: Some("fixture instructions".into()),
    };
    let b64 = "U1lOVEhFVElDX1BOR19GSUtUVVJF";
    let planned = plan_completion(
        ProviderKind::OpenAi,
        "gpt-6-luna",
        "fixture prompt",
        Some(b64),
        &options,
    )
    .unwrap();
    assert_eq!(planned.protocol, ApiProtocol::OpenAiResponses);
    assert_eq!(planned.endpoint, OPENAI_RESPONSES_ENDPOINT);
    assert!(planned.includes_image);
    assert!(planned.includes_tool);
    let body = &planned.body;
    assert_eq!(body["model"], "gpt-6-luna");
    assert_eq!(body["store"], false);
    assert_eq!(body["background"], false);
    assert_eq!(body["stream"], false);
    assert_eq!(body["max_output_tokens"], 1536);
    assert_eq!(body["reasoning"]["effort"], "medium");
    assert_eq!(body["parallel_tool_calls"], false);
    assert_eq!(body["tool_choice"], "required");
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["name"], "orbit_step");
    assert_eq!(body["tools"][0]["strict"], true);
    assert_eq!(body["tools"][0]["parameters"], step_schema());
    let content = body["input"][0]["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "input_text");
    assert_eq!(content[1]["type"], "input_image");
    assert_eq!(
        content[1]["image_url"],
        format!("data:image/png;base64,{b64}")
    );
    let serialized = body.to_string();
    assert!(!serialized.contains("file_id"));
    assert!(!serialized.contains("/files"));
    assert!(!serialized.contains("\"files\""));
    assert!(strict_tool_schema_ready(&step_schema()));
    assert!(!strict_tool_schema_ready(&json!({})));
    let missing_required = json!({"type":"object","properties":{"operation":{"type":"string"}},"additionalProperties":false});
    assert!(!strict_tool_schema_ready(&missing_required));
    let open_additional = json!({"type":"object","properties":{"operation":{"type":"string"}},"required":["operation"]});
    assert!(!strict_tool_schema_ready(&open_additional));
    let bad_options = CompletionOptions {
        tool_schema: Some(missing_required),
        ..CompletionOptions::text()
    };
    assert!(matches!(
        plan_completion(ProviderKind::OpenAi, "gpt-6-luna", "hi", None, &bad_options),
        Err(ProviderError::InvalidRequest(_))
    ));
}

#[test]
fn text_only_requests_send_no_image_and_no_tools_on_every_adapter() {
    for (provider, model) in [
        (ProviderKind::OpenAi, "gpt-6.1-terra"),
        (ProviderKind::Anthropic, "claude-haiku-5-5"),
        (ProviderKind::Ollama, "fixture-local-model"),
    ] {
        let planned = plan_completion(
            provider,
            model,
            "plain text prompt",
            None,
            &CompletionOptions::text(),
        )
        .unwrap();
        let body = &planned.body;
        let serialized = body.to_string();
        assert!(!planned.includes_image, "{provider:?}");
        assert!(!planned.includes_tool, "{provider:?}");
        assert!(!serialized.contains("input_image"), "{provider:?}");
        assert!(!serialized.contains("image_url"), "{provider:?}");
        assert!(!serialized.contains("image/png"), "{provider:?}");
        assert!(!serialized.contains("image/jpeg"), "{provider:?}");
        assert!(body["tools"].is_null(), "{provider:?}");
    }
    let openai = plan_completion(
        ProviderKind::OpenAi,
        "gpt-6-luna",
        "hi",
        None,
        &CompletionOptions::text(),
    )
    .unwrap();
    assert_eq!(openai.body["store"], false);
    assert_eq!(openai.body["background"], false);
    assert_eq!(
        openai.body["input"][0]["content"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn luna_medium_uses_openai_responses_not_go_chat_completions() {
    let options = CompletionOptions {
        reasoning: Some(ReasoningEffort::Medium),
        stream: true,
        ..CompletionOptions::text()
    };
    let planned = plan_completion(
        ProviderKind::OpenAi,
        "gpt-6-luna",
        "fixture",
        None,
        &options,
    )
    .unwrap();
    assert_eq!(planned.protocol, ApiProtocol::OpenAiResponses);
    assert_eq!(planned.endpoint, OPENAI_RESPONSES_ENDPOINT);
    assert_eq!(planned.body["reasoning"]["effort"], "medium");
    assert_eq!(planned.body["stream"], true);
    assert!(!planned.endpoint.contains("opencode"));
    assert!(!planned.endpoint.contains("chat/completions"));
    let blocked = plan_completion(
        ProviderKind::OpenCodeGo,
        "gpt-6-luna",
        "fixture",
        None,
        &options,
    )
    .unwrap_err();
    assert!(matches!(blocked, ProviderError::InferenceBlocked(_)));
    assert!(blocked.to_string().to_ascii_lowercase().contains("blocked"));
    assert_eq!(
        ProviderKind::OpenCodeGo.inference_policy(),
        InferencePolicy::MetadataOnlyBlocked(GO_INFERENCE_BLOCKED_REASON)
    );
}

#[test]
fn documented_openai_models_are_selectable_but_capabilities_stay_unverified() {
    assert_eq!(OPENAI_MODEL_IDS.len(), 6);
    for id in [
        "gpt-6-luna",
        "gpt-6.1-terra",
        "gpt-6.1-sol",
        "gpt-6-astra",
        "gpt-6.2-sol",
        "gpt-6.3-astra",
    ] {
        assert!(OPENAI_MODEL_IDS.contains(&id));
        let profile = documented_openai_model(id).unwrap();
        assert_eq!(profile.id, id);
        assert_eq!(profile.endpoint, OPENAI_RESPONSES_ENDPOINT);
        assert!(profile.pricing().input_micros_per_million_tokens > 0);
    }
    let luna = documented_openai_model("gpt-6-luna").unwrap();
    assert!(luna.supports_reasoning_effort(ReasoningEffort::None));
    assert!(luna.supports_reasoning_effort(ReasoningEffort::Medium));
    assert!(luna.supports_reasoning_effort(ReasoningEffort::Max));
    let terra = documented_openai_model("gpt-6.1-terra").unwrap();
    assert!(terra.supports_reasoning_effort(ReasoningEffort::None));
    let sol = documented_openai_model("gpt-6.1-sol").unwrap();
    assert!(!sol.supports_reasoning_effort(ReasoningEffort::None));
    assert!(!sol.supports_reasoning_effort(ReasoningEffort::Minimal));
    assert!(sol.supports_reasoning_effort(ReasoningEffort::Medium));
    let astra = documented_openai_model("gpt-6-astra").unwrap();
    assert!(!astra.supports_reasoning_effort(ReasoningEffort::None));

    let provider = ProviderId("openai-fixture".into());
    let mut choices = ProviderChoices::new();
    choices
        .add_offering(openai_offering(provider.clone()))
        .unwrap();
    for id in OPENAI_MODEL_IDS {
        let selected = ProviderSelection {
            provider: provider.clone(),
            model: ModelId(id.into()),
        };
        choices.select(selected.clone()).unwrap();
        assert_eq!(choices.selected(), Some(&selected));
        let check = choices
            .assess_selected(CapabilityRequirements::new().require(ModelCapability::ImageInput))
            .unwrap();
        assert_eq!(check.outcome, CapabilityOutcome::Unverified);
        let check = choices
            .assess_selected(
                CapabilityRequirements::new().require(ModelCapability::ActionProposals),
            )
            .unwrap();
        assert_eq!(check.outcome, CapabilityOutcome::Unverified);
    }
}

#[test]
fn unsupported_reasoning_and_unknown_models_fail_before_any_request() {
    let none = CompletionOptions {
        reasoning: Some(ReasoningEffort::None),
        ..CompletionOptions::text()
    };
    assert_eq!(
        plan_completion(ProviderKind::OpenAi, "gpt-6.1-sol", "hi", None, &none).unwrap_err(),
        ProviderError::ReasoningUnsupported
    );
    let luna_none = plan_completion(ProviderKind::OpenAi, "gpt-6-luna", "hi", None, &none).unwrap();
    assert_eq!(luna_none.body["reasoning"]["effort"], "none");
    let medium = CompletionOptions {
        reasoning: Some(ReasoningEffort::Medium),
        ..CompletionOptions::text()
    };
    assert!(plan_completion(ProviderKind::OpenAi, "gpt-6.1-sol", "hi", None, &medium).is_ok());
    assert_eq!(
        plan_completion(ProviderKind::OpenAi, "gpt-6-unknown", "hi", None, &medium).unwrap_err(),
        ProviderError::UnknownModel
    );
    assert_eq!(
        plan_completion(
            ProviderKind::Anthropic,
            "claude-haiku-5-5",
            "hi",
            None,
            &medium
        )
        .unwrap_err(),
        ProviderError::ReasoningUnsupported
    );
    assert_eq!(
        plan_completion(ProviderKind::Ollama, "local-model", "hi", None, &medium).unwrap_err(),
        ProviderError::ReasoningUnsupported
    );
    assert!(plan_completion(
        ProviderKind::Ollama,
        "some-cloud-model",
        "hi",
        None,
        &CompletionOptions::text()
    )
    .is_err());
    assert!(plan_completion(
        ProviderKind::Anthropic,
        "not-claude",
        "hi",
        None,
        &CompletionOptions::text()
    )
    .is_err());
}

#[test]
fn anthropic_and_ollama_payloads_keep_protocol_specific_fields() {
    let b64 = "U1lOVEhFVElDX1BORw==";
    let anthropic = plan_completion(
        ProviderKind::Anthropic,
        "claude-haiku-5-5",
        "fixture prompt",
        Some(b64),
        &tool_options(),
    )
    .unwrap();
    assert_eq!(anthropic.endpoint, ANTHROPIC_MESSAGES_ENDPOINT);
    let body = &anthropic.body;
    assert_eq!(body["stream"], false);
    let content = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["source"]["type"], "base64");
    assert_eq!(content[0]["source"]["media_type"], "image/png");
    assert_eq!(content[0]["source"]["data"], b64);
    assert_eq!(content[1]["type"], "text");
    assert_eq!(body["tools"][0]["name"], "orbit_step");
    assert_eq!(body["tools"][0]["input_schema"], step_schema());
    assert_eq!(body["tool_choice"]["type"], "tool");
    assert_eq!(body["tool_choice"]["disable_parallel_tool_use"], true);
    assert_eq!(body["max_tokens"], 1536);

    let ollama = plan_completion(
        ProviderKind::Ollama,
        "fixture-local-model",
        "fixture prompt",
        Some(b64),
        &tool_options(),
    )
    .unwrap();
    assert_eq!(ollama.endpoint, OLLAMA_CHAT_COMPLETIONS_ENDPOINT);
    assert!(ollama.endpoint.starts_with("http://127.0.0.1:11434/"));
    let body = &ollama.body;
    assert_eq!(body["stream"], false);
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["role"], "user");
    let content = body["messages"][1]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[1]["type"], "image_url");
    assert_eq!(
        content[1]["image_url"]["url"],
        format!("data:image/png;base64,{b64}")
    );
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["function"]["name"], "orbit_step");
    assert_eq!(body["tools"][0]["function"]["parameters"], step_schema());
    assert!(body["tool_choice"].is_null());
    assert!(OLLAMA_LOOPBACK_CAVEAT
        .to_ascii_lowercase()
        .contains("loopback"));
    assert!(OLLAMA_LOOPBACK_CAVEAT
        .to_ascii_lowercase()
        .contains("local"));
}

#[test]
fn non_streaming_responses_parse_text_and_structured_output_separately() {
    let text_body = json!({
        "status": "completed",
        "output": [
            {"type": "reasoning", "summary": []},
            {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "สวัสดี fixture"}]}
        ],
        "usage": {"input_tokens": 10, "output_tokens": 5, "total_tokens": 15}
    });
    let parsed = parse_completion(
        ApiProtocol::OpenAiResponses,
        &text_body,
        ReplyMode::Text,
        None,
    )
    .unwrap();
    assert_eq!(parsed.text.as_deref(), Some("สวัสดี fixture"));
    assert!(parsed.proposal.is_none());
    assert_eq!(parsed.usage.total(), Some(15));
    assert_eq!(parsed.usage.input_tokens, Some(10));
    assert_eq!(parsed.usage.output_tokens, Some(5));

    let args = r#"{"operation":"answer","text":"5"}"#.to_string();
    let structured_body = json!({
        "status": "completed",
        "output": [{"type": "function_call", "name": "orbit_step", "call_id": "c1", "arguments": args}],
        "usage": {"input_tokens": 3, "output_tokens": 4}
    });
    let parsed = parse_completion(
        ApiProtocol::OpenAiResponses,
        &structured_body,
        ReplyMode::StructuredStep,
        Some(&step_schema()),
    )
    .unwrap();
    assert!(parsed.text.is_none());
    let proposal = parsed.proposal.unwrap();
    assert_eq!(proposal.tool_name, "orbit_step");
    assert_eq!(proposal.arguments_json, args);
    assert_eq!(proposal.call_id.as_deref(), Some("c1"));
    assert_eq!(parsed.usage.total(), Some(7));

    let bad_cases = vec![
        (
            json!({"status": "incomplete", "output": []}),
            ProviderError::Incomplete,
        ),
        (
            json!({"status": "failed", "output": []}),
            ProviderError::ProviderFailed,
        ),
        (
            json!({"status": "completed", "error": {"code": "x"}, "output": []}),
            ProviderError::ProviderFailed,
        ),
        (
            json!({"status": "completed", "output": []}),
            ProviderError::MalformedOutput("missing output items"),
        ),
        (
            json!({"status": "completed", "output": [
                {"type": "function_call", "name": "orbit_step", "arguments": "{}"},
                {"type": "function_call", "name": "orbit_step", "arguments": "{}"}
            ]}),
            ProviderError::MalformedOutput("multiple output items"),
        ),
        (
            json!({"status": "completed", "output": [
                {"type": "function_call", "name": "other", "arguments": "{}"}
            ]}),
            ProviderError::MalformedOutput("unexpected tool call"),
        ),
        (
            json!({"status": "completed", "output": [
                {"type": "function_call", "name": "orbit_step", "arguments": "{\"operation\":"}
            ]}),
            ProviderError::MalformedOutput("tool arguments are not valid JSON"),
        ),
        (
            json!({"status": "completed", "output": [
                {"type": "function_call", "name": "orbit_step", "arguments": "SECRET_CANARY_PARTIAL"}
            ]}),
            ProviderError::MalformedOutput("tool arguments are not valid JSON"),
        ),
        (
            json!({"status": "completed", "output": [
                {"type": "message", "content": [{"type": "output_text", "text": "text in tool mode"}]}
            ]}),
            ProviderError::MalformedOutput("unexpected message in structured reply"),
        ),
        (
            json!({"status": "completed", "output": [
                {"type": "message", "content": [{"type": "output_text", "text": "   "}]}
            ]}),
            ProviderError::MalformedOutput("empty or unsafe text"),
        ),
        (
            json!({"status": "completed", "output": [
                {"type": "web_search_call", "id": "x"}
            ]}),
            ProviderError::MalformedOutput("unexpected output item"),
        ),
    ];
    for (index, (body, expected)) in bad_cases.into_iter().enumerate() {
        let mode = if index == 8
            || body.to_string().contains("function_call")
            || body.to_string().contains("web_search_call")
        {
            ReplyMode::StructuredStep
        } else {
            ReplyMode::Text
        };
        let error = parse_completion(ApiProtocol::OpenAiResponses, &body, mode, None).unwrap_err();
        assert_eq!(error, expected, "fixture body: {body}");
        assert!(!error.to_string().contains("SECRET_CANARY"));
    }
    let refusal = json!({"status": "completed", "output": [
        {"type": "message", "content": [{"type": "refusal", "refusal": "no"}]}
    ]});
    assert_eq!(
        parse_completion(
            ApiProtocol::OpenAiResponses,
            &refusal,
            ReplyMode::Text,
            None
        )
        .unwrap_err(),
        ProviderError::Refused
    );
    let text_with_tool = json!({"status": "completed", "output": [
        {"type": "function_call", "name": "orbit_step", "arguments": "{}"}
    ]});
    assert!(parse_completion(
        ApiProtocol::OpenAiResponses,
        &text_with_tool,
        ReplyMode::Text,
        None
    )
    .is_err());
    let schema_mismatch = json!({"status": "completed", "output": [
        {"type": "function_call", "name": "orbit_step", "arguments": "{\"operation\":\"answer\"}"}
    ]});
    let error = parse_completion(
        ApiProtocol::OpenAiResponses,
        &schema_mismatch,
        ReplyMode::StructuredStep,
        Some(&step_schema()),
    )
    .unwrap_err();
    assert!(matches!(error, ProviderError::MalformedOutput(_)));
}

#[test]
fn anthropic_messages_and_ollama_chat_parse_strictly() {
    let anthropic_text = json!({
        "stop_reason": "end_turn",
        "content": [{"type": "text", "text": "คำตอบ"}],
        "usage": {"input_tokens": 4, "output_tokens": 2}
    });
    let parsed = parse_completion(
        ApiProtocol::AnthropicMessages,
        &anthropic_text,
        ReplyMode::Text,
        None,
    )
    .unwrap();
    assert_eq!(parsed.text.as_deref(), Some("คำตอบ"));
    assert_eq!(parsed.usage.total(), Some(6));
    let anthropic_tool = json!({
        "stop_reason": "tool_use",
        "content": [{"type": "tool_use", "id": "toolu_1", "name": "orbit_step", "input": {"operation": "answer", "text": "ok"}}]
    });
    let parsed = parse_completion(
        ApiProtocol::AnthropicMessages,
        &anthropic_tool,
        ReplyMode::StructuredStep,
        Some(&step_schema()),
    )
    .unwrap();
    let proposal = parsed.proposal.unwrap();
    assert_eq!(proposal.tool_name, "orbit_step");
    assert_eq!(
        serde_json::from_str::<Value>(&proposal.arguments_json).unwrap(),
        json!({"operation": "answer", "text": "ok"})
    );
    assert!(parsed.usage.total().is_none());
    for (body, mode) in [
        (
            json!({"stop_reason": "end_turn", "content": [
            {"type": "text", "text": "a"}, {"type": "text", "text": "b"}]}),
            ReplyMode::Text,
        ),
        (
            json!({"stop_reason": "max_tokens", "content": [{"type": "text", "text": "a"}]}),
            ReplyMode::Text,
        ),
        (
            json!({"stop_reason": "tool_use", "content": [
            {"type": "tool_use", "name": "orbit_step", "input": {"operation": "answer"}}]}),
            ReplyMode::StructuredStep,
        ),
        (
            json!({"stop_reason": "tool_use", "content": [
            {"type": "tool_use", "name": "other", "input": {"operation": "answer", "text": "ok"}}]}),
            ReplyMode::StructuredStep,
        ),
        (
            json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": "hi"}]}),
            ReplyMode::StructuredStep,
        ),
    ] {
        assert!(parse_completion(
            ApiProtocol::AnthropicMessages,
            &body,
            mode,
            Some(&step_schema())
        )
        .is_err());
    }
    assert_eq!(
        parse_completion(
            ApiProtocol::AnthropicMessages,
            &json!({"stop_reason": "refusal", "content": []}),
            ReplyMode::Text,
            None
        )
        .unwrap_err(),
        ProviderError::Refused
    );

    let ollama_text = json!({
        "choices": [{"finish_reason": "stop", "message": {"content": "local fixture"}}],
        "usage": {"prompt_tokens": 3, "completion_tokens": 2, "total_tokens": 5}
    });
    let parsed = parse_completion(
        ApiProtocol::OpenAiChatCompletions,
        &ollama_text,
        ReplyMode::Text,
        None,
    )
    .unwrap();
    assert_eq!(parsed.text.as_deref(), Some("local fixture"));
    assert_eq!(parsed.usage.total(), Some(5));
    let ollama_tool = json!({
        "choices": [{"finish_reason": "tool_calls", "message": {"content": "", "tool_calls": [
            {"type": "function", "function": {"name": "orbit_step", "arguments": r#"{"operation":"answer","text":"ok"}"#}}
        ]}}]
    });
    let parsed = parse_completion(
        ApiProtocol::OpenAiChatCompletions,
        &ollama_tool,
        ReplyMode::StructuredStep,
        Some(&step_schema()),
    )
    .unwrap();
    assert!(parsed.proposal.is_some());
    assert!(parsed.usage.total().is_none());
    for (body, mode) in [
        (
            json!({"choices": [{"finish_reason": "length", "message": {"content": "cut"}}]}),
            ReplyMode::Text,
        ),
        (
            json!({"choices": [{"finish_reason": "stop", "message": {"content": "a", "tool_calls": [
            {"type": "function", "function": {"name": "orbit_step", "arguments": "{}"}}]}}]}),
            ReplyMode::Text,
        ),
        (
            json!({"choices": [{"finish_reason": "tool_calls", "message": {"content": "text", "tool_calls": [
            {"type": "function", "function": {"name": "orbit_step", "arguments": "{\"operation\":\"answer\",\"text\":\"ok\"}"}}]}}]}),
            ReplyMode::StructuredStep,
        ),
        (
            json!({"choices": [{"finish_reason": "tool_calls", "message": {"content": "", "tool_calls": [
            {"type": "function", "function": {"name": "orbit_step", "arguments": "{}"}}]}}]}),
            ReplyMode::StructuredStep,
        ),
        (
            json!({"choices": [{"finish_reason": "tool_calls", "message": {"content": "", "tool_calls": [
            {"type": "function", "function": {"name": "orbit_step", "arguments": "{\"operation\":\"answer\",\"text\":\"ok\"}"}},
            {"type": "function", "function": {"name": "orbit_step", "arguments": "{}"}}]}}]}),
            ReplyMode::StructuredStep,
        ),
        (json!({"choices": []}), ReplyMode::Text),
    ] {
        assert!(parse_completion(
            ApiProtocol::OpenAiChatCompletions,
            &body,
            mode,
            Some(&step_schema())
        )
        .is_err());
    }
}

#[test]
fn streaming_text_deltas_are_emitted_promptly_across_fragmented_sse() {
    let full = "Hello ไทย";
    let stream = sse(&[
        (
            "response.created",
            json!({"type": "response.created", "response": {"status": "in_progress"}}),
        ),
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}),
        ),
        (
            "response.content_part.added",
            json!({"type": "response.content_part.added", "item_id": "msg_1", "output_index": 0, "content_index": 0, "part": {"type": "output_text", "text": ""}}),
        ),
        (
            "response.output_text.delta",
            json!({"type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": "Hello"}),
        ),
        (
            "response.output_text.delta",
            json!({"type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": " ไทย"}),
        ),
        (
            "response.output_text.done",
            json!({"type": "response.output_text.done", "item_id": "msg_1", "output_index": 0, "content_index": 0, "text": full}),
        ),
        (
            "response.completed",
            json!({"type": "response.completed", "response": {"status": "completed", "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": full}]}], "usage": {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}}}),
        ),
    ]);
    // A complete first event must yield its delta before any later event arrives.
    let first_event_end = stream.windows(2).position(|w| w == b"\n\n").unwrap() + 2;
    let mut parser = text_parser(ApiProtocol::OpenAiResponses);
    let stop = StopToken::default();
    let mut deltas = Vec::new();
    let events = parser
        .feed(&stream[..first_event_end], &stop, &mut |d| {
            deltas.push(d.to_owned());
            Ok(())
        })
        .unwrap();
    assert!(events.is_empty());
    assert!(deltas.is_empty());
    let first_delta_event = sse(&[(
        "response.output_text.delta",
        json!({"type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": "Hello"}),
    )]);
    let mut prompt_parser = text_parser(ApiProtocol::OpenAiResponses);
    prompt_parser
        .feed(&sse(&[("response.output_item.added", json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}))]), &stop, &mut |_| Ok(()))
        .unwrap();
    let mut early = Vec::new();
    prompt_parser
        .feed(&first_delta_event, &stop, &mut |d| {
            early.push(d.to_owned());
            Ok(())
        })
        .unwrap();
    assert_eq!(early, vec!["Hello".to_string()]);

    // Replay the whole stream one byte at a time: CRLF/LF fragments and split UTF-8 survive.
    let mut parser = text_parser(ApiProtocol::OpenAiResponses);
    let mut deltas = Vec::new();
    let mut events = Vec::new();
    for byte in &stream {
        let mut ev = parser
            .feed(std::slice::from_ref(byte), &stop, &mut |d| {
                deltas.push(d.to_owned());
                Ok(())
            })
            .unwrap();
        events.append(&mut ev);
    }
    assert_eq!(deltas.concat(), full);
    assert!(events
        .iter()
        .any(|e| matches!(e, ProviderEvent::Usage(u) if u.total() == Some(7))));
    let summary = parser.finish().unwrap();
    assert_eq!(summary.text.as_deref(), Some(full));
    assert!(summary.proposal.is_none());
    assert_eq!(summary.finish, FinishReason::EndTurn);
    assert_eq!(summary.usage.total(), Some(7));

    let crlf = String::from_utf8(stream.clone())
        .unwrap()
        .replace("\n", "\r\n")
        .into_bytes();
    let mut parser = text_parser(ApiProtocol::OpenAiResponses);
    let mut deltas = Vec::new();
    for chunk in crlf.chunks(17) {
        parser
            .feed(chunk, &stop, &mut |d| {
                deltas.push(d.to_owned());
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(deltas.concat(), full);
    assert_eq!(parser.finish().unwrap().text.as_deref(), Some(full));

    // feed_events exposes text deltas as ProviderEvent values to C1.
    let mut parser = text_parser(ApiProtocol::OpenAiResponses);
    let mut collected = Vec::new();
    for chunk in stream.chunks(11) {
        collected.append(&mut parser.feed_events(chunk, &stop).unwrap());
    }
    let text_events: Vec<_> = collected
        .iter()
        .filter_map(|e| match e {
            ProviderEvent::TextDelta(d) => Some(d.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text_events.concat(), full);
    parser.finish().unwrap();
}

#[test]
fn streaming_tool_arguments_accumulate_then_emit_one_completed_proposal() {
    let args = r#"{"operation":"answer","text":"5"}"#;
    let events = vec![
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "orbit_step", "arguments": ""}}),
        ),
        (
            "response.function_call_arguments.delta",
            json!({"type": "response.function_call_arguments.delta", "item_id": "fc_1", "output_index": 0, "delta": "{\"operation\":"}),
        ),
        (
            "response.function_call_arguments.delta",
            json!({"type": "response.function_call_arguments.delta", "item_id": "fc_1", "output_index": 0, "delta": "\"answer\",\"text\":\"5\"}"}),
        ),
        (
            "response.function_call_arguments.done",
            json!({"type": "response.function_call_arguments.done", "item_id": "fc_1", "output_index": 0, "arguments": args}),
        ),
        (
            "response.output_item.done",
            json!({"type": "response.output_item.done", "output_index": 0, "item": {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "orbit_step", "arguments": args}}),
        ),
        ("response.completed", openai_completed(args)),
    ];
    let prefix = sse(&events[..4]);
    let suffix = sse(&events[4..]);
    let mut parser = structured_parser(ApiProtocol::OpenAiResponses);
    let stop = StopToken::default();
    let mut deltas = Vec::new();
    let before = parser
        .feed(&prefix, &stop, &mut |d| {
            deltas.push(d.to_owned());
            Ok(())
        })
        .unwrap();
    assert!(before.is_empty());
    assert!(parser.received_tool_delta());
    assert!(deltas.is_empty());
    let after = parser
        .feed(&suffix, &stop, &mut |d| {
            deltas.push(d.to_owned());
            Ok(())
        })
        .unwrap();
    assert!(deltas.is_empty());
    let proposals: Vec<_> = after
        .iter()
        .filter_map(|e| match e {
            ProviderEvent::CompletedProposal(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].tool_name, "orbit_step");
    assert_eq!(proposals[0].arguments_json, args);
    assert_eq!(proposals[0].call_id.as_deref(), Some("call_1"));
    assert!(after.iter().any(|e| matches!(e, ProviderEvent::Usage(_))));
    let summary = parser.finish().unwrap();
    assert_eq!(summary.finish, FinishReason::ToolCall);
    assert!(summary.text.is_none());
    let proposal = summary.proposal.unwrap();
    assert_eq!(proposal.arguments_json, args);
    assert_eq!(summary.service_tier.as_deref(), Some("priority"));
    assert_eq!(summary.usage.total(), Some(20));

    // Byte-fragmented replay produces the same single proposal.
    let all = sse(&events);
    let mut parser = structured_parser(ApiProtocol::OpenAiResponses);
    let mut proposal_count = 0;
    for byte in &all {
        if parser
            .feed(std::slice::from_ref(byte), &stop, &mut |_| Ok(()))
            .unwrap()
            .iter()
            .any(|e| matches!(e, ProviderEvent::CompletedProposal(_)))
        {
            proposal_count += 1;
        }
    }
    assert_eq!(proposal_count, 1);
    assert_eq!(
        parser.finish().unwrap().proposal.unwrap().arguments_json,
        args
    );
}

#[test]
fn anthropic_and_ollama_streaming_emit_deltas_and_single_tool_proposal() {
    let args = r#"{"operation":"answer","text":"ok"}"#;
    let anthropic_chunks = sse(&[
        (
            "message_start",
            json!({"type": "message_start", "message": {"id": "msg_1", "role": "assistant", "content": [], "usage": {"input_tokens": 9, "output_tokens": 0}}}),
        ),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "orbit_step", "input": {}}}),
        ),
        (
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"operation\":\"answer\","}}),
        ),
        (
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "\"text\":\"ok\"}"}}),
        ),
        (
            "content_block_stop",
            json!({"type": "content_block_stop", "index": 0}),
        ),
        (
            "message_delta",
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 6}}),
        ),
        ("message_stop", json!({"type": "message_stop"})),
    ]);
    let mut parser = structured_parser(ApiProtocol::AnthropicMessages);
    let stop = StopToken::default();
    let mut seen = Vec::new();
    for chunk in anthropic_chunks.chunks(9) {
        seen.extend(parser.feed_events(chunk, &stop).unwrap());
    }
    let proposals: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            ProviderEvent::CompletedProposal(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].arguments_json, args);
    assert_eq!(proposals[0].call_id.as_deref(), Some("toolu_1"));
    let summary = parser.finish().unwrap();
    assert_eq!(summary.finish, FinishReason::ToolCall);
    assert_eq!(summary.usage.input_tokens, Some(9));
    assert_eq!(summary.usage.output_tokens, Some(6));

    let anthropic_text = sse(&[
        (
            "message_start",
            json!({"type": "message_start", "message": {"role": "assistant", "content": [], "usage": {"input_tokens": 2}}}),
        ),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
        ),
        (
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "สวัสดี"}}),
        ),
        (
            "content_block_stop",
            json!({"type": "content_block_stop", "index": 0}),
        ),
        (
            "message_delta",
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 3}}),
        ),
        ("message_stop", json!({"type": "message_stop"})),
    ]);
    let mut parser = text_parser(ApiProtocol::AnthropicMessages);
    let mut deltas = Vec::new();
    parser
        .feed(&anthropic_text, &stop, &mut |d| {
            deltas.push(d.to_owned());
            Ok(())
        })
        .unwrap();
    assert_eq!(deltas, vec!["สวัสดี".to_string()]);
    assert_eq!(parser.finish().unwrap().text.as_deref(), Some("สวัสดี"));

    let mut ollama_raw = Vec::new();
    for chunk in [
        json!({"choices": [{"index": 0, "delta": {"role": "assistant", "content": "local "}, "finish_reason": null}]}),
        json!({"choices": [{"index": 0, "delta": {"content": "stream"}, "finish_reason": "stop"}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 4, "completion_tokens": 2, "total_tokens": 6}}),
    ] {
        ollama_raw.extend_from_slice(format!("data: {chunk}\n\n").as_bytes());
    }
    ollama_raw.extend_from_slice(b"data: [DONE]\n\n");
    let mut parser = text_parser(ApiProtocol::OpenAiChatCompletions);
    let mut deltas = Vec::new();
    for chunk in ollama_raw.chunks(8) {
        parser
            .feed(chunk, &stop, &mut |d| {
                deltas.push(d.to_owned());
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(deltas.concat(), "local stream");
    let summary = parser.finish().unwrap();
    assert_eq!(summary.text.as_deref(), Some("local stream"));
    assert_eq!(summary.usage.total(), Some(6));

    let mut tool_raw = Vec::new();
    for chunk in [
        json!({"choices": [{"index": 0, "delta": {"tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": "orbit_step", "arguments": "{\"operation\":\"an"}}]}, "finish_reason": null}]}),
        json!({"choices": [{"index": 0, "delta": {"tool_calls": [{"index": 0, "function": {"arguments": "swer\",\"text\":\"ok\"}"}}]}, "finish_reason": "tool_calls"}]}),
    ] {
        tool_raw.extend_from_slice(format!("data: {chunk}\n\n").as_bytes());
    }
    tool_raw.extend_from_slice(b"data: [DONE]\n\n");
    let mut parser = structured_parser(ApiProtocol::OpenAiChatCompletions);
    let events = parser.feed_events(&tool_raw, &stop).unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, ProviderEvent::CompletedProposal(_)))
            .count(),
        1
    );
    let summary = parser.finish().unwrap();
    assert_eq!(summary.proposal.unwrap().arguments_json, args);
    assert_eq!(summary.finish, FinishReason::ToolCall);
}

#[test]
fn streaming_rejects_malformed_duplicate_missing_unexpected_oversized_and_refused_data() {
    let stop = StopToken::default();
    let args = r#"{"operation":"answer","text":"ok"}"#;
    let run =
        |parser: &mut StreamParser, bytes: &[u8]| -> Result<Vec<ProviderEvent>, ProviderError> {
            parser.feed_events(bytes, &stop)
        };

    // Duplicate tool calls at item.added.
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    let dup = sse(&[
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "a", "name": "orbit_step", "arguments": ""}}),
        ),
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 1, "item": {"type": "function_call", "id": "b", "name": "orbit_step", "arguments": ""}}),
        ),
    ]);
    assert!(matches!(
        run(&mut p, &dup),
        Err(ProviderError::MalformedOutput(_))
    ));
    assert!(p.finish().is_err());

    // Empty arguments / wrong name / unexpected item type.
    for item in [
        json!({"type": "function_call", "id": "a", "name": "other", "arguments": ""}),
        json!({"type": "custom_tool_call", "id": "a"}),
        json!({"type": "web_search_call", "id": "a"}),
    ] {
        let mut p = structured_parser(ApiProtocol::OpenAiResponses);
        let bytes = sse(&[(
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": item}),
        )]);
        assert!(matches!(
            run(&mut p, &bytes),
            Err(ProviderError::MalformedOutput(_))
        ));
        assert!(p.finish().is_err());
    }

    // Missing tool call: a message in structured mode is rejected, no proposal.
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    let missing = sse(&[
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "m", "role": "assistant", "content": []}}),
        ),
        (
            "response.output_text.delta",
            json!({"type": "response.output_text.delta", "item_id": "m", "output_index": 0, "content_index": 0, "delta": "not a tool call"}),
        ),
    ]);
    assert!(run(&mut p, &missing).is_err());
    assert!(p.finish().is_err());

    // Malformed and schema-invalid accumulated arguments never emit a proposal.
    for bad_args in ["{\"operation\":\"answer\"", r#"{"operation":"answer"}"#] {
        let mut p = structured_parser(ApiProtocol::OpenAiResponses);
        let added = sse(&[
            (
                "response.output_item.added",
                json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "fc", "name": "orbit_step", "arguments": ""}}),
            ),
            (
                "response.function_call_arguments.delta",
                json!({"type": "response.function_call_arguments.delta", "item_id": "fc", "output_index": 0, "delta": bad_args}),
            ),
        ]);
        assert!(run(&mut p, &added)
            .unwrap()
            .iter()
            .all(|e| !matches!(e, ProviderEvent::CompletedProposal(_))));
        let completed = sse(&[("response.completed", openai_completed(bad_args))]);
        assert!(run(&mut p, &completed).is_err());
        assert!(p.finish().is_err());
    }

    // Terminal errors: incomplete, failed, rate limit, refusal, unexpected event.
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    assert_eq!(
        run(
            &mut p,
            &sse(&[(
                "response.incomplete",
                json!({"type": "response.incomplete", "response": {"status": "incomplete"}})
            )])
        )
        .unwrap_err(),
        ProviderError::Incomplete
    );
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    assert_eq!(
        run(
            &mut p,
            &sse(&[(
                "response.failed",
                json!({"type": "response.failed", "response": {"status": "failed"}})
            )])
        )
        .unwrap_err(),
        ProviderError::ProviderFailed
    );
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    assert_eq!(run(&mut p, &sse(&[("error", json!({"type": "error", "error": {"code": "rate_limit_exceeded", "message": "SECRET_CANARY server text"}}))])).unwrap_err(), ProviderError::RateLimited);
    let mut p = text_parser(ApiProtocol::OpenAiResponses);
    assert_eq!(
        run(
            &mut p,
            &sse(&[(
                "response.refusal.delta",
                json!({"type": "response.refusal.delta", "delta": "SECRET_CANARY refusal"})
            )])
        )
        .unwrap_err(),
        ProviderError::Refused
    );
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    assert!(matches!(
        run(
            &mut p,
            &sse(&[(
                "response.unknown_event",
                json!({"type": "response.unknown_event"})
            )])
        ),
        Err(ProviderError::MalformedOutput(_))
    ));

    // Truncated event, missing terminal, and data after terminal all fail without a proposal.
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    let truncated =
        b"event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\"}\n";
    // The unterminated SSE event is only complete once EOF shows it is missing its boundary.
    let _ = run(&mut p, truncated);
    assert!(p.finish().is_err());
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    let no_terminal = sse(&[
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "fc", "name": "orbit_step", "arguments": ""}}),
        ),
        (
            "response.function_call_arguments.delta",
            json!({"type": "response.function_call_arguments.delta", "item_id": "fc", "output_index": 0, "delta": args}),
        ),
    ]);
    run(&mut p, &no_terminal).unwrap();
    assert!(p.finish().is_err());
    let mut p = structured_parser(ApiProtocol::OpenAiResponses);
    let mut both = sse(&[
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "fc", "name": "orbit_step", "arguments": ""}}),
        ),
        (
            "response.function_call_arguments.delta",
            json!({"type": "response.function_call_arguments.delta", "item_id": "fc", "output_index": 0, "delta": args}),
        ),
    ]);
    both.extend_from_slice(&sse(&[("response.completed", openai_completed(args))]));
    both.extend_from_slice(&sse(&[("response.completed", openai_completed(args))]));
    assert!(run(&mut p, &both).is_err());
    assert!(p.finish().is_err());

    // Oversized event/line and oversized accumulated arguments are bounded.
    let limits = StreamLimits {
        max_event_bytes: 64,
        ..StreamLimits::default()
    };
    let mut p = StreamParser::new(ApiProtocol::OpenAiResponses, ReplyMode::Text, limits);
    let big = sse(&[(
        "response.output_text.delta",
        json!({"type": "response.output_text.delta", "delta": "x".repeat(200)}),
    )]);
    assert_eq!(
        run(&mut p, &big).unwrap_err(),
        ProviderError::ResponseTooLarge
    );
    let limits = StreamLimits {
        max_tool_arguments_bytes: 16,
        ..StreamLimits::default()
    };
    let mut p = StreamParser::with_schema(
        ApiProtocol::OpenAiResponses,
        ReplyMode::StructuredStep,
        step_schema(),
        limits,
    );
    let too_long = sse(&[
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "fc", "name": "orbit_step", "arguments": ""}}),
        ),
        (
            "response.function_call_arguments.delta",
            json!({"type": "response.function_call_arguments.delta", "item_id": "fc", "output_index": 0, "delta": args}),
        ),
    ]);
    assert_eq!(
        run(&mut p, &too_long).unwrap_err(),
        ProviderError::ResponseTooLarge
    );

    // Anthropic: refusal, incomplete stop, duplicate block, malformed tool JSON.
    let mut p = text_parser(ApiProtocol::AnthropicMessages);
    let refusal = sse(&[
        (
            "message_start",
            json!({"type": "message_start", "message": {"role": "assistant", "content": []}}),
        ),
        (
            "message_delta",
            json!({"type": "message_delta", "delta": {"stop_reason": "refusal"}}),
        ),
        ("message_stop", json!({"type": "message_stop"})),
    ]);
    assert_eq!(run(&mut p, &refusal).unwrap_err(), ProviderError::Refused);
    let mut p = structured_parser(ApiProtocol::AnthropicMessages);
    let two_blocks = sse(&[
        (
            "message_start",
            json!({"type": "message_start", "message": {"role": "assistant", "content": []}}),
        ),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "t1", "name": "orbit_step", "input": {}}}),
        ),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "t2", "name": "orbit_step", "input": {}}}),
        ),
    ]);
    assert!(run(&mut p, &two_blocks).is_err());
    let mut p = structured_parser(ApiProtocol::AnthropicMessages);
    let partial = sse(&[
        (
            "message_start",
            json!({"type": "message_start", "message": {"role": "assistant", "content": []}}),
        ),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "t1", "name": "orbit_step", "input": {}}}),
        ),
        (
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"operation\":"}}),
        ),
        (
            "content_block_stop",
            json!({"type": "content_block_stop", "index": 0}),
        ),
        (
            "message_delta",
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}}),
        ),
        ("message_stop", json!({"type": "message_stop"})),
    ]);
    assert!(run(&mut p, &partial).is_err());

    // Ollama Chat Completions: missing [DONE], double call index, text in tool mode, length finish.
    let mut p = text_parser(ApiProtocol::OpenAiChatCompletions);
    let no_done = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"partial\"},\"finish_reason\":\"stop\"}]}\n\n";
    run(&mut p, no_done).unwrap();
    assert!(p.finish().is_err());
    let mut p = structured_parser(ApiProtocol::OpenAiChatCompletions);
    let two_calls = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"orbit_step\",\"arguments\":\"{\"}},{\"index\":1,\"function\":{\"name\":\"orbit_step\",\"arguments\":\"{}\"}}]}}]}\n\ndata: [DONE]\n\n";
    assert!(run(&mut p, two_calls).is_err());
    let mut p = structured_parser(ApiProtocol::OpenAiChatCompletions);
    let text_in_tool =
        b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"text\"}}]}\n\ndata: [DONE]\n\n";
    assert!(run(&mut p, text_in_tool).is_err());
    let mut p = text_parser(ApiProtocol::OpenAiChatCompletions);
    let length = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"cut\"},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n";
    assert!(run(&mut p, length).is_err());
}

#[test]
fn cancel_before_send_during_stream_and_callback_rejection_drop_late_results() {
    let schema = step_schema();
    let args = r#"{"operation":"answer","text":"ok"}"#;
    let stop = StopToken::default();
    stop.request_stop();
    let pulled = Cell::new(0usize);
    let chunks = std::iter::from_fn(|| {
        pulled.set(pulled.get() + 1);
        Some(Ok(sse(&[("response.completed", openai_completed(args))])))
    });
    let mut parser = structured_parser(ApiProtocol::OpenAiResponses);
    let result = drive_stream(&mut parser, chunks, &stop, &mut |_| Ok(()));
    assert_eq!(result.unwrap_err(), ProviderError::Cancelled);
    assert_eq!(
        pulled.get(),
        0,
        "cancel before send must not pull a network chunk"
    );
    assert!(parser.finish().is_err());

    // Cancel while the stream is pending; a late completion must not emit a proposal.
    let partial = sse(&[
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "fc", "name": "orbit_step", "arguments": ""}}),
        ),
        (
            "response.function_call_arguments.delta",
            json!({"type": "response.function_call_arguments.delta", "item_id": "fc", "output_index": 0, "delta": "{\"operation\":\"answer\""}),
        ),
    ]);
    let late = sse(&[
        (
            "response.function_call_arguments.delta",
            json!({"type": "response.function_call_arguments.delta", "item_id": "fc", "output_index": 0, "delta": ",\"text\":\"ok\"}"}),
        ),
        ("response.completed", openai_completed(args)),
    ]);
    let stop = StopToken::default();
    let mut parser = StreamParser::with_schema(
        ApiProtocol::OpenAiResponses,
        ReplyMode::StructuredStep,
        schema.clone(),
        StreamLimits::default(),
    );
    let early = parser.feed(&partial, &stop, &mut |_| Ok(())).unwrap();
    assert!(early.is_empty());
    stop.request_stop();
    assert_eq!(
        parser.feed(&late, &stop, &mut |_| Ok(())).unwrap_err(),
        ProviderError::Cancelled
    );
    assert_eq!(parser.finish().unwrap_err(), ProviderError::Cancelled);
    // Even if called after cancellation, the parser stays failed and emits nothing.
    assert_eq!(
        parser.feed_events(&late, &stop).unwrap_err(),
        ProviderError::Cancelled
    );

    // Stop requested by a concurrent event between chunks: the late chunk is not parsed.
    let stop = StopToken::default();
    let mut parser = StreamParser::with_schema(
        ApiProtocol::OpenAiResponses,
        ReplyMode::StructuredStep,
        schema.clone(),
        StreamLimits::default(),
    );
    let mut calls = 0usize;
    let chunks = std::iter::from_fn(|| {
        calls += 1;
        if calls == 1 {
            Some(Ok(partial.clone()))
        } else {
            stop.request_stop();
            Some(Ok(late.clone()))
        }
    });
    let mut deltas = Vec::new();
    let result = drive_stream(&mut parser, chunks, &stop, &mut |d| {
        deltas.push(d.to_owned());
        Ok(())
    });
    assert_eq!(result.unwrap_err(), ProviderError::Cancelled);
    assert!(deltas.is_empty());
    assert!(parser.finish().is_err());

    // A display callback failure stops the stream and never yields a proposal.
    let stop = StopToken::default();
    let mut parser = text_parser(ApiProtocol::OpenAiResponses);
    let stream = sse(&[
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "m", "role": "assistant", "content": []}}),
        ),
        (
            "response.output_text.delta",
            json!({"type": "response.output_text.delta", "item_id": "m", "output_index": 0, "content_index": 0, "delta": "first"}),
        ),
    ]);
    let err = parser
        .feed(&stream, &stop, &mut |_| Err("display rejected"))
        .unwrap_err();
    assert_eq!(err, ProviderError::DeltaRejected("display rejected"));
    assert!(parser.finish().is_err());

    // Unknown delivery / timeout is explicit and yields no proposal.
    let stop = StopToken::default();
    let mut parser = structured_parser(ApiProtocol::OpenAiResponses);
    let chunks = vec![Ok(partial.clone()), Err(ProviderError::Timeout)];
    let result = drive_stream(&mut parser, chunks, &stop, &mut |_| Ok(()));
    assert_eq!(result.unwrap_err(), ProviderError::Timeout);
    let unknown = drive_stream(&mut parser, std::iter::empty(), &stop, &mut |_| Ok(()));
    assert_eq!(unknown.unwrap_err(), ProviderError::Timeout);
    assert!(parser.finish().is_err());
}

#[test]
fn stale_delivery_stamp_is_dropped_by_contract() {
    let expected = DeliveryStamp {
        session: 1,
        job: 2,
        intent: 3,
        observation: 4,
        epoch: 5,
    };
    let current = Tagged {
        stamp: expected,
        value: "validated-proposal",
    };
    assert_eq!(
        accept_if_current(&expected, &current),
        Some(&"validated-proposal")
    );
    for mutate in [
        |s: &mut DeliveryStamp| s.session += 1,
        |s: &mut DeliveryStamp| s.job += 1,
        |s: &mut DeliveryStamp| s.intent += 1,
        |s: &mut DeliveryStamp| s.observation += 1,
        |s: &mut DeliveryStamp| s.epoch += 1,
        |s: &mut DeliveryStamp| s.intent -= 1,
    ] {
        let mut stale = current.clone();
        mutate(&mut stale.stamp);
        assert_eq!(accept_if_current(&expected, &stale), None);
    }
    assert!(!expected.is_current(&DeliveryStamp::default()));
}

#[test]
fn budgets_cover_calls_steps_tokens_time_bytes_cost_and_unknown_usage() {
    let limits = BudgetLimits::default();
    assert_eq!(limits.max_calls, 6);
    assert_eq!(limits.max_steps, 6);
    assert_eq!(limits.max_tokens, 24_000);
    assert_eq!(limits.max_elapsed_ms, 180_000);
    assert_eq!(limits.max_prompt_bytes, 8192);
    assert_eq!(limits.max_image_base64_bytes, 5_000_000);
    assert_eq!(limits.max_response_bytes, 1_048_576);
    assert_eq!(limits.max_estimated_cost_micros, None);

    let ok = UsageSnapshot::default();
    assert_eq!(preflight_budget(&limits, &ok, 4, 0, false, None), Ok(()));
    let cases = [
        (
            UsageSnapshot {
                calls: 6,
                ..Default::default()
            },
            4usize,
            0usize,
            false,
            BudgetKind::Calls,
        ),
        (
            UsageSnapshot {
                steps: 6,
                ..Default::default()
            },
            4,
            0,
            true,
            BudgetKind::Steps,
        ),
        (
            UsageSnapshot {
                calls: 1,
                tokens: Some(24_000),
                ..Default::default()
            },
            4,
            0,
            false,
            BudgetKind::Tokens,
        ),
        (
            UsageSnapshot {
                elapsed_ms: 180_000,
                ..Default::default()
            },
            4,
            0,
            false,
            BudgetKind::Elapsed,
        ),
        (
            UsageSnapshot::default(),
            8193,
            0,
            false,
            BudgetKind::PromptBytes,
        ),
        (
            UsageSnapshot::default(),
            4,
            5_000_001,
            false,
            BudgetKind::ImageBytes,
        ),
        (
            UsageSnapshot {
                in_flight_calls: 1,
                ..Default::default()
            },
            4,
            0,
            false,
            BudgetKind::InFlight,
        ),
    ];
    for (used, prompt, image, step, expected) in cases {
        assert_eq!(
            preflight_budget(&limits, &used, prompt, image, step, None),
            Err(expected)
        );
    }
    let cost_limits = BudgetLimits {
        max_estimated_cost_micros: Some(1_000),
        ..BudgetLimits::default()
    };
    let known_cost = UsageSnapshot {
        calls: 1,
        estimated_cost_micros: Some(900),
        ..Default::default()
    };
    assert_eq!(
        preflight_budget(&cost_limits, &known_cost, 4, 0, false, Some(101)),
        Err(BudgetKind::Cost)
    );
    assert_eq!(
        preflight_budget(&cost_limits, &known_cost, 4, 0, false, Some(100)),
        Ok(())
    );
    assert_eq!(
        preflight_budget(&cost_limits, &known_cost, 4, 0, false, None),
        Err(BudgetKind::Cost)
    );
    let unknown_cost = UsageSnapshot {
        calls: 1,
        ..Default::default()
    };
    assert_eq!(
        preflight_budget(&cost_limits, &unknown_cost, 4, 0, false, Some(1)),
        Err(BudgetKind::Cost)
    );

    let pricing = TokenPricing {
        input_micros_per_million_tokens: 100_000,
        output_micros_per_million_tokens: 500_000,
    };
    let usage = TokenUsage::from_counts(Some(2_000_000), Some(1_000_000));
    assert_eq!(usage.total(), Some(3_000_000));
    assert_eq!(estimate_cost_micros(Some(pricing), &usage), Some(700_000));
    assert_eq!(estimate_cost_micros(None, &usage), None);
    assert_eq!(
        estimate_cost_micros(Some(pricing), &TokenUsage::unknown()),
        None
    );
    assert_eq!(
        estimate_cost_micros(Some(pricing), &TokenUsage::from_counts(None, Some(5))),
        None
    );
    assert_eq!(
        estimate_cost_micros(Some(pricing), &TokenUsage::from_total(None, None, Some(10))),
        None
    );
    let rough = pricing.rough_in_flight_micros(4_000, 1_000).unwrap();
    assert_eq!(rough, 100 + 500);
    assert!(TokenUsage::unknown().total().is_none());
    assert!(!TokenUsage::unknown().is_known());
    assert!(usage.is_known());
    assert_eq!(
        TokenUsage::from_counts(Some(u64::MAX), Some(1)).total(),
        None
    );
    assert_eq!(
        TokenPricing {
            input_micros_per_million_tokens: u64::MAX,
            output_micros_per_million_tokens: u64::MAX
        }
        .estimate_micros(&TokenUsage::from_counts(Some(u64::MAX), Some(u64::MAX))),
        None
    );
    let snapshot = UsageSnapshot {
        calls: 2,
        steps: 1,
        tokens: None,
        input_tokens: None,
        output_tokens: None,
        elapsed_ms: 1234,
        estimated_cost_micros: None,
        unknown_usage: true,
        uncertain_calls: 1,
        in_flight_calls: 0,
        in_flight_estimated_cost_micros: None,
        bytes_sent: 12,
        bytes_received: 34,
    };
    assert!(snapshot.unknown_usage);
    assert!(snapshot.tokens.is_none());
    assert_eq!(snapshot.elapsed_ms, 1234);
    assert_eq!(BudgetKind::Calls.label(), "call budget");
}

#[test]
fn capability_registry_separates_features_and_invalidates_on_binding_changes() {
    let provider = ProviderId("openai".into());
    let model = ModelId("gpt-6-luna".into());
    let key = ReadinessKey::new(
        "openai",
        "gpt-6-luna",
        OPENAI_RESPONSES_ENDPOINT,
        "account-a",
        7,
        11,
    );
    let mut registry = CapabilityRegistry::new();
    for feature in [
        ProviderFeature::Metadata,
        ProviderFeature::Text,
        ProviderFeature::Vision,
        ProviderFeature::StructuredStep,
        ProviderFeature::Streaming,
    ] {
        let report = registry.record(
            &key,
            feature,
            CapabilityStatus::Verified,
            Some("mock probe fixture"),
        );
        assert_eq!(report.status, CapabilityStatus::Verified);
        assert_eq!(
            registry.report(&key, feature).status,
            CapabilityStatus::Verified
        );
    }
    for feature in [
        ProviderFeature::AudioInput,
        ProviderFeature::AudioOutput,
        ProviderFeature::VideoInput,
    ] {
        let report = registry.report(&key, feature);
        assert_eq!(report.status, CapabilityStatus::Unverified);
        assert_eq!(report.detail, None);
    }
    let check = registry.check(&key, &[ProviderFeature::Text, ProviderFeature::Vision]);
    assert_eq!(check.outcome, CapabilityOutcome::RequirementsMet);
    assert_eq!(check.findings.len(), 2);
    assert_eq!(
        registry.gate_completion(&key, ReplyMode::Text, true, false),
        Ok(())
    );
    assert_eq!(
        registry.gate_completion(&key, ReplyMode::StructuredStep, true, true),
        Ok(())
    );
    let decision = registry.transport_for(&key, true);
    assert_eq!(decision.mode, TransportMode::Streaming);
    assert_eq!(decision.notice, None);

    // Missing binding / changed session has no inherited readiness.
    let other_session = ReadinessKey {
        session: 12,
        ..key.clone()
    };
    assert_eq!(
        registry.gate_completion(&other_session, ReplyMode::Text, false, false),
        Err(ProviderError::CapabilityUnverified(ProviderFeature::Text))
    );
    assert_eq!(
        registry.transport_for(&other_session, true).mode,
        TransportMode::NonStreaming
    );
    assert!(registry
        .transport_for(&other_session, true)
        .notice
        .is_some());

    // Separate purposes never share readiness with the task model (ASR/TTS voice lane).
    let speech = key.with_purpose(ServicePurpose::SpeechToText);
    assert_eq!(
        registry.report(&speech, ProviderFeature::Text).status,
        CapabilityStatus::Unverified
    );
    assert_eq!(
        registry.report(&speech, ProviderFeature::AudioInput).status,
        CapabilityStatus::Unverified
    );

    // Provider, model, endpoint, account and credential changes all start unverified.
    for changed in [
        ReadinessKey {
            provider: ProviderId("anthropic".into()),
            ..key.clone()
        },
        ReadinessKey {
            model: ModelId("gpt-6.1-terra".into()),
            ..key.clone()
        },
        ReadinessKey {
            endpoint: "https://api.openai.com/v1/chat/completions".into(),
            ..key.clone()
        },
        ReadinessKey {
            account: "account-b".into(),
            ..key.clone()
        },
        ReadinessKey {
            credential_revision: 8,
            ..key.clone()
        },
        ReadinessKey {
            session: 13,
            ..key.clone()
        },
    ] {
        assert_eq!(
            registry.gate_completion(&changed, ReplyMode::Text, false, false),
            Err(ProviderError::CapabilityUnverified(ProviderFeature::Text))
        );
    }

    // Recording under changed endpoint/account/credential clears readiness for old bindings too.
    for replacement in [
        ReadinessKey {
            endpoint: "https://api.openai.com/v1/responses?alternate=1".into(),
            ..key.clone()
        },
        ReadinessKey {
            account: "account-rotated".into(),
            ..key.clone()
        },
        ReadinessKey {
            credential_revision: 9,
            ..key.clone()
        },
    ] {
        let mut r = registry.clone();
        r.record(
            &replacement,
            ProviderFeature::Text,
            CapabilityStatus::Verified,
            None,
        );
        assert_eq!(
            r.report(&key, ProviderFeature::Text).status,
            CapabilityStatus::Unverified
        );
        assert_eq!(
            r.report(&replacement, ProviderFeature::Vision).status,
            CapabilityStatus::Unverified
        );
        assert_eq!(
            r.report(&replacement, ProviderFeature::Text).status,
            CapabilityStatus::Verified
        );
    }

    // Vision/tool gating is explicit and unknown image input blocks image-bearing requests.
    let mut r = CapabilityRegistry::new();
    r.record(
        &key,
        ProviderFeature::Text,
        CapabilityStatus::Verified,
        None,
    );
    assert_eq!(
        r.gate_completion(&key, ReplyMode::Text, true, false),
        Err(ProviderError::CapabilityUnverified(ProviderFeature::Vision))
    );
    assert_eq!(
        r.gate_completion(&key, ReplyMode::StructuredStep, false, true),
        Err(ProviderError::CapabilityUnverified(
            ProviderFeature::StructuredStep
        ))
    );
    assert_eq!(
        r.transport_for(&key, true).mode,
        TransportMode::NonStreaming
    );
    assert_eq!(
        r.transport_for(&key, true).notice,
        Some(STREAMING_UNVERIFIED_NOTICE)
    );
    assert_eq!(r.transport_for(&key, false).notice, None);
    r.record(
        &key,
        ProviderFeature::Vision,
        CapabilityStatus::Unsupported,
        Some("fixture unsupported"),
    );
    assert_eq!(
        r.check(&key, &[ProviderFeature::Text, ProviderFeature::Vision])
            .outcome,
        CapabilityOutcome::Unsupported
    );
    r.record(
        &key,
        ProviderFeature::Vision,
        CapabilityStatus::Unverified,
        Some("conflict fixture"),
    );
    assert_eq!(
        r.report(&key, ProviderFeature::Vision).status,
        CapabilityStatus::Unverified
    );
    assert!(r.report(&key, ProviderFeature::Vision).detail.is_some());
    // Consistent duplicate reports keep their status and first detail.
    let dup_key = ReadinessKey::new(
        "openai",
        "gpt-6-luna",
        OPENAI_RESPONSES_ENDPOINT,
        "dup",
        1,
        1,
    );
    let mut r = CapabilityRegistry::new();
    r.record(
        &dup_key,
        ProviderFeature::Text,
        CapabilityStatus::Verified,
        Some("first"),
    );
    r.record(
        &dup_key,
        ProviderFeature::Text,
        CapabilityStatus::Verified,
        Some("second"),
    );
    let report = r.report(&dup_key, ProviderFeature::Text);
    assert_eq!(report.status, CapabilityStatus::Verified);
    assert_eq!(report.detail.as_deref(), Some("first"));
    let event = ProviderEvent::Capability(report);
    assert!(matches!(event, ProviderEvent::Capability(_)));
    r.invalidate_session(1);
    assert_eq!(
        r.report(&dup_key, ProviderFeature::Text).status,
        CapabilityStatus::Unverified
    );
    r.record(
        &dup_key,
        ProviderFeature::Text,
        CapabilityStatus::Verified,
        None,
    );
    r.invalidate_provider(&ProviderId("openai".into()));
    assert_eq!(
        r.report(&dup_key, ProviderFeature::Text).status,
        CapabilityStatus::Unverified
    );
    let _ = (provider, model);

    // Transport selection never silently promotes unverified streaming or switches models.
    assert_eq!(
        select_transport(true, true),
        TransportDecision {
            mode: TransportMode::Streaming,
            notice: None
        }
    );
    assert_eq!(
        select_transport(false, true),
        TransportDecision {
            mode: TransportMode::NonStreaming,
            notice: None
        }
    );
    let fallback = select_transport(true, false);
    assert_eq!(fallback.mode, TransportMode::NonStreaming);
    assert_eq!(fallback.notice, Some(STREAMING_UNVERIFIED_NOTICE));
    assert!(TransportMode::Streaming.label().contains("streaming"));
    assert!(TransportMode::NonStreaming
        .label()
        .contains("non-streaming"));
}

#[test]
fn go_public_catalog_metadata_is_per_model_and_inference_stays_blocked() {
    let catalog = json!({
        "object": "list",
        "data": [
            {
                "id": "deepseek-v4.1-flash",
                "object": "model",
                "owned_by": "opencode",
                "name": "DeepSeek V4.1 Flash 1214",
                "recommended_api": "chat-completions",
                "modalities": {"input": ["text", "image/jpeg", "image/png"], "output": ["text"]},
                "capabilities": {
                    "tools": {"supported": true},
                    "reasoning": {"supported": true, "effort": ["low", "high", "max"]}
                },
                "api": {"chat-completions": {"base_url": "https://opencode.ai/inference/go/openai/v1"}},
                "go": {"training": false, "zdr": true, "monthly_usage": {"go": 100}}
            },
            {
                "id": "gpt-6-luna",
                "object": "model",
                "owned_by": "opencode",
                "name": "GPT-6 Luna",
                "recommended_api": "responses",
                "modalities": {"input": ["text", "image/png"], "output": ["text"]},
                "capabilities": {"tools": {"supported": true}},
                "api": {"responses": {"base_url": "https://opencode.ai/inference/go/openai/v1"}},
                "go": {"training": false, "zdr": false}
            },
            {
                "id": "text-only-fixture",
                "object": "model",
                "name": "Text Only Fixture",
                "recommended_api": "chat-completions",
                "modalities": {"input": ["text"], "output": ["text"]},
                "capabilities": {"tools": {"supported": false}},
                "api": {"chat-completions": {"base_url": "https://untrusted.example/v1"}}
            }
        ]
    });
    let models = parse_go_catalog(&catalog).unwrap();
    assert_eq!(models.len(), 3);
    let deepseek = &models[0];
    assert_eq!(deepseek.id, "deepseek-v4.1-flash");
    assert_eq!(deepseek.name, "DeepSeek V4.1 Flash 1214");
    assert_eq!(
        deepseek.recommended_api.as_deref(),
        Some("chat-completions")
    );
    assert_eq!(
        deepseek.advertised_endpoint().as_deref(),
        Some("https://opencode.ai/inference/go/openai/v1/chat/completions")
    );
    assert!(deepseek.exact_endpoint_trusted);
    assert!(deepseek.tools_advertised);
    assert!(deepseek.supports_image_png_advertised());
    assert_eq!(
        deepseek.reasoning_efforts_advertised,
        vec!["low", "high", "max"]
    );
    assert_eq!(deepseek.training_advertised, Some(false));
    assert_eq!(deepseek.zdr_advertised, Some(true));
    assert_eq!(deepseek.monthly_usage_go, Some(100));
    let luna = &models[1];
    assert_eq!(luna.recommended_api.as_deref(), Some("responses"));
    assert_eq!(
        luna.advertised_endpoint().as_deref(),
        Some("https://opencode.ai/inference/go/openai/v1/responses")
    );
    assert_eq!(luna.zdr_advertised, Some(false));
    let text_only = &models[2];
    assert!(!text_only.tools_advertised);
    assert!(!text_only.supports_image_png_advertised());
    assert!(!text_only.exact_endpoint_trusted);
    assert_eq!(text_only.advertised_endpoint(), None);
    // Catalog data is metadata only; even advertised capabilities do not enable inference.
    assert_eq!(
        ProviderKind::OpenCodeGo.inference_policy(),
        InferencePolicy::MetadataOnlyBlocked(GO_INFERENCE_BLOCKED_REASON)
    );
    let err = plan_completion(
        ProviderKind::OpenCodeGo,
        "deepseek-v4.1-flash",
        "hi",
        None,
        &CompletionOptions::text(),
    )
    .unwrap_err();
    assert!(matches!(err, ProviderError::InferenceBlocked(_)));
    assert!(!err.to_string().contains("sk-"));
    assert!(parse_go_catalog(&json!({"object": "list"})).is_err());
    assert!(parse_go_catalog(&json!({"data": [{"name": "missing id"}]})).is_err());
    assert!(parse_go_model_metadata(&json!({"id": "bad id with spaces"})).is_err());
}

#[test]
fn each_job_attempt_gets_a_unique_opaque_provider_session_id() {
    let mut seen = std::collections::BTreeSet::new();
    for job in 1..=16u64 {
        for _ in 0..2 {
            let session = new_provider_session(ProviderKind::OpenAi, job);
            assert!(session.starts_with("orbit-openai-"));
            assert!(session.contains(&format!("{job:016x}")));
            assert!(!session.contains("sk-"));
            assert!(
                seen.insert(session),
                "session IDs must be unique per attempt"
            );
        }
    }
    let go_a = new_provider_session(ProviderKind::OpenCodeGo, 7);
    let go_b = new_provider_session(ProviderKind::OpenCodeGo, 8);
    assert!(go_a.starts_with("orbit-opencode-go-"));
    assert_ne!(go_a, go_b);
}

#[test]
fn synthetic_vision_challenge_uses_random_png_with_expected_absent_from_prompt() {
    use std::hash::{BuildHasher, RandomState};
    let seed = RandomState::new().hash_one("orbit-v2-provider-fixture");
    for seed in [seed, seed.rotate_left(17) ^ 0x9e37_79b9_7f4a_7c15, 1] {
        let challenge = synthetic_png_challenge(seed);
        assert_eq!(challenge.png[..8], [137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(challenge.expected.len(), 6);
        assert!(challenge.expected.chars().all(|c| "RGBY".contains(c)));
        assert!(!challenge.prompt.contains(&challenge.expected));
        assert!(challenge.prompt.contains("R red"));
        assert!(challenge.prompt.contains("G green"));
        assert!(challenge.prompt.contains("Y yellow"));
        let args = json!({"operation": "answer", "text": challenge.expected}).to_string();
        let response = json!({
            "status": "completed",
            "output": [{"type": "function_call", "name": "orbit_step", "arguments": args}],
            "usage": {"input_tokens": 20, "output_tokens": 8, "total_tokens": 28}
        });
        let parsed = parse_completion(
            ApiProtocol::OpenAiResponses,
            &response,
            ReplyMode::StructuredStep,
            Some(&step_schema()),
        )
        .unwrap();
        let proposal: Value =
            serde_json::from_str(&parsed.proposal.unwrap().arguments_json).unwrap();
        assert_eq!(proposal["text"], challenge.expected);
        // A fixture with a different reading must not pass the caller's oracle.
        let wrong_text = if challenge.expected.starts_with('R') {
            format!("G{}", &challenge.expected[1..])
        } else {
            format!("R{}", &challenge.expected[1..])
        };
        let wrong = json!({"operation": "answer", "text": wrong_text});
        assert_ne!(wrong["text"], challenge.expected);
    }
}

#[test]
fn fast_is_an_explicit_responses_tier_independent_of_effort() {
    for fast in [false, true] {
        for effort in [ReasoningEffort::Low, ReasoningEffort::Medium] {
            let options = CompletionOptions {
                fast,
                reasoning: Some(effort),
                ..tool_options()
            };
            let b = plan_completion(
                ProviderKind::OpenAi,
                "gpt-6.1-terra",
                "test",
                Some("QUJD"),
                &options,
            )
            .unwrap()
            .body;
            assert_eq!(b["reasoning"]["effort"], effort.as_str());
            assert_eq!(b["service_tier"], if fast { "fast" } else { "default" });
            assert_eq!(b["parallel_tool_calls"], false);
            assert_eq!(b["store"], false);
            if fast {
                for (provider, model) in [
                    (ProviderKind::OpenAi, "unverified"),
                    (ProviderKind::Anthropic, "claude-haiku-5-5"),
                    (ProviderKind::Ollama, "local"),
                ] {
                    assert!(plan_completion(provider, model, "test", None, &options).is_err());
                }
            }
        }
    }
}
