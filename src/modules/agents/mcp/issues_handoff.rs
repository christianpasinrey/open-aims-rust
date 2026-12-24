use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, validate};
use crate::mcp::validation::{php_string, php_trim};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::User;
use crate::modules::agents::handoff::{self, Position};
use crate::modules::issues::mcp::lookup::{
    Guess, IDENTIFIER_DESCRIPTION, IDENTIFIER_RULE, QUERY_DESCRIPTION, QUERY_RULE, named_issue, not_found_since_lookup,
};
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Pass an issue to another teammate, agent or person (e.g. the analyst finished the analysis and hands it to a developer). Reassigns it, puts it back as not started in their queue (`position` top|bottom) and posts your `note` as an internal comment: what is done, what is next, where the analysis is. Their agent is notified. To split the work into several tasks, issues-create each with `assignee` and `parent`. Issues in review or closed cannot be passed.";

const RULES: Rules = &[
    ("identifier", IDENTIFIER_RULE),
    ("query", QUERY_RULE),
    ("to", "required|string|max:255"),
    ("note", "required|string|max:10000"),
    ("position", "nullable|string|in:top,bottom"),
];

pub struct IssuesHandoff;

#[async_trait]
impl Tool for IssuesHandoff {
    fn name(&self) -> &'static str {
        "issues-handoff"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": { "description": IDENTIFIER_DESCRIPTION, "type": "string" },
                "query": { "description": QUERY_DESCRIPTION, "type": "string" },
                "to": {"description": "Agent or person name (\"Desarrollo\", \"Marco\"), email or \"me\".", "type": "string"},
                "note": {"description": "Handoff note in Spanish: what is done, what is next, links to the analysis.", "type": "string"},
                "position": {"enum": ["top", "bottom"], "description": "Where in their queue (default bottom).", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["to", "note"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(issues_handoff(ctx, &arguments)).await)
    }
}

const SHORTEST_NOTE: usize = 10;

async fn issues_handoff(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&IssuesHandoff, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let note = text("note");
    let note = php_trim(&note);
    if note.chars().count() < SHORTEST_NOTE {
        return Err(ToolError::message(laravel::lang::get!(
            "The handoff note is missing: what is done and what is next."
        )));
    }
    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();
    let to = match workspace_member(&ws, Some(&text("to")), ctx.user.id).await? {
        Ok(Some(id)) => User::find_or_fail(id).await?,
        _ => {
            return Err(ToolError::message(laravel::lang::get!(
                "“:name” is not in this workspace. See the names with agents-list.",
                name = text("to")
            )));
        }
    };
    if named.issue.assignee_user_id == Some(to.id) {
        return Err(ToolError::message(laravel::lang::get!(
            ":identifier is already theirs.",
            identifier = identifier
        )));
    }
    let position = if text("position") == "top" {
        Position::Top
    } else {
        Position::Bottom
    };
    handoff::pass(&ws, &named.issue, &ctx.user, &to, note, position)
        .await
        .map_err(|error| not_found_since_lookup(error, || format!("Issue {identifier} not found.")))?
        .map_err(|refusal| ToolError::Message(refusal.message(&identifier)))?;

    let summary = match position {
        Position::Top => laravel::lang::get!(
            ":identifier goes to :name, first in their queue.",
            identifier = identifier,
            name = to.name
        ),
        Position::Bottom => laravel::lang::get!(
            ":identifier goes to :name, at the end of their queue.",
            identifier = identifier,
            name = to.name
        ),
    };
    Ok(json!({ "identifier": identifier, "to": to.name, "summary": summary }))
}
