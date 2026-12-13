//! Creates, loads, and updates Conversations.
use sqlx::{Row, Sqlite, Transaction};

use crate::{
    model::{CheckpointId, Conversation, ConversationId, ModelSelection, RunId},
    Error, Result,
};

use super::{now_ms, Store};

impl Store {
    pub async fn conversation(
        &self,
        conversation_id: &ConversationId,
    ) -> Result<Option<Conversation>> {
        let row = sqlx::query(
            "SELECT current_checkpoint_id, active_run_id
             FROM conversations WHERE conversation_id = ?",
        )
        .bind(conversation_id.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|row| Conversation {
            conversation_id: conversation_id.clone(),
            current_checkpoint_id: CheckpointId(row.get(0)),
            active_run_id: row.get::<Option<String>, _>(1).map(RunId),
        }))
    }

    pub(crate) async fn ensure_conversation_tx(
        tx: &mut Transaction<'_, Sqlite>,
        conversation_id: &ConversationId,
    ) -> Result<CheckpointId> {
        sqlx::query(
            "INSERT OR IGNORE INTO conversations(conversation_id, updated_at_ms) VALUES (?, ?)",
        )
        .bind(conversation_id.as_str())
        .bind(now_ms())
        .execute(&mut **tx)
        .await?;

        let current: Option<i64> = sqlx::query_scalar(
            "SELECT current_checkpoint_id FROM conversations WHERE conversation_id = ?",
        )
        .bind(conversation_id.as_str())
        .fetch_one(&mut **tx)
        .await?;
        if let Some(current) = current {
            return Ok(CheckpointId(current));
        }

        let digest = super::checkpoints::message_digest(&[])?;
        let root = sqlx::query(
            "INSERT INTO conversation_checkpoints
             (conversation_id, parent_checkpoint_id, state_digest, created_at_ms)
             VALUES (?, NULL, ?, ?)",
        )
        .bind(conversation_id.as_str())
        .bind(digest.as_slice())
        .bind(now_ms())
        .execute(&mut **tx)
        .await?
        .last_insert_rowid();
        sqlx::query(
            "UPDATE conversations SET current_checkpoint_id = ?, updated_at_ms = ?
             WHERE conversation_id = ? AND current_checkpoint_id IS NULL",
        )
        .bind(root)
        .bind(now_ms())
        .bind(conversation_id.as_str())
        .execute(&mut **tx)
        .await?;
        Ok(CheckpointId(root))
    }

    pub(crate) async fn require_active_head_tx(
        tx: &mut Transaction<'_, Sqlite>,
        conversation_id: &ConversationId,
        run_id: &RunId,
        expected: CheckpointId,
    ) -> Result<()> {
        let row = sqlx::query(
            "SELECT current_checkpoint_id, active_run_id FROM conversations WHERE conversation_id = ?",
        )
        .bind(conversation_id.as_str())
        .fetch_optional(&mut **tx)
        .await?;
        match row {
            Some(row)
                if row.get::<Option<i64>, _>(0) == Some(expected.0)
                    && row.get::<Option<&str>, _>(1) == Some(run_id.as_str()) =>
            {
                Ok(())
            }
            _ => Err(Error::Store(format!(
                "run {run_id} no longer owns conversation {conversation_id} at checkpoint {expected}"
            ))),
        }
    }

    /// Records the model selection of a root-conversation turn. The row must
    /// already exist; a missing row is left untouched rather than created
    /// without a checkpoint.
    pub async fn save_model_selection(
        &self,
        conversation_id: &ConversationId,
        selection: &ModelSelection,
    ) -> Result<()> {
        let _write = self.writes.lock().await;
        sqlx::query(
            "UPDATE conversations
             SET selected_model_id = ?, selected_reasoning_enabled = ?,
                 selected_reasoning_effort = ?, selected_context_window_tokens = ?
             WHERE conversation_id = ?",
        )
        .bind(&selection.model_id)
        .bind(selection.reasoning_enabled)
        .bind(selection.reasoning_effort.as_deref())
        .bind(
            selection
                .context_window_tokens
                .and_then(|tokens| i64::try_from(tokens).ok())
                .filter(|&tokens| tokens > 0),
        )
        .bind(conversation_id.as_str())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn model_selection(
        &self,
        conversation_id: &ConversationId,
    ) -> Result<Option<ModelSelection>> {
        let row = sqlx::query(
            "SELECT selected_model_id, selected_reasoning_enabled,
                    selected_reasoning_effort, selected_context_window_tokens
             FROM conversations WHERE conversation_id = ?",
        )
        .bind(conversation_id.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.and_then(|row| {
            Some(ModelSelection {
                model_id: row.get::<Option<String>, _>(0)?,
                reasoning_enabled: row.get::<Option<bool>, _>(1).unwrap_or(false),
                reasoning_effort: row.get(2),
                context_window_tokens: row
                    .get::<Option<i64>, _>(3)
                    .and_then(|tokens| u64::try_from(tokens).ok()),
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn model_selection_round_trips_and_needs_an_existing_conversation() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::connect(&format!(
            "sqlite://{}",
            directory.path().join("test.db").display()
        ))
        .await
        .unwrap();
        let conversation = ConversationId::new("root");
        let selection = ModelSelection {
            model_id: "78e890cbcf00d9af".into(),
            reasoning_enabled: true,
            reasoning_effort: Some("medium".into()),
            context_window_tokens: Some(500_000),
        };

        // No row yet: saving must not create a conversation without a checkpoint.
        store
            .save_model_selection(&conversation, &selection)
            .await
            .unwrap();
        assert_eq!(store.model_selection(&conversation).await.unwrap(), None);

        let checkpoint = store.ensure_conversation(&conversation).await.unwrap();
        assert_eq!(store.model_selection(&conversation).await.unwrap(), None);
        store
            .save_model_selection(&conversation, &selection)
            .await
            .unwrap();
        assert_eq!(
            store.model_selection(&conversation).await.unwrap(),
            Some(selection)
        );

        let unset = ModelSelection {
            model_id: "other".into(),
            reasoning_enabled: false,
            reasoning_effort: None,
            context_window_tokens: None,
        };
        store
            .save_model_selection(&conversation, &unset)
            .await
            .unwrap();
        assert_eq!(
            store.model_selection(&conversation).await.unwrap(),
            Some(unset)
        );
        // Saving a selection never moves the conversation head.
        assert_eq!(
            store
                .conversation(&conversation)
                .await
                .unwrap()
                .unwrap()
                .current_checkpoint_id,
            checkpoint
        );
    }
}
