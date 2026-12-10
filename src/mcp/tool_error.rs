use serde_json::Value;

use super::ToolOutput;

/// Why a tool call did not produce its JSON result.
#[derive(Debug)]
pub enum ToolError {
    /// PHP's `Response::error($message)`: the client sees the text with `isError: true`.
    Message(String),
    /// Anything unexpected (a database error, a broken invariant). PHP lets it escape the tool.
    Failed(laravel::Error),
}

impl ToolError {
    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    /// The tool's result: its JSON, or the error as `isError: true`.
    ///
    /// PHP answers an escaped exception with the JSON-RPC error `-32603` "Something went wrong
    /// while processing the request."; `ToolOutput` can only carry a tool error, so the same text
    /// comes back as one (see "Deliberate deviations" in `docs/framework-notes.md`).
    pub fn output(result: Result<Value, Self>) -> ToolOutput {
        match result {
            Ok(value) => ToolOutput::Json(value),
            Err(Self::Message(message)) => ToolOutput::Error(message),
            Err(Self::Failed(error)) => {
                tracing::error!(%error, "MCP tool failed");
                ToolOutput::Error("Something went wrong while processing the request.".to_owned())
            }
        }
    }
}

impl From<laravel::Error> for ToolError {
    fn from(error: laravel::Error) -> Self {
        Self::Failed(error)
    }
}
