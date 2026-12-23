//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesDelete`. The soft delete is the web route's
//! (`write::trash_issue`); neither records activity (D14).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::lookup::{IDENTIFIER_RULE, not_found_since_lookup, resolve_or_no_active_workspace, team_and_issue};
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::write::trash_issue;
use crate::modules::workspaces::mcp::resolve::require_editor;

const DESCRIPTION: &str = "Permanently delete an issue. Requires `confirm: true` to prevent accidents \
     — without it the call returns an error.";

const RULES: Rules = &[
    ("identifier", IDENTIFIER_RULE),
    ("confirm", "required|boolean|in:1,true"),
];

pub struct IssuesDelete;

#[async_trait]
impl Tool for IssuesDelete {
    fn name(&self) -> &'static str {
        "issues-delete"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": { "type": "string" },
                "confirm": { "description": "Must be true to actually delete.", "type": "boolean" },
                "workspace_slug": { "type": "string" },
            },
            "type": "object",
            "required": ["identifier", "confirm"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_delete(ctx, &arguments).await)
    }
}

async fn issues_delete(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_or_no_active_workspace(ctx, arguments).await?;
    require_editor(&ws)?;
    let args = validate(&IssuesDelete, arguments)?;

    // PHP's strict `!== true && !== 1`: the validator accepts `"1"` and `1.0` as booleans too.
    let confirmed = match args.get("confirm") {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64() == Some(1),
        _ => false,
    };
    if !confirmed {
        return Err(ToolError::message("confirm must be true to delete."));
    }

    let typed = args.get("identifier").map(php_string).unwrap_or_default();
    let (_, issue) = team_and_issue(&ws, &typed).await?;
    trash_issue(&ws, &issue)
        .await
        .map_err(|error| not_found_since_lookup(error, || format!("Issue {typed} not found.")))?;

    Ok(json!({ "identifier": typed, "deleted": true }))
}
