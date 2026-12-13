//! Checks Issue #337 reasoning parameters at the actual provider HTTP boundary.
//! Cursor requests are synthetic; these tests do not validate Cursor's UI labels.
#[path = "support/fixtures.rs"]
mod fixtures;

use std::{sync::Arc, time::Duration};

use axum::{routing::post, Json, Router};
use cursor_server::{
    cursor::{
        prompting::{PromptAssets, PromptCompiler},
        protocol::{connect, proto::agent::v1 as pb},
        TransportCommand, TransportRegistry,
    },
    model::{ConversationId, ModelConfigInput, OPENAI_CHAT_ENDPOINT, OPENAI_RESPONSES_ENDPOINT},
    network::NetworkClients,
    plugin::{PluginRegistry, PluginRuntime},
    provider::ProviderRouter,
    store::Store,
};
use prost::Message;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;

#[tokio::test]
async fn subagent_reasoning_reaches_openai_chat_without_using_display_labels() {
    check_reasoning(OPENAI_CHAT_ENDPOINT).await;
}

#[tokio::test]
async fn subagent_reasoning_reaches_responses_without_using_display_labels() {
    check_reasoning(OPENAI_RESPONSES_ENDPOINT).await;
}

struct Harness {
    registry: TransportRegistry,
    store: Store,
    requests: UnboundedReceiver<Value>,
    address: std::net::SocketAddr,
    server: tokio::task::JoinHandle<()>,
    _directory: tempfile::TempDir,
}

