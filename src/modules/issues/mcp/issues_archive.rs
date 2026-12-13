//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesArchive`. The write is the web route's
//! (`write::write_archived`), without the activity row PHP's tool does not write either (D14).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::lookup::{IDENTIFIER_RULE, not_found_since_lookup, resolve_or_no_active_workspace, team_and_issue};
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::write::write_archived;

const DESCRIPTION: &str = "Archive an issue (sets archived_at = now). Pass `unarchive: true` to clear \
     archived_at instead.";

const RULES: Rules = &[("identifier", IDENTIFIER_RULE), ("unarchive", "sometimes|boolean")];

pub struct IssuesArchive;

#[async_trait]
impl Tool for IssuesArchive {
    fn name(&self) -> &'static str {
        "issues-archive"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": { "type": "string" },
                "unarchive": { "description": "If true, clears archived_at instead of setting it.", "type": "boolean" },
                "workspace_slug": { "type": "string" },
            },
            "type": "object",
            "required": ["identifier"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_archive(ctx, &arguments).await)
    }
}

async fn issues_archive(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_or_no_active_workspace(ctx, arguments).await?;
    let args = validate(&IssuesArchive, arguments)?;
    let typed = args.get("identifier").map(php_string).unwrap_or_default();
    let (team, issue) = team_and_issue(&ws, &typed).await?;

    // PHP: `! empty($data['unarchive'])` (so `"0"` and `false` archive).
    let at = args.filled("unarchive").is_none().then(|| laravel::now().into());
    let issue = write_archived(&ws, &issue, at)
        .await
        .map_err(|error| not_found_since_lookup(error, || format!("Issue {typed} not found.")))?;

    Ok(json!({
        "identifier": format!("{}-{}", team.key, issue.number),
        "archived": issue.archived_at.is_some(),
    }))
}
