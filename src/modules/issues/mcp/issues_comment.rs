//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesComment`.
//!
//! The body is stored exactly as sent: PHP neither sanitises, trims nor renders it, resolves no
//! mention at write time, and writes no activity row (`read_back_comments` pins the raw HTML).
//! PHP's `CommentTelegramObserver` (`Comment::created`) would queue a Telegram message here; the
//! door's `Created<Comment>` event is the seam for it in Phase 5.

use async_trait::async_trait;
use laravel::model::Fill;
use serde_json::{Value, json};

use super::lookup::{IDENTIFIER_RULE, not_found_since_lookup, resolve_or_no_active_workspace, team_and_issue};
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::identifier::{self, IssueCall};
use crate::modules::issues::models::Comment;

const DESCRIPTION: &str = "Post a markdown comment on an issue as the authenticated user.";

const RULES: Rules = &[("identifier", IDENTIFIER_RULE), ("body", "required|string|max:20000")];

pub struct IssuesComment;

#[async_trait]
impl Tool for IssuesComment {
    fn name(&self) -> &'static str {
        "issues-comment"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": { "type": "string" },
                "body": { "description": "Markdown body of the comment.", "type": "string" },
                "workspace_slug": { "type": "string" },
            },
            "type": "object",
            "required": ["identifier", "body"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_comment(ctx, &arguments).await)
    }
}

#[derive(Fill)]
#[fills(Comment)]
struct NewComment {
    issue_id: u64,
    user_id: u64,
    parent_comment_id: Option<u64>,
    body: String,
}

async fn issues_comment(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_or_no_active_workspace(ctx, arguments).await?;
    let args = validate(&IssuesComment, arguments)?;
    let typed = args.get("identifier").map(php_string).unwrap_or_default();
    let (team, issue) = team_and_issue(&ws, &typed).await?;

    let comment = ws
        .create(NewComment {
            issue_id: issue.id,
            user_id: ctx.user.id,
            parent_comment_id: None,
            body: args.get("body").map(php_string).unwrap_or_default(),
        })
        .await
        // The issue was read through this door just above: refused as a parent now, it is gone.
        .map_err(|error| {
            not_found_since_lookup(identifier::gone_since_read(IssueCall::Child, error), || {
                format!("Issue {typed} not found.")
            })
        })?;

    Ok(json!({
        "comment_id": comment.id,
        "identifier": format!("{}-{}", team.key, issue.number),
    }))
}