async fn harness(endpoint: &'static str) -> Harness {
    let (captured, requests) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        endpoint,
        post(move |Json(body): Json<Value>| {
            let captured = captured.clone();
            async move {
                captured.send(body).unwrap();
                let response = if endpoint == OPENAI_CHAT_ENDPOINT {
                    "data: {\"choices\":[{\"delta\":{\"content\":\"DONE\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"
                } else {
                    "data: {\"type\":\"response.output_text.delta\",\"output_index\":0,\"content_index\":0,\"delta\":\"DONE\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{}}\n\n"
                };
                ([("content-type", "text/event-stream")], response)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let (directory, store) = fixtures::temp_store().await;
    let plugins = PluginRegistry::managed(
        store.clone(),
        PluginRuntime::managed().unwrap(),
        "test".into(),
    )
    .unwrap();
    let provider = ProviderRouter::new(
        store.clone(),
        plugins,
        NetworkClients::new(store.clone()),
        Duration::from_secs(5),
        Duration::from_secs(5),
    );
    let registry = TransportRegistry::new(
        store.clone(),
        Arc::new(provider),
        PromptCompiler::new(PromptAssets::embedded().unwrap()),
    );
    Harness {
        registry,
        store,
        requests,
        address,
        server,
        _directory: directory,
    }
}

impl Harness {
    async fn model(&self, label: &str, endpoint: &str, configured: &str) -> String {
        let input: ModelConfigInput = serde_json::from_value(json!({
            "display_name":label,
            "type":"openai", "base_url":format!("http://{}/v1", self.address),
            "api_key":"test-only", "tooltip_data":"fixture", "model_id":"gpt-test",
            "openai_endpoint":endpoint, "reasoning_effort":configured
        }))
        .unwrap();
        self.store.create_model(&input).await.unwrap().model_hash
    }

    /// Runs one Cursor request to completion and returns the provider body.
    async fn run(&mut self, key: &str, request: pb::AgentRunRequest) -> Value {
        let handle = self.registry.get_or_create(key).await.unwrap();
        let mut output = handle.subscribe();
        handle
            .command(TransportCommand::Append {
                seqno: 0,
                message: Box::new(pb::AgentClientMessage {
                    message: Some(pb::agent_client_message::Message::RunRequest(request)),
                }),
            })
            .await
            .unwrap();
        let mut seqno = 1;
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(5), output.recv())
                .await
                .unwrap()
                .expect("Run finishes with EndStream");
            let (flags, payload) = connect::decode_frames(&frame).unwrap().pop().unwrap();
            if flags & connect::END_STREAM_FLAG != 0 {
                assert_eq!(payload.as_ref(), b"{}", "provider request must succeed");
                break;
            }
            if let Some(pb::agent_server_message::Message::KvServerMessage(kv)) =
                pb::AgentServerMessage::decode(payload).unwrap().message
            {
                handle
                    .command(TransportCommand::Append {
                        seqno,
                        message: Box::new(pb::AgentClientMessage {
                            message: Some(pb::agent_client_message::Message::KvClientMessage(
                                pb::KvClientMessage {
                                    id: kv.id,
                                    message: Some(pb::kv_client_message::Message::SetBlobResult(
                                        pb::SetBlobResult::default(),
                                    )),
                                },
                            )),
                        }),
                    })
                    .await
                    .unwrap();
                seqno += 1;
            }
        }
        let body = self.requests.try_recv().expect("one actual HTTP request");
        assert!(
            self.requests.try_recv().is_err(),
            "no duplicate provider request"
        );
        body
    }

    async fn shutdown(self) {
        self.registry.shutdown().await;
        self.server.abort();
    }
}

fn request(
    id: &str,
    model_hash: &str,
    parameters: &[(&str, &str)],
    subagent: Option<&str>,
    parent: Option<&str>,
) -> pb::AgentRunRequest {
    pb::AgentRunRequest {
        conversation_id: Some(id.into()),
        run_id: Some(id.into()),
        subagent_type_name: subagent.map(Into::into),
        conversation_group_id: parent.map(Into::into),
        model_details: Some(pb::ModelDetails {
            model_id: model_hash.into(),
            display_name: "Untrusted display label Max".into(),
            ..Default::default()
        }),
        requested_model: Some(pb::RequestedModel {
            model_id: model_hash.into(),
            max_mode: true,
            parameters: parameters
                .iter()
                .map(|(id, value)| pb::requested_model::ModelParameterValue {
                    id: (*id).into(),
                    value: (*value).into(),
                })
                .collect(),
            ..Default::default()
        }),
        action: Some(pb::ConversationAction {
            action: Some(pb::conversation_action::Action::UserMessageAction(
                pb::UserMessageAction {
                    user_message: Some(pb::UserMessage {
                        message_id: format!("user-{id}"),
                        text: "Reply DONE".into(),
                        mode: pb::AgentMode::Agent as i32,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn effort<'a>(endpoint: &str, body: &'a Value) -> Option<&'a Value> {
    if endpoint == OPENAI_CHAT_ENDPOINT {
        body.get("reasoning_effort")
    } else {
        body.pointer("/reasoning/effort")
    }
}

async fn check_reasoning(endpoint: &'static str) {
    let mut harness = harness(endpoint).await;
    // The child request is authoritative when no parent conversation is
    // linked. Display labels must not silently replace its explicit High
    // selection.
    for (index, (child, requested, configured, expected)) in [
        (false, Some("max"), "low", Some("max")),
        (true, Some("high"), "low", Some("high")),
        (true, Some("max"), "low", Some("max")),
        (true, None, "medium", Some("medium")),
        (true, Some("max"), "none", None),
    ]
    .into_iter()
    .enumerate()
    {
        let model = harness
            .model(
                &format!("Configured label High {index}"),
                endpoint,
                configured,
            )
            .await;
        let id = format!("reasoning-{index}");
        let parameters = requested
            .map(|effort| vec![("reasoning", effort)])
            .unwrap_or_default();
        let body = harness
            .run(
                &id,
                request(
                    &id,
                    &model,
                    &parameters,
                    child.then_some("generalPurpose"),
                    None,
                ),
            )
            .await;
        assert_eq!(body["model"], "gpt-test");
        assert_eq!(
            effort(endpoint, &body),
            expected.map(Value::from).as_ref(),
            "{body}"
        );
        if expected.is_none() && endpoint == OPENAI_RESPONSES_ENDPOINT {
            assert!(body.get("reasoning").is_none(), "{body}");
        }
    }
    harness.shutdown().await;
}

#[tokio::test]
async fn subagent_inherits_the_parent_conversation_selection_of_the_same_model() {
    let endpoint = OPENAI_CHAT_ENDPOINT;
    let mut harness = harness(endpoint).await;
    let model = harness.model("Opus", endpoint, "low").await;

    let parent = harness
        .run(
            "parent",
            request(
                "parent",
                &model,
                &[("reasoning", "medium"), ("context", "500k")],
                None,
                None,
            ),
        )
        .await;
    assert_eq!(effort(endpoint, &parent), Some(&json!("medium")));
    let saved = harness
        .store
        .model_selection(&ConversationId::new("parent"))
        .await
        .unwrap()
        .expect("root turn records its selection");
    assert_eq!(saved.model_id, model);
    assert_eq!(saved.reasoning_effort.as_deref(), Some("medium"));
    assert_eq!(saved.context_window_tokens, Some(500_000));

    // Cursor starts the subagent with the catalog default variant.
    let child = harness
        .run(
            "child",
            request(
                "child",
                &model,
                &[("reasoning", "high"), ("context", "200k")],
                Some("generalPurpose"),
                Some("parent"),
            ),
        )
        .await;
    assert_eq!(effort(endpoint, &child), Some(&json!("medium")), "{child}");
    // A subagent never records a selection of its own.
    assert_eq!(
        harness
            .store
            .model_selection(&ConversationId::new("child"))
            .await
            .unwrap(),
        None
    );

    // An unknown parent leaves the subagent request authoritative.
    let orphan = harness
        .run(
            "orphan",
            request(
                "orphan",
                &model,
                &[("reasoning", "high")],
                Some("generalPurpose"),
                Some("missing-parent"),
            ),
        )
        .await;
    assert_eq!(effort(endpoint, &orphan), Some(&json!("high")), "{orphan}");

    // A subagent running a different model keeps its own request.
    let other = harness.model("Sonnet", endpoint, "low").await;
    let different = harness
        .run(
            "different",
            request(
                "different",
                &other,
                &[("reasoning", "high")],
                Some("generalPurpose"),
                Some("parent"),
            ),
        )
        .await;
    assert_eq!(
        effort(endpoint, &different),
        Some(&json!("high")),
        "{different}"
    );
    harness.shutdown().await;
}
