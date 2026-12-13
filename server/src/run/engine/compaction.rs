//! Executes bounded summary calls and commits only the final complete summary.
use std::collections::HashSet;

use super::*;
use crate::run::compaction;

/// A summary call fails when the provider sends nothing for this long. Large
/// histories need time before the first token, and a long summary streams for
/// well over a minute, so the wait restarts on every streamed event.
const AUTO_COMPACTION_IDLE_LIMIT: Duration = Duration::from_secs(60);
/// Upper bound for one summary call even while it keeps streaming.
const AUTO_COMPACTION_CALL_LIMIT: Duration = Duration::from_secs(600);

fn compaction_timeout(message: String) -> Box<crate::run::ModelCycleFailure> {
    Box::new(crate::run::ModelCycleFailure {
        failure: RunFailure::Provider(message),
        partial_text: String::new(),
        partial_reasoning: String::new(),
        usage: None,
        retryable: false,
    })
}

/// A summary that could not be produced, so nothing was replaced. Messages
/// that arrived during the attempt were appended; `checkpoint` includes them.
pub(super) struct FailedSummary {
    pub checkpoint: crate::model::CheckpointId,
    pub failure: RunFailure,
    pub usage: Option<Usage>,
}

/// Why automatic compaction ended without replacing the history.
pub(super) enum CompactionFailure {
    Summary(Box<FailedSummary>),
    /// The run must end with this outcome (cancellation, client loss, storage
    /// or protocol errors).
    Run(RunOutcome),
}

impl From<RunOutcome> for CompactionFailure {
    fn from(outcome: RunOutcome) -> Self {
        Self::Run(outcome)
    }
}

impl RunEngine {
    /// Replaces obsolete history with a summary.
    ///
    /// `preflight_estimate` is the estimated input of the full history when the
    /// preflight check triggered compaction. It enables a single summary call
    /// that reuses the conversation's cached prompt prefix. A provider overflow
    /// passes `None`: the full history is known not to fit, so only bounded
    /// batches can summarize it.
    pub(super) async fn auto_compact(
        &self,
        prepared: &PreparedRun,
        checkpoint: crate::model::CheckpointId,
        messages: &[CanonicalMessage],
        client: &mut RunPort,
        cancellation: &CancellationToken,
        preflight_estimate: Option<u64>,
    ) -> std::result::Result<(crate::model::CheckpointId, Option<Usage>), CompactionFailure> {
        let current_ids = prepared
            .initial_messages
            .iter()
            .map(|message| message.message_id.as_str())
            .collect::<HashSet<_>>();
        let (compactable, retained_request_context) = compaction::partition(messages, &current_ids);
        if compactable.is_empty() {
            let projected = crate::model::project_messages(messages)
                .map_err(|error| RunOutcome::Failed(error.into()))?;
            let message = compaction::validate_compacted(prepared, &projected)
                .err()
                .unwrap_or_else(|| {
                    "context overflow after compaction: no conversation history can be compacted"
                        .into()
                });
            return Err(RunOutcome::Failed(RunFailure::Protocol(message)).into());
        }

        emit(client, RunEvent::AutoCompactionStarted)
            .await
            .map_err(|_| client_failure())?;
        let mut pending_insertions = Vec::new();
        let mut compaction_usage = None;
        let mut last_call_index = None;
        let single_pass = match preflight_estimate {
            Some(estimate) => {
                self.single_pass_summary(
                    prepared,
                    messages,
                    estimate,
                    client,
                    cancellation,
                    &mut pending_insertions,
                    &mut compaction_usage,
                    &mut last_call_index,
                )
                .await?
            }
            None => None,
        };
        let summary_result = match single_pass {
            Some(summary) => Ok(summary),
            None => {
                self.batched_summary(
                    prepared,
                    compactable,
                    client,
                    cancellation,
                    &mut pending_insertions,
                    &mut compaction_usage,
                    &mut last_call_index,
                )
                .await?
            }
        };
        let summary = match summary_result {
            Ok(summary) => summary,
            Err(failure) => {
                // Incoming messages belong to the conversation even if summarization
                // failed. No partial summary has been committed at this point.
                let (checkpoint, _) = crate::run::messages::append_batches(
                    &self.store,
                    prepared,
                    client,
                    cancellation,
                    checkpoint,
                    pending_insertions,
                )
                .await?;
                return Err(CompactionFailure::Summary(Box::new(FailedSummary {
                    checkpoint,
                    failure,
                    usage: compaction_usage,
                })));
            }
        };
        let provider_call_index = last_call_index.expect("compaction produced a summary");
        let event_id = format!("summary:auto:{}:{provider_call_index}", prepared.run_id);
        let summary_message = CanonicalMessage {
            message_id: format!("runtime:{event_id}"),
            role: Role::User,
            origin: Origin::Runtime,
            content: MessageContent::Parts {
                parts: vec![crate::model::ContentPart::Text {
                    text: format!("<conversation_summary>\n{summary}\n</conversation_summary>"),
                }],
            },
            runtime_event_id: Some(event_id),
        };
        let mut replacement = retained_request_context.into_iter().collect::<Vec<_>>();
        replacement.push(summary_message);
        replacement.extend(prepared.initial_messages.iter().cloned());
        let projected_replacement = crate::model::project_messages(&replacement)
            .map_err(|error| RunOutcome::Failed(error.into()))?;
        compaction::validate_compacted(prepared, &projected_replacement)
            .map_err(|message| RunOutcome::Failed(RunFailure::Protocol(message)))?;
        let mut checkpoint = self
            .store
            .replace_checkpoint(
                &prepared.conversation_id,
                &prepared.run_id,
                checkpoint,
                &replacement,
            )
            .await
            .map_err(|error| RunOutcome::Failed(error.into()))?;
        let (barrier, ready) = CommitBarrier::before_continue();
        emit(
            client,
            RunEvent::MessagesCommitted(MessagesCommitted {
                checkpoint_id: checkpoint,
                tool_round_version: 0,
                cause: CommitCause::Compaction { summary },
                barrier,
            }),
        )
        .await
        .map_err(|_| client_failure())?;
        wait_for_state_ready(ready, cancellation).await?;
        emit(client, RunEvent::AutoCompactionCompleted)
            .await
            .map_err(|_| client_failure())?;
        emit(client, RunEvent::UsageSnapshot(context_usage_snapshot(0)))
            .await
            .map_err(|_| client_failure())?;
        checkpoint = crate::run::messages::append_batches(
            &self.store,
            prepared,
            client,
            cancellation,
            checkpoint,
            pending_insertions,
        )
        .await?
        .0;
        Ok((checkpoint, compaction_usage))
    }
}

