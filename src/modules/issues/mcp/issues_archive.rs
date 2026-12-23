//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesArchive`. The write is the web route's
//! (`write::set_archived`), with its activity row (the fork's; PHP's tool wrote none, D14).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::lookup::{Guess, IDENTIFIER_RULE, QUERY_DESCRIPTION, QUERY_RULE, named_issue, not_found_since_lookup};
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::write::set_archived;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Archive an issue (sets archived_at = now; it disappears from lists). Reversible: \
     pass `unarchive: true` with the identifier to bring it back. Find the issue by `identifier` (LAM-275) or \
     `query` (title words); read back the identifier and title it returns.";

const RULES: Rules = &[
    ("identifier", IDENTIFIER_RULE),
    ("query", QUERY_RULE),
    ("unarchive", "sometimes|boolean"),
];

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
                "identifier": {
                    "description": "Issue id (e.g. \"LAM-275\"). Needed to unarchive: archived issues are not \
                                    found by title.",
                    "type": "string",
                },
                "query": { "description": QUERY_DESCRIPTION, "type": "string" },
                "unarchive": { "description": "If true, clears archived_at instead of setting it.", "type": "boolean" },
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
        ToolError::output(issues_archive(ctx, &arguments).await)
    }
}

async fn issues_archive(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesArchive, arguments)?;
    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();

    // PHP: `! empty($data['unarchive'])` (so `"0"` and `false` archive).
    let archive = args.filled("unarchive").is_none();
    if named.issue.archived_at.is_some() == archive {
        return Err(ToolError::message(if archive {
            laravel::lang::get!(
                ":identifier is already archived. Nothing has changed.",
                identifier = identifier
            )
        } else {
            laravel::lang::get!(
                ":identifier is already active. Nothing has changed.",
                identifier = identifier
            )
        }));
    }
    let issue = set_archived(&ws, &named.issue, archive.then(|| laravel::now().into()))
        .await
        .map_err(|error| not_found_since_lookup(error, || format!("Issue {identifier} not found.")))?;

    Ok(json!({
        "summary": if archive {
            laravel::lang::get!(
                ":issue archived. To undo it: issues-archive with identifier :identifier and unarchive: true.",
                issue = named.label(),
                identifier = identifier
            )
        } else {
            laravel::lang::get!(":issue is active again.", issue = named.label())
        },
        "identifier": identifier,
        "title": issue.title,
        "archived": issue.archived_at.is_some(),
    }))
}
