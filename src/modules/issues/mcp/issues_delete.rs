//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesDelete`. The soft delete is the web route's
//! (`write::trash_issue`); neither records activity (D14).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::lookup::{Guess, IDENTIFIER_RULE, QUERY_RULE, confirmed, named_issue, not_found_since_lookup};
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::write::trash_issue;
use crate::modules::workspaces::mcp::resolve::{require_editor, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Move an issue to the trash (soft delete; it can be restored from the web trash). \
     Two steps on purpose, so a misheard voice command never deletes anything: a call without `confirm: true` \
     deletes NOTHING and returns which issue would go — read it back to the user and ask. Only then call again \
     with the exact `identifier` and `confirm: true`. An issue found by `query` (title words) is never deleted in \
     that same call. Prefer `issues-archive` when the user just wants it out of the way.";

const RULES: Rules = &[
    ("identifier", IDENTIFIER_RULE),
    ("query", QUERY_RULE),
    ("confirm", "sometimes|boolean"),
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
                "identifier": {
                    "description": "Exact issue id (e.g. \"LAM-275\"). Required to actually delete.",
                    "type": "string",
                },
                "query": {
                    "description": "Words from the issue title — only previews which issue would be deleted.",
                    "type": "string",
                },
                "confirm": {
                    "description": "true only after the user confirmed the issue read back by a first call without it.",
                    "type": "boolean",
                },
                "workspace_slug": { "type": "string" },
            },
            "type": "object",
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
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&IssuesDelete, arguments)?;

    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();
    if named.by_title || !confirmed(&args) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been deleted. :issue would go to the trash. Confirm it with the user and repeat with identifier: “:identifier” and confirm: true.",
            issue = named.label(),
            identifier = identifier
        )));
    }

    trash_issue(&ws, &named.issue)
        .await
        .map_err(|error| not_found_since_lookup(error, || format!("Issue {identifier} not found.")))?;

    Ok(json!({
        "summary": laravel::lang::get!(
            ":issue is in the trash. It can be restored from the web.",
            issue = named.label()
        ),
        "identifier": identifier,
        "deleted": true,
    }))
}