/// The result of one summary provider call.
enum SummaryAttempt {
    Summary(String),
    Failed(RunFailure),
    /// An injected user message interrupted the call; repeat the same request.
    Interrupted,
}

impl RunEngine {
    /// Summarizes the full history in one call that keeps the conversation's
    /// instructions, tools, reasoning settings and history unchanged and only
    /// appends the summary instruction, so the provider serves the existing
    /// prefix from its prompt cache instead of writing a new transcript.
    ///
    /// Returns `None` when the summary does not fit or the call produces no
    /// usable summary; bounded batches then summarize the history instead.
    #[allow(clippy::too_many_arguments)]
    async fn single_pass_summary(
        &self,
        prepared: &PreparedRun,
        messages: &[CanonicalMessage],
        estimate: u64,
        client: &mut RunPort,
        cancellation: &CancellationToken,
        pending_insertions: &mut Vec<crate::run::MessageBatch>,
        usage: &mut Option<Usage>,
        last_call_index: &mut Option<u64>,
    ) -> std::result::Result<Option<String>, CompactionFailure> {
        let Some(window) = prepared.model.context_window_tokens else {
            return Ok(None);
        };
        let instruction = format!(
            "{}\n\n{}\n\n{}",
            compaction::instructions().map_err(|error| RunOutcome::Failed(error.into()))?,
            compaction::TRUST_INSTRUCTION,
            compaction::SINGLE_PASS_NOTE
        );
        let instruction_tokens = crate::model::estimate_text_tokens(&instruction)
            + crate::model::TOKENS_PER_MESSAGE_OVERHEAD;
        let configured_output = prepared.model.max_output_tokens.filter(|&limit| limit > 0);
        let Some(output_tokens) = compaction::single_pass_output_tokens(
            window,
            estimate,
            instruction_tokens,
            configured_output,
        ) else {
            tracing::info!(
                estimate,
                window,
                "single-pass summary does not fit; summarizing in batches"
            );
            return Ok(None);
        };
        // Project exactly like the model call so the history is a byte-identical
        // prefix of what the provider has already cached.
        let mut history = crate::model::project_messages(messages)
            .map_err(|error| RunOutcome::Failed(error.into()))?;
        hydrate_tool_images(&self.store, &mut history)
            .await
            .map_err(|error| RunOutcome::Failed(error.into()))?;
        history.push(crate::model::ProjectedMessage {
            message_id: compaction::INSTRUCTION_MESSAGE_ID.into(),
            role: Role::User,
            content: crate::model::ProjectedContent::Parts(vec![crate::model::ContentPart::Text {
                text: instruction,
            }]),
        });
        let request = crate::model::ModelRequest {
            prompt: prepared.prompt.clone(),
            model: crate::model::ModelSpec {
                max_output_tokens: Some(output_tokens),
                ..prepared.model.clone()
            },
            history,
        };
        loop {
            if cancellation.is_cancelled() {
                return Err(RunOutcome::Cancelled.into());
            }
            let (index, attempt) = self
                .summary_call(
                    prepared,
                    request.clone(),
                    client,
                    cancellation,
                    pending_insertions,
                    usage,
                )
                .await?;
            *last_call_index = Some(index);
            match attempt {
                SummaryAttempt::Interrupted => continue,
                SummaryAttempt::Summary(summary) => return Ok(Some(summary)),
                SummaryAttempt::Failed(failure) => {
                    tracing::warn!(
                        ?failure,
                        "single-pass summary failed; summarizing in batches"
                    );
                    return Ok(None);
                }
            }
        }
    }

