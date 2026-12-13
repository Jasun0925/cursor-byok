//! Automatic compaction reuses the cached conversation prefix when it fits.
use super::*;

fn registry(
    store: cursor_server::store::Store,
    provider: &fake_provider::FakeProvider,
) -> TransportRegistry {
    let assets =
        PromptAssets::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("prompt/cursor"))
            .unwrap();
    TransportRegistry::new(
        store,
        Arc::new(provider.clone()),
        PromptCompiler::new(assets),
    )
}

fn json<T: serde::Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value).unwrap()
}

fn is_summary_instruction(request: &cursor_server::model::ModelRequest) -> bool {
    request
        .history
        .last()
        .is_some_and(|message| message.message_id == "compaction:instruction")
}

/// Runs a first turn, records its provider usage as `first_input` context
/// tokens of a 200K window the way the provider router does, then runs a
/// second turn that must compact.
async fn two_turns(
    conversation: &str,
    first_input: u64,
    provider: &fake_provider::FakeProvider,
) -> Output {
    let (_directory, store) = fixtures::temp_store().await;
    let model = store
        .create_model(&windowed_model(conversation, Some(200_000)))
        .await
        .unwrap();
    let registry = registry(store.clone(), provider);
    let first = run(
        &registry,
        &format!("{conversation}-1"),
        user_request(conversation, "u1", "ORIGINAL_GOAL", &model.model_hash, None),
    )
    .await;
    assert!(matches!(first.end_stream, EndStream::Success {}));
    // The fake provider bypasses call logging, which is where the preflight
    // estimate anchors on the provider's measured input.
    let call_id = format!("{conversation}-first-call");
    store
        .start_llm_call(&cursor_server::model::NewLlmCall {
            call_id: call_id.clone(),
            run_id: format!("{conversation}-1"),
            conversation_id: conversation.into(),
            provider_call_index: 0,
            model_hash: model.model_hash.clone(),
            provider_type: cursor_server::model::ProviderType::OpenAiChat,
            provider_url: "https://example.com".into(),
            request_type: cursor_server::model::ProviderType::OpenAiChat,
            request_url: "https://example.com".into(),
            model_id: conversation.into(),
            display_name: conversation.into(),
            reasoning_effort: None,
            fast: false,
            message_count: provider.requests()[0].history.len(),
            tool_count: 0,
            detailed: false,
        })
        .await
        .unwrap();
    store
        .record_llm_usage(
            &call_id,
            Usage {
                input_tokens: Some(first_input),
                context_input_tokens: Some(first_input),
                output_tokens: Some(100),
                total_tokens: Some(first_input + 100),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let second = run(
        &registry,
        &format!("{conversation}-2"),
        user_request(
            conversation,
            "u2",
            "CURRENT_REQUEST",
            &model.model_hash,
            first.checkpoints.last().cloned(),
        ),
    )
    .await;
    assert!(
        matches!(second.end_stream, EndStream::Success {}),
        "{:?}",
        second.end_stream
    );
    assert_eq!(second.summary_started, 1);
    assert_eq!(second.summary_completed, 1);
    second
}

#[tokio::test]
async fn summary_that_fits_reuses_the_cached_prompt_tools_reasoning_and_history() {
    let provider = fake_provider::FakeProvider::default();
    // 185K of a 200K window crosses the 180K budget but leaves room to summarize.
    provider.push(text_response("FIRST_ANSWER", 185_000, 100));
    provider.push(text_response(
        "SINGLE_PASS_SUMMARY of goal and progress",
        185_500,
        200,
    ));
    provider.push(text_response("continued after single pass", 3_000, 20));
    two_turns("single-pass", 185_000, &provider).await;

    let requests = provider.requests();
    assert_eq!(requests.len(), 3);
    let (previous, summary, continued) = (&requests[0], &requests[1], &requests[2]);

    // Everything the provider cached for the previous call is sent unchanged.
    assert!(!summary.prompt.tools.is_empty());
    assert_eq!(json(&summary.prompt), json(&previous.prompt));
    assert_eq!(
        json(&summary.model.reasoning),
        json(&previous.model.reasoning)
    );
    assert_eq!(
        json(&summary.history[..previous.history.len()]),
        json(&previous.history)
    );
    // Only the summary instruction is appended after the current history.
    assert!(is_summary_instruction(summary));
    let instruction = json(summary.history.last().unwrap());
    assert!(instruction.contains("automatic context compaction"));
    assert!(instruction.contains("Do not call tools"));
    let output = summary.model.max_output_tokens.unwrap();
    assert!((8_192..=32_768).contains(&output), "{output}");

    // The continuation carries the summary instead of the replaced history.
    let history = json(&continued.history);
    assert!(history.contains("<conversation_summary>"));
    assert!(history.contains("SINGLE_PASS_SUMMARY"));
    assert!(history.contains("CURRENT_REQUEST"));
    assert!(!history.contains("FIRST_ANSWER"));
    assert_eq!(json(&continued.prompt), json(&previous.prompt));
}

#[tokio::test]
async fn single_pass_that_calls_a_tool_falls_back_to_batches_without_running_it() {
    let provider = fake_provider::FakeProvider::default();
    provider.push(text_response("FIRST_ANSWER", 185_000, 100));
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "summary-tool-call".into(),
        },
        ModelEvent::ToolCallStart {
            index: 0,
            call_id: "call-1".into(),
            name: "Read".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: "{\"path\":\"/tmp/a\"}".into(),
        },
        ModelEvent::ToolCallEnd { index: 0 },
        ModelEvent::Done(FinishReason::ToolUse),
    ]);
    provider.push(text_response("BATCH_SUMMARY of goal", 20_000, 50));
    provider.push(text_response("continued after batch", 3_000, 20));
    two_turns("single-pass-tool", 185_000, &provider).await;

    let requests = provider.requests();
    assert_eq!(requests.len(), 4);
    assert!(is_summary_instruction(&requests[1]));
    assert!(!requests[1].prompt.tools.is_empty());
    // The batch summary sends an untrusted transcript without tools.
    assert!(is_summary_instruction(&requests[2]));
    assert!(requests[2].prompt.tools.is_empty());
    let history = json(&requests[3].history);
    assert!(history.contains("BATCH_SUMMARY"));
    assert!(!history.contains("FIRST_ANSWER"));
}

#[tokio::test]
async fn history_without_room_for_a_summary_goes_straight_to_batches() {
    let provider = fake_provider::FakeProvider::default();
    // 195K of a 200K window leaves less than the 8K a summary needs.
    provider.push(text_response("FIRST_ANSWER", 195_000, 100));
    provider.push(text_response("BATCH_SUMMARY of goal", 20_000, 50));
    provider.push(text_response("continued after batch", 3_000, 20));
    two_turns("single-pass-full", 195_000, &provider).await;

    let requests = provider.requests();
    assert_eq!(requests.len(), 3);
    assert!(is_summary_instruction(&requests[1]));
    assert!(requests[1].prompt.tools.is_empty());
    assert!(json(&requests[2].history).contains("BATCH_SUMMARY"));
}
