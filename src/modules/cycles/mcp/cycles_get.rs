//! PHP: `App\Modules\Cycles\Mcp\Tools\CyclesGet`.
//!
//! A fixed number of queries whatever the cycle holds: the team, the cycle, its issues, then the
//! states, teams and people of exactly those issues, each in one query. Archived and trashed issues
//! are left out; at most [`MAX_ISSUES`](super::MAX_ISSUES) issues are read, in PHP's order
//! (`sort_order`, `number`; the id breaks the ties PHP leaves open) and the totals are those of what
//! was read. People are shown only while they are members (decision D46): an assignee who left is
//! not named, and their issues join the single "Unassigned" group.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{Value, json};

use super::{MAX_ISSUES, cycle_url, spans, team_by_key};
use crate::core::text::php_number;
use crate::mcp::validation::{Rules, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::cycles::list::date_string;
use crate::modules::cycles::lookup::cycle_by_number;
use crate::modules::issues::models::Issue;
use crate::modules::projects::lookup::{group_by_assignee, percent};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "Fetch a cycle (a sprint) with everything needed for sprint review and planning in one \
     call: progress totals (total/started/completed), a per-assignee breakdown, and `issues` — the issues \
     committed to the cycle as {identifier, title, state, estimate, assignee}. Cycles are addressed as \
     (team_key, number); list them with `cycles-list`. Move issues in or out with `issues-update` and its \
     `cycle_number` parameter.";

const RULES: Rules = &[
    ("team_key", "required|string|max:16"),
    ("number", "required|integer|min:1"),
];

pub struct CyclesGet;

#[async_trait]
impl Tool for CyclesGet {
    fn name(&self) -> &'static str {
        "cycles-get"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team_key": { "type": "string" },
                "number": { "description": "Cycle (sprint) number within the team.", "type": "integer" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["team_key", "number"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(cycles_get(ctx, &arguments)).await)
    }
}

async fn cycles_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&CyclesGet, arguments)?;
    let team = team_by_key(&ws, &args.get("team_key").map(php_string).unwrap_or_default()).await?;

    // `(int) $data['number']`: no cycle has a number past the column's.
    let typed = args.get("number");
    let number = typed.map(php_int).and_then(|number| u32::try_from(number).ok());
    let cycle = match number {
        Some(number) => cycle_by_number(&ws, &team, number).await?,
        None => None,
    };
    let Some(cycle) = cycle else {
        return Err(ToolError::message(format!(
            "Cycle {} not found in {}.",
            typed.map(php_string).unwrap_or_default(),
            team.key
        )));
    };

    let issues = ws
        .query::<Issue>()
        .filter(Issue::cycle_id.eq(cycle.id) & Issue::archived_at.is_null())
        .order_by(Issue::sort_order)
        .order_by(Issue::number)
        .order_by(Issue::id)
        .limit(MAX_ISSUES)
        .get()
        .await?;

    let state_ids: Vec<u64> = issues.iter().map(|issue| issue.workflow_state_id).collect();
    let states: HashMap<u64, WorkflowState> = if issues.is_empty() {
        HashMap::new()
    } else {
        ws.query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(state_ids))
            .get()
            .await?
            .into_iter()
            .map(|state| (state.id, state))
            .collect()
    };
    let teams: HashMap<u64, Team> = if issues.is_empty() {
        HashMap::new()
    } else {
        ws.query::<Team>()
            .filter(Team::id.is_in(issues.iter().map(|issue| issue.team_id).collect::<Vec<_>>()))
            .get()
            .await?
            .into_iter()
            .map(|team| (team.id, team))
            .collect()
    };
    let people = member_users(&ws, issues.iter().filter_map(|issue| issue.assignee_user_id)).await?;

    let kind = |issue: &Issue| states.get(&issue.workflow_state_id).map(|state| state.kind.as_str());
    let assignee = |issue: &Issue| -> Option<&User> { issue.assignee_user_id.and_then(|id| people.get(&id)) };
    let total = issues.len() as u64;
    let completed = issues.iter().filter(|issue| kind(issue) == Some("completed")).count() as u64;
    let started = issues.iter().filter(|issue| kind(issue) == Some("started")).count() as u64;
    let groups = group_by_assignee(&issues, assignee, |issue| kind(issue) == Some("completed"));

    let now = laravel::now().timestamp();
    Ok(json!({
        "team_key": team.key,
        "number": cycle.number,
        "name": cycle.name,
        "description": cycle.description,
        "starts_at": date_string(&cycle.starts_at),
        "ends_at": date_string(&cycle.ends_at),
        "completed_at": cycle.completed_at.as_ref().map(iso8601),
        "is_current": spans(&cycle, now),
        "progress": {
            "total": total,
            "started": started,
            "completed": completed,
            "percent": percent(completed, total),
        },
        "assignees": groups.iter().map(|group| json!({
            "name": group.user.map_or("Unassigned", |user| user.name.as_str()),
            "total": group.total,
            "completed": group.completed,
        })).collect::<Vec<_>>(),
        "issues": issues.iter().map(|issue| json!({
            "identifier": format!(
                "{}-{}",
                teams.get(&issue.team_id).map_or(team.key.as_str(), |own| own.key.as_str()),
                issue.number
            ),
            "title": issue.title,
            "state": states.get(&issue.workflow_state_id).map(|state| &state.name),
            "estimate": issue.estimate.map_or(Value::Null, php_number),
            "assignee": assignee(issue).map(|user| &user.name),
        })).collect::<Vec<_>>(),
        "url": cycle_url(cycle.number, &team.key),
    }))
}
