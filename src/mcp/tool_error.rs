use laravel::validation::InvalidInput;
use serde_json::Value;

use super::ToolOutput;

/// Why a tool call did not produce its JSON result.
#[derive(Debug)]
pub enum ToolError {
    /// PHP's `Response::error($message)` (or a validation failure): the client sees the text with
    /// `isError: true`.
    Message(String),
    /// Anything PHP lets escape the tool: a database error, a type error, a broken invariant, a
    /// `WorkspaceViolation` from the door. The client gets JSON-RPC `-32603` and nothing of the cause.
    Failed(laravel::Error),
}

impl ToolError {
    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    /// A failure PHP would have thrown, described for the log only.
    pub fn failed(reason: impl Into<String>) -> Self {
        Self::Failed(laravel::Error::msg(reason.into()))
    }

    /// A rule the shared write functions refuse (a validation error or a `409`), as the text the
    /// client reads; anything else is a failure.
    pub fn refusal(error: laravel::Error) -> Self {
        if let Some(invalid) = error.downcast_ref::<InvalidInput>() {
            return Self::Message(invalid.errors().values().flatten().next().cloned().unwrap_or_default());
        }
        if error.status() == 409 {
            return Self::Message(error.to_string());
        }
        Self::Failed(error)
    }

    /// The tool's result: its JSON, the error as `isError: true`, or the JSON-RPC failure.
    pub fn output(result: Result<Value, Self>) -> ToolOutput {
        match result {
            Ok(value) => ToolOutput::Json(value),
            Err(Self::Message(message)) => ToolOutput::Error(message),
            Err(Self::Failed(error)) => {
                tracing::error!(%error, "MCP tool failed");
                ToolOutput::Failure
            }
        }
    }
}

impl From<laravel::Error> for ToolError {
    fn from(error: laravel::Error) -> Self {
        Self::Failed(error)
    }
}
