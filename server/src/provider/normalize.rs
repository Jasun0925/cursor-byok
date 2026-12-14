//! Normalizes provider-specific responses.
use std::sync::Arc;

use futures_util::StreamExt;
use tokio_util::sync::CancellationToken;

use crate::model::{normalize_provider_tool_call_ids, ModelInvocation};

use super::{ModelEvent, Provider, ProviderStream};

pub(super) struct NormalizedProvider {
    inner: Arc<dyn Provider>,
}

impl NormalizedProvider {
    pub(super) fn new(inner: Arc<dyn Provider>) -> Self {
        Self { inner }
    }
}

impl Provider for NormalizedProvider {
    fn stream(
        &self,
        mut invocation: ModelInvocation,
        cancellation: CancellationToken,
    ) -> ProviderStream {
        normalize_provider_tool_call_ids(&mut invocation.request.history);
        let tools: Vec<String> = invocation
            .request
            .prompt
            .tools
            .iter()
            .map(|tool| tool.name.clone())
            .collect();
        Box::pin(
            self.inner
                .stream(invocation, cancellation)
                .map(move |event| match event {
                    Ok(ModelEvent::ToolCallStart {
                        index,
                        call_id,
                        name,
                    }) => Ok(ModelEvent::ToolCallStart {
                        index,
                        call_id,
                        name: advertised_tool_name(&tools, name),
                    }),
                    other => other,
                }),
        )
    }
}

/// CLIProxyAPI's Claude cloaking offers each tool to the model as
/// `mcp__<server>__<word>_<tool>` and maps that full alias back. The model
/// sometimes drops the `mcp__<server>__` part and calls `<word>_<tool>`
/// (`banner_Read`), which arrives unmapped. Such a name resolves to the offered
/// tool it ends with; any other unknown name is kept and fails as before.
fn advertised_tool_name(tools: &[String], name: String) -> String {
    if tools.contains(&name) {
        return name;
    }
    let Some((word, tool)) = name.split_once('_') else {
        return name;
    };
    if word.is_empty() || !word.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return name;
    }
    match tools.iter().find(|offered| *offered == tool) {
        Some(offered) => {
            tracing::info!(emitted = %name, resolved = %offered, "resolved a cloaked tool alias");
            offered.clone()
        }
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::advertised_tool_name;

    fn tools() -> Vec<String> {
        [
            "Read",
            "Write",
            "StrReplace",
            "read_lints",
            "cursor-ide-browser-browser_lock",
        ]
        .map(String::from)
        .to_vec()
    }

    #[test]
    fn a_cloaked_alias_without_its_server_prefix_resolves_to_the_offered_tool() {
        let resolve = |name: &str| advertised_tool_name(&tools(), name.into());
        assert_eq!(resolve("banner_Read"), "Read");
        assert_eq!(resolve("disorder_Write"), "Write");
        assert_eq!(resolve("idle_StrReplace"), "StrReplace");
        assert_eq!(
            resolve("lens_cursor-ide-browser-browser_lock"),
            "cursor-ide-browser-browser_lock"
        );
    }

    #[test]
    fn offered_and_unrelated_names_are_unchanged() {
        let resolve = |name: &str| advertised_tool_name(&tools(), name.into());
        assert_eq!(resolve("read_lints"), "read_lints");
        assert_eq!(resolve("Read"), "Read");
        assert_eq!(resolve("Shell"), "Shell");
        assert_eq!(resolve("banner_Shell"), "banner_Shell");
        assert_eq!(resolve("Banner_Read"), "Banner_Read");
        assert_eq!(resolve("_Read"), "_Read");
        assert_eq!(
            resolve("lens_cursor-ide-browser-browser_unlock"),
            "lens_cursor-ide-browser-browser_unlock"
        );
    }
}
