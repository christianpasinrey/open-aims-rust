//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesComment`.
//!
//! The body is stored exactly as sent: PHP neither sanitises, trims nor renders it, resolves no
//! mention at write time, and writes no activity row (`read_back_comments` pins the raw HTML).
//! PHP's `CommentTelegramObserver` (`Comment::created`) would queue a Telegram message here; the
//! door's `Created<Comment>` event is the seam for it in Phase 5.

use async_trait::async_trait;
use laravel::model::Fill;
use serde_json::{Value, json};

use super::lookup::{
    Guess, IDENTIFIER_DESCRIPTION, IDENTIFIER_RULE, QUERY_DESCRIPTION, QUERY_RULE, named_issue, not_found_since_lookup,
};
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::models::Client;
use crate::modules::issues::identifier::{self, IssueCall};
use crate::modules::issues::models::{Comment, FOR_CLIENT, INTERNAL, Issue};
use crate::modules::projects::models::Project;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Post a markdown comment on an issue as the authenticated user. Comments are INTERNAL by \
     default (only the team sees them). Pass `visibility: \"client\"` only when the user explicitly wants to answer \
     or inform the client: the comment then appears in the client portal of the issue's project. Find the issue by \
     `identifier` (LAM-275) or by `query` (words of its title).";

const RULES: Rules = &[
    ("identifier", IDENTIFIER_RULE),
    ("query", QUERY_RULE),
    ("body", "required|string|max:20000"),
    ("visibility", "nullable|string|in:internal,client"),
];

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
                "identifier": { "description": IDENTIFIER_DESCRIPTION, "type": "string" },
                "query": { "description": QUERY_DESCRIPTION, "type": "string" },
                "body": { "description": "Markdown body of the comment.", "type": "string" },
                "visibility": {
                    "description": "\"internal\" (default): only the team sees it. \"client\": the client of the \
                                    issue's project sees it in the portal.",
                    "enum": ["internal", "client"],
                    "type": "string",
                },
                "workspace_slug": { "type": "string" },
            },
            "type": "object",
            "required": ["body"],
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
    visibility: String,
}

async fn issues_comment(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesComment, arguments)?;
    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();
    let visibility = args
        .filled("visibility")
        .map_or_else(|| INTERNAL.to_owned(), php_string);
    let client = if visibility == FOR_CLIENT {
        Some(reader(&ws, &named.issue, &identifier).await?)
    } else {
        None
    };

    let comment = ws
        .create(NewComment {
            issue_id: named.issue.id,
            user_id: ctx.user.id,
            parent_comment_id: None,
            body: args.get("body").map(php_string).unwrap_or_default(),
            visibility: visibility.clone(),
        })
        .await
        // The issue was read through this door just above: refused as a parent now, it is gone.
        .map_err(|error| {
            not_found_since_lookup(identifier::gone_since_read(IssueCall::Child, error), || {
                format!("Issue {identifier} not found.")
            })
        })?;

    let summary = match &client {
        Some(client) => laravel::lang::get!(
            "Comment posted on :identifier and visible to the client :client.",
            identifier = identifier,
            client = client
        ),
        None => laravel::lang::get!("Comment posted on :identifier.", identifier = identifier),
    };
    Ok(json!({
        "summary": summary,
        "comment_id": comment.id,
        "identifier": identifier,
        "title": named.issue.title,
        "visibility": visibility,
        "client": client,
    }))
}

/// The client who would read a comment on `issue`: only the one of its project, while it is not
/// archived.
async fn reader(ws: &CurrentWorkspace, issue: &Issue, identifier: &str) -> Result<String, ToolError> {
    let client_id = match issue.project_id {
        Some(id) => {
            ws.query::<Project>()
                .filter(Project::id.eq(id))
                .value(Project::client_id)
                .await?
        }
        None => None,
    };
    let client = match client_id.flatten() {
        Some(id) => ws.query::<Client>().filter(Client::id.eq(id)).first().await?,
        None => None,
    };
    let Some(client) = client else {
        return Err(ToolError::message(laravel::lang::get!(
            ":identifier is in no client's project: nobody would see it in the portal. Post it as internal.",
            identifier = identifier
        )));
    };
    if issue.archived_at.is_some() {
        return Err(ToolError::message(laravel::lang::get!(
            ":identifier is archived and the client does not see it. Unarchive it before writing to them.",
            identifier = identifier
        )));
    }
    Ok(client.display_name())
}