    /// Summarizes obsolete history as an untrusted transcript in bounded
    /// batches, carrying the summary forward between batches.
    #[allow(clippy::too_many_arguments)]
    async fn batched_summary(
        &self,
        prepared: &PreparedRun,
        compactable: Vec<CanonicalMessage>,
        client: &mut RunPort,
        cancellation: &CancellationToken,
        pending_insertions: &mut Vec<crate::run::MessageBatch>,
        usage: &mut Option<Usage>,
        last_call_index: &mut Option<u64>,
    ) -> std::result::Result<std::result::Result<String, RunFailure>, CompactionFailure> {
        let mut history = crate::model::project_messages(&compactable)
            .map_err(|error| RunOutcome::Failed(error.into()))?;
        if !prepared.model.strip_images {
            hydrate_tool_images(&self.store, &mut history)
                .await
                .map_err(|error| RunOutcome::Failed(error.into()))?;
        }
        let mut batches = compaction::Batches::new(history, prepared.model.strip_images)
            .map_err(|error| RunOutcome::Failed(error.into()))?;
        let mut model = prepared.model.clone();
        // A lower output limit configured for the model still applies.
        let configured_output = model.max_output_tokens.filter(|&limit| limit > 0);
        model.reasoning.enabled = false;
        model.reasoning.effort = None;
        let prompt = crate::model::PromptSpec {
            instructions: format!(
                "{}\n\n{}",
                compaction::instructions().map_err(|error| RunOutcome::Failed(error.into()))?,
                compaction::TRUST_INSTRUCTION
            ),
            tools: Vec::new(),
        };
        let mut summary = String::new();
        let mut retry_history = None;
        let mut summary_window = model
            .context_window_tokens
            .unwrap_or(compaction::DEFAULT_CONTEXT_WINDOW);
        loop {
            if cancellation.is_cancelled() {
                return Err(RunOutcome::Cancelled.into());
            }
            let next = match retry_history.take() {
                Some(history) => Ok(Some(history)),
                None => batches.next(&summary, &prompt, Some(summary_window)),
            };
            let history = match next {
                Ok(Some(history)) => history,
                Ok(None) => return Ok(Ok(summary)),
                Err(message) => return Ok(Err(RunFailure::Protocol(message))),
            };
            let request = crate::model::ModelRequest {
                prompt: prompt.clone(),
                model: crate::model::ModelSpec {
                    max_output_tokens: Some(
                        configured_output
                            .unwrap_or(u64::MAX)
                            .min(compaction::output_tokens(summary_window)),
                    ),
                    ..model.clone()
                },
                history: history.clone(),
            };
            let (index, attempt) = self
                .summary_call(
                    prepared,
                    request,
                    client,
                    cancellation,
                    pending_insertions,
                    usage,
                )
                .await?;
            *last_call_index = Some(index);
            let failure = match attempt {
                SummaryAttempt::Interrupted => {
                    // An injected user message interrupts this provider call, not
                    // the compaction transaction. Retry the same source segment,
                    // then deliver the new message after the complete summary
                    // has been committed.
                    retry_history = Some(history);
                    continue;
                }
                SummaryAttempt::Summary(text) => {
                    summary = text;
                    continue;
                }
                SummaryAttempt::Failed(failure) => failure,
            };
            if compaction::is_context_overflow(&format!("{failure:?}"))
                && summary_window > compaction::output_tokens(summary_window) * 2
            {
                summary_window /= 2;
                batches.rewind(history);
                tracing::warn!(
                    summary_window,
                    "summary exceeded provider context; retrying smaller batch"
                );
                continue;
            }
            tracing::warn!(
                ?failure,
                "automatic compaction failed; preserving original history"
            );
            return Ok(Err(failure));
        }
    }

