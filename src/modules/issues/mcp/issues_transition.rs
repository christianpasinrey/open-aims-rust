//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesTransition`. The write goes through `write::save_update`,
//! the function the web route and `issues-update` use: stamps, milestone rule, activity, one
//! transaction.

use super::lookup::{self, Guess, IDENTIFIER_DESCRIPTION, IDENTIFIER_RULE, QUERY_DESCRIPTION, QUERY_RULE, named_issue};
use async_trait::async_trait;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::write::{IssueEdit, save_update};
use crate::modules::offers::gate;
use crate::modules::teams::models::WorkflowState;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Convenience over issues.update — transition an issue to a state by name \
     (case-insensitive), or by a common word for it in English or Spanish (done, hecha, en curso, \
     pendiente...). Auto-sets started_at/completed_at/canceled_at. Find the issue by `identifier` (LAM-275) or \
     `query` (title words).";

const RULES: Rules = &[
    ("identifier", IDENTIFIER_RULE),
    ("query", QUERY_RULE),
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
                "identifier": { "description": IDENTIFIER_DESCRIPTION, "type": "string" },
                "query": { "description": QUERY_DESCRIPTION, "type": "string" },
                "to": {
                    "description": "Target state name (e.g. \"Todo\", \"In Progress\", \"Done\").",
                    "type": "string",
                },
                "workspace_slug": { "type": "string" },
            },
            "type": "object",
            "required": ["to"],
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
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesTransition, arguments)?;

    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();
    let (team, issue) = (&named.team, &named.issue);

    let to = args.get("to").map(php_string).unwrap_or_default();
    let Some(state) = lookup::state(&ws, team.id, &to).await? else {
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

    let edit = IssueEdit {
        workflow_state_id: Sometimes::Present(state.id),
        ..IssueEdit::default()
    };
    if let Some(reason) = gate::refusal(&ws, issue, &edit.cycle_id, Some(&state)).await? {
        return Err(ToolError::Message(reason));
    }
    // Trashed since the lookup above (a project trash takes its issues): the lookup's answer.
    save_update(&ws, issue, edit, Some(&state), None)
        .await
        .map_err(|error| lookup::not_found_since_lookup(error, || format!("Issue {identifier} not found.")))?;

    Ok(json!({
        "summary": laravel::lang::get!(
            ":issue moves to :state.",
            issue = named.label(),
            state = state.name
        ),
        "identifier": identifier,
        "state": state.name,
        "state_type": state.kind,
    }))
}
