//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesTransition`. The write goes through `write::save_update`,
//! the function the web route and `issues-update` use: stamps, milestone rule, activity, one
//! transaction.

use async_trait::async_trait;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::identifier;
use crate::modules::issues::models::Issue;
use crate::modules::issues::write::{IssueEdit, save_update};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Convenience over issues.update — transition an issue to a state by name \
     (case-insensitive). Auto-sets started_at/completed_at/canceled_at.";

const RULES: Rules = &[
    ("identifier", r"required|string|regex:/^[A-Za-z]+-\d+$/"),
    ("to", "required|string|max:64"),
];

pub struct IssuesTransition;

#[async_trait]
impl Tool for IssuesTransition {
    fn name(&self) -> &'static str {
        "issues-transition"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": { "description": "Issue id (e.g. \"LAM-275\").", "type": "string" },
                "to": {
                    "description": "Target state name (e.g. \"Todo\", \"In Progress\", \"Done\").",
                    "type": "string",
                },
                "workspace_slug": { "type": "string" },
            },
            "type": "object",
            "required": ["identifier", "to"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_transition(ctx, &arguments).await)
    }
}

async fn issues_transition(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    // PHP answers every workspace failure with this one text, as `issues-list` does.
    let ws = match resolve_workspace(ctx, workspace_slug(arguments)?).await {
        Err(ToolError::Message(_)) => return Err(ToolError::message("No active workspace.")),
        other => other?,
    };
    let args = validate(&IssuesTransition, arguments)?;

    let raw_identifier = args.get("identifier").map(php_string).unwrap_or_default();
    let (key, number) = identifier::parse(&raw_identifier)
        .ok_or_else(|| ToolError::failed("the identifier rule admitted a malformed identifier"))?;
    let Some(team) = ws.query::<Team>().filter(Team::key.eq(&key)).first().await? else {
        return Err(ToolError::message(format!("Team '{key}' not found.")));
    };

    let to = args.get("to").map(php_string).unwrap_or_default();
    let Some(state) = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id) & WorkflowState::name.eq(&to))
        .order_by(WorkflowState::id)
        .first()
        .await?
    else {
        let available = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::team_id.eq(team.id))
            .order_by(WorkflowState::position)
            .order_by(WorkflowState::id)
            .pluck(WorkflowState::name)
            .await?;
        return Err(ToolError::message(format!(
            "State '{to}' not found. Available: {}",
            available.join(", ")
        )));
    };

    let Some(issue) = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?
    else {
        return Err(ToolError::message(format!("Issue {raw_identifier} not found.")));
    };

    let edit = IssueEdit {
        workflow_state_id: Sometimes::Present(state.id),
        ..IssueEdit::default()
    };
    save_update(&ws, &issue, edit, Some(&state), None).await?;

    Ok(json!({
        "identifier": format!("{}-{}", team.key, issue.number),
        "state": state.name,
        "state_type": state.kind,
    }))
}
