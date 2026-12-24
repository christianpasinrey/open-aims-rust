//! PHP: `App\Modules\Cycles\Mcp\Tools\CyclesGet`.
//!
//! A fixed number of queries whatever the cycle holds: the team, the cycle, the counts, its issues, then the
//! states, teams and people of exactly those issues, each in one query. Archived and trashed issues
//! are left out. The progress and the assignee groups cover every issue of the cycle; the list holds at most
//! [`MAX_ISSUES`](super::MAX_ISSUES) of them, in PHP's order (`sort_order`, `number`; the id breaks the ties PHP
//! leaves open), and `issues_truncated: true` is added when it was cut. People are shown only while they are members (decision D46): an assignee who left is
//! not named, and their issues join the single "Unassigned" group.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::{current_cycle, named_team};
use super::{MAX_ISSUES, cycle_url, spans};
use crate::core::text::php_number;
use crate::mcp::validation::{Rules, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::cycles::list::date_string;
use crate::modules::cycles::lookup::cycle_by_number;
use crate::modules::issues::models::Issue;
use crate::modules::projects::lookup::{assignee_groups, percent};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "Fetch a cycle (a sprint) with everything needed for sprint review and planning in one \
     call: progress totals (total/started/completed), a per-assignee breakdown, and `issues` — the issues \
     committed to the cycle as {identifier, title, state, estimate, assignee}. Cycles are addressed as \
     (team_key, number); omit number for the CURRENT sprint (\"how is the sprint going\"), and team_key too when \
     the workspace has one team. List them with `cycles-list`. Move issues in or out with `issues-update` and its \
     `cycle_number` parameter.";

const RULES: Rules = &[
    ("team_key", "nullable|string|max:16"),
    ("number", "nullable|integer|min:1"),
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
                "team_key": { "description": "Team key (e.g. \"ENG\"). Optional when the workspace has a single team.", "type": "string" },
                "number": { "description": "Cycle (sprint) number within the team. Omit for the current sprint.", "type": "integer" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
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
        ToolError::output(Box::pin(cycles_get(ctx, &arguments)).await)
    }
}

async fn cycles_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&CyclesGet, arguments)?;
    let team = named_team(&ws, &args).await?;

    // `(int) $data['number']`: no cycle has a number past the column's.
    let cycle = match args.get("number") {
        None => current_cycle(&ws, &team).await?,
        Some(typed) => {
            let found = match u32::try_from(php_int(typed)) {
                Ok(number) => cycle_by_number(&ws, &team, number).await?,
                Err(_) => None,
            };
            found
                .ok_or_else(|| ToolError::message(format!("Cycle {} not found in {}.", php_string(typed), team.key)))?
        }
    };

    // The totals are those of every issue of the cycle (counted by the database), the list is cut at
    // MAX_ISSUES: past it `issues_truncated: true` is added.
    let of_cycle = || {
        ws.query::<Issue>()
            .filter(Issue::cycle_id.eq(cycle.id) & Issue::archived_at.is_null())
    };
    let of_kind = |kind: &str| {
        let states = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::kind.eq(kind))
            .select_column(WorkflowState::id);
        of_cycle().filter(Issue::workflow_state_id.is_in(states))
    };
    let total = of_cycle().count().await?;
    let started = of_kind("started").count().await?;
    let completed = of_kind("completed").count().await?;
    let ordered = |query: laravel::db::Builder<Issue>| {
        query
            .order_by(Issue::sort_order)
            .order_by(Issue::number)
            .order_by(Issue::id)
    };
    let issues = ordered(of_cycle()).limit(MAX_ISSUES).get().await?;
    // The groups: who each issue is assigned to, in the list's order, and who of them is done.
    let assignees = ordered(of_cycle()).pluck(Issue::assignee_user_id).await?;
    let done = ordered(of_kind("completed")).pluck(Issue::assignee_user_id).await?;
    // One read of the users: the groups' people and the listed issues' own assignees (the list and the
    // pluck are two statements, so an issue reassigned between them still names its member).
    let group_people = member_users(
        &ws,
        assignees
            .iter()
            .flatten()
            .chain(issues.iter().filter_map(|issue| issue.assignee_user_id.as_ref()))
            .copied(),
    )
    .await?;
    let groups: Vec<Value> = assignee_groups(
        assignees.iter().map(|assignee| (*assignee, 1)),
        done.iter().map(|assignee| (*assignee, 1)),
        &group_people,
    )
    .into_iter()
    .map(|group| {
        json!({
            "name": group.user.map_or("Unassigned", |user| user.name.as_str()),
            "total": group.total,
            "completed": group.completed,
        })
    })
    .collect();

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
    // Every listed issue's assignee was read with the groups' people (one read).
    let assignee = |issue: &Issue| -> Option<&User> { issue.assignee_user_id.and_then(|id| group_people.get(&id)) };

    let now = laravel::now().timestamp();
    let mut answer = json!({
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
        "assignees": groups,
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
    });
    if total > issues.len() as u64 {
        // Next to the list, before the url: only when the list was cut.
        let mut cut = serde_json::Map::new();
        for (key, value) in answer.as_object().cloned().unwrap_or_default() {
            if key == "url" {
                cut.insert("issues_truncated".to_owned(), json!(true));
            }
            cut.insert(key, value);
        }
        answer = Value::Object(cut);
    }
    Ok(answer)
}
