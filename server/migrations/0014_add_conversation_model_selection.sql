-- The model selection Cursor sent for the latest root-conversation Run.
-- Subagent Runs of the same model inherit its reasoning and context, because
-- Cursor starts a subagent from the model ID alone and otherwise falls back to
-- the catalog's default variant. NULL means no root Run has recorded one yet.
ALTER TABLE conversations ADD COLUMN selected_model_id TEXT;
ALTER TABLE conversations ADD COLUMN selected_reasoning_enabled INTEGER
    CHECK (selected_reasoning_enabled IN (0, 1));
ALTER TABLE conversations ADD COLUMN selected_reasoning_effort TEXT;
ALTER TABLE conversations ADD COLUMN selected_context_window_tokens INTEGER
    CHECK (selected_context_window_tokens > 0);