    /// Runs one summary provider call with its idle and total time limits.
    /// Messages Cursor inserts meanwhile are queued for after the commit.
    async fn summary_call(
        &self,
        prepared: &PreparedRun,
        request: crate::model::ModelRequest,
        client: &mut RunPort,
        cancellation: &CancellationToken,
        pending_insertions: &mut Vec<crate::run::MessageBatch>,
        usage: &mut Option<Usage>,
    ) -> std::result::Result<(u64, SummaryAttempt), CompactionFailure> {
        let provider_call_index = self
            .store
            .begin_provider_call(&prepared.run_id)
            .await
            .map_err(|error| RunOutcome::Failed(error.into()))?;
        let invocation = crate::model::ModelInvocation {
            call_id: format!("{}:{provider_call_index}", prepared.run_id),
            run_id: prepared.run_id.to_string(),
            conversation_id: prepared.conversation_id.to_string(),
            prompt_cache_enabled: true,
            provider_call_index,
            request,
        };
        let cycle_cancellation = cancellation.child_token();
        let (silent_events, mut discarded_events) = tokio::sync::mpsc::channel(256);
        let progress = std::sync::Arc::new(tokio::sync::Notify::new());
        let drain = {
            let progress = progress.clone();
            tokio::spawn(async move {
                while discarded_events.recv().await.is_some() {
                    progress.notify_one();
                }
            })
        };
        let mut timed_out = false;
        let mut break_messages = None;
        let cycle = {
            let cycle = consume_model_cycle(
                self.provider.stream(invocation, cycle_cancellation.clone()),
                &silent_events,
                &cycle_cancellation,
            );
            tokio::pin!(cycle);
            let idle = tokio::time::sleep(AUTO_COMPACTION_IDLE_LIMIT);
            tokio::pin!(idle);
            let call_limit = tokio::time::sleep(AUTO_COMPACTION_CALL_LIMIT);
            tokio::pin!(call_limit);
            loop {
                tokio::select! {
                    biased;
                    command = client.commands.recv() => match command {
                        Some(RunCommand::InsertMessages(insertion)) => {
                            pending_insertions.push(insertion);
                        }
                        Some(RunCommand::BreakMessages(messages)) => {
                            cycle_cancellation.cancel();
                            break_messages = Some(messages);
                            break cycle.await;
                        }
                        Some(RunCommand::Cancel) => {
                            cycle_cancellation.cancel();
                            let _ = cycle.await;
                            return Err(RunOutcome::Cancelled.into());
                        }
                        Some(RunCommand::ToolResult(_)) => {
                            cycle_cancellation.cancel();
                            let _ = cycle.await;
                            return Err(RunOutcome::Failed(RunFailure::Protocol(
                                "received a tool result while automatic compaction was running".into(),
                            ))
                            .into());
                        }
                        None => {
                            cycle_cancellation.cancel();
                            let _ = cycle.await;
                            return Err(client_failure().into());
                        }
                    },
                    result = &mut cycle => break result,
                    _ = progress.notified() => {
                        idle.as_mut().reset(
                            tokio::time::Instant::now() + AUTO_COMPACTION_IDLE_LIMIT,
                        );
                    }
                    _ = &mut idle => {
                        timed_out = true;
                        cycle_cancellation.cancel();
                        break Err(compaction_timeout(format!(
                            "automatic compaction received nothing from the model for {} seconds",
                            AUTO_COMPACTION_IDLE_LIMIT.as_secs()
                        )));
                    }
                    _ = &mut call_limit => {
                        timed_out = true;
                        cycle_cancellation.cancel();
                        break Err(compaction_timeout(format!(
                            "automatic compaction did not finish within {} seconds",
                            AUTO_COMPACTION_CALL_LIMIT.as_secs()
                        )));
                    }
                }
            }
        };
        drop(silent_events);
        let _ = drain.await;
        let cycle_usage = match &cycle {
            Ok(cycle) => cycle.usage,
            Err(failure) => failure.usage,
        };
        if let Some(cycle_usage) = cycle_usage {
            accumulate_usage(usage, cycle_usage);
        }
        if let Some(messages) = break_messages {
            pending_insertions.push(messages);
            return Ok((provider_call_index, SummaryAttempt::Interrupted));
        }
        if let Ok(cycle) = &cycle {
            if !timed_out
                && cycle.calls.is_empty()
                && cycle.finish_reason == crate::provider::FinishReason::Stop
                && !cycle.text.trim().is_empty()
            {
                return Ok((
                    provider_call_index,
                    SummaryAttempt::Summary(cycle.text.trim().to_string()),
                ));
            }
        }
        let failure = match cycle {
            Err(failure) => failure.failure,
            Ok(_) => RunFailure::Provider(
                "automatic summary was truncated, empty, or requested tools".into(),
            ),
        };
        Ok((provider_call_index, SummaryAttempt::Failed(failure)))
    }
}
