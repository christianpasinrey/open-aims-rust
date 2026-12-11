use async_trait::async_trait;
use serde_json::Value;

use super::validation::Rules;
use crate::models::User;

/// Who is calling a tool.
pub struct McpContext {
    pub user: User,
}

/// What a tool returns. `Error` becomes a result with `isError: true`, not a JSON-RPC error.
pub enum ToolOutput {
    Json(Value),
    Text(String),
    Error(String),
    /// Something the tool did not expect (PHP: an exception escaping `handle`): the JSON-RPC error
    /// `-32603` with PHP's generic message, revealing nothing of the cause.
    Failure,
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;

    /// `laravel/mcp` derives the title from the class name; every AIMS tool's title is its name
    /// as a headline (`cycles-list` → `Cycles List`).
    fn title(&self) -> String {
        headline(self.name())
    }

    fn description(&self) -> &'static str;

    fn input_schema(&self) -> Value;

    /// The tool's PHP `Validator::make` rules. [`Registry::new`](super::Registry::new) refuses a
    /// rule that is not ported and a rule field that is not an `inputSchema` property, and the
    /// other way round, so a tool cannot validate or read a field under a misspelled name.
    fn rules(&self) -> Rules {
        &[]
    }

    /// `inputSchema` properties the tool reads without a rule (PHP reads them with
    /// `$request->get(..)`, such as `workspace_slug`).
    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &[]
    }

    async fn call(&self, ctx: &McpContext, args: Value) -> ToolOutput;
}

fn headline(name: &str) -> String {
    name.split('-')
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}
