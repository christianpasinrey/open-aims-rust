//! PHP: `App\Modules\Workspaces\Mcp\Tools\BoardOverview`.
//!
//! What a client needs to draw a workspace sidebar, in a fixed number of queries whatever the
//! workspace holds (teams, their states, the active cycles, projects, their team links and issue
//! counts, the caller's memberships: each read once with its ids batched and matched in memory).
//! The counts are those of `projects-list`: archived issues count, trashed ones and the issues of a
//! trashed project do not, and another workspace's rows are never read (the door). The only user
//! named is the caller.
//!
//! PHP lists everything; here a workspace shows [`MAX_TEAMS`] teams and [`MAX_PROJECTS`] projects (by name, then id),
//! [`MAX_STATES`] states per team and the caller's [`MAX_WORKSPACES`] workspaces, and `teams_truncated`,
//! `projects_truncated`, `workspaces_truncated` or a team's `states_truncated` (`true`) is added when a list was cut
//! (recorded deviations, `docs/framework-notes.md` "Task 3.10"). A team's active cycle is one row per team picked by
//! the database (not completed, spanning now): of two the one that started later wins, the higher id between equal
//! starts.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::resolve::{available_workspaces, resolve_workspace, workspace_slug};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::cycles::models::Cycle;
use crate::modules::projects::counts::{Archived, issue_counts};
use crate::modules::projects::lookup::percent;
use crate::modules::projects::mcp::teams_by_project;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{Team, WorkflowState};

/// Teams `board-overview` lists. PHP lists every team.
pub const MAX_TEAMS: u64 = 100;
/// Projects `board-overview` lists. PHP lists every project.
pub const MAX_PROJECTS: u64 = 500;
/// States listed per team. PHP lists every state.
pub const MAX_STATES: u64 = 100;
/// The caller's workspaces it lists. PHP lists every membership.
pub const MAX_WORKSPACES: usize = 100;

const DESCRIPTION: &str = "Everything a client needs to draw a workspace sidebar, in one call: the workspace, the \
     caller, the other workspaces the caller can switch to, every team with its workflow states (id, name, \
     type, colour, position) and its active cycle, and every project with its progress. Use `current` instead \
     when you only need to orient before a write.";

pub struct BoardOverview;

#[async_trait]
impl Tool for BoardOverview {
    fn name(&self) -> &'static str {
        "board-overview"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "workspace_slug": {
                    "description": "Workspace slug. Omit only when the caller belongs to a single workspace.",
                    "type": "string",
                },
            },
            "type": "object",
        })
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(board_overview(ctx, &arguments)).await)
    }
}

async fn board_overview(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let workspace = ws.workspace();

    // One active cycle per team, picked by the database (a window per team), so the answer does not depend on
    // how many other teams have newer open cycles: not completed, spanning now, the latest start (the higher
    // id between equal starts).
    let now = laravel::now().timestamp();
    let mut teams = ws
        .query::<Team>()
        .with(ws.related(Team::cycles).query(move |cycles| {
            cycles
                .filter(Cycle::completed_at.is_null() & Cycle::starts_at.le(now) & Cycle::ends_at.ge(now))
                .order_by(Cycle::starts_at.desc())
                .order_by(Cycle::id.desc())
                .limit(1)
        }))
        .with(ws.related(Team::states).query(|states| {
            states
                .order_by(WorkflowState::position)
                .order_by(WorkflowState::id)
                .limit(MAX_STATES + 1)
        }))
        .order_by(Team::name)
        .order_by(Team::id)
        .limit(MAX_TEAMS + 1)
        .get()
        .await?;
    let teams_truncated = teams.len() as u64 > MAX_TEAMS;
    teams.truncate(MAX_TEAMS as usize);

    let mut projects = ws
        .query::<Project>()
        .order_by(Project::name)
        .order_by(Project::id)
        .limit(MAX_PROJECTS + 1)
        .get()
        .await?;
    let projects_truncated = projects.len() as u64 > MAX_PROJECTS;
    projects.truncate(MAX_PROJECTS as usize);
    let project_ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let counts = issue_counts(&ws, &project_ids, Archived::Included).await?;
    let team_keys = teams_by_project(&ws, &project_ids).await?;

    // The caller's workspaces by name; past the bound the active one is kept in the list.
    let reachable = available_workspaces(ctx).await?;
    let workspaces_truncated = reachable.len() > MAX_WORKSPACES;
    let mut shown: Vec<_> = reachable.iter().take(MAX_WORKSPACES).collect();
    if let Some(active) = reachable.iter().find(|other| other.id == workspace.id)
        && workspaces_truncated
        && !shown.iter().any(|other| other.id == active.id)
    {
        shown.pop();
        shown.push(active);
    }

    let mut answer = json!({
        "workspace": { "id": workspace.id, "name": workspace.name, "slug": workspace.slug },
        "me": { "id": ctx.user.id, "name": ctx.user.name, "email": ctx.user.email },
        "workspaces": shown.iter().map(|other| json!({
            "slug": other.slug,
            "name": other.name,
            "is_active": other.id == workspace.id,
        })).collect::<Vec<_>>(),
        "teams": teams.iter().map(|team| {
            let mut row = json!({
                "id": team.id,
                "key": team.key,
                "name": team.name,
                "color": team.color,
                "icon": team.icon,
                "states": team.states.iter().take(MAX_STATES as usize).map(|state| json!({
                    "id": state.id,
                    "name": state.name,
                    "type": state.kind,
                    "color": state.color,
                    "position": state.position,
                })).collect::<Vec<_>>(),
                "active_cycle": team.cycles.iter().next().map(|cycle| json!({
                    "number": cycle.number,
                    "name": cycle.name,
                    "starts_at": iso8601(&cycle.starts_at),
                    "ends_at": iso8601(&cycle.ends_at),
                })),
            });
            if team.states.iter().count() as u64 > MAX_STATES {
                row["states_truncated"] = json!(true);
            }
            row
        }).collect::<Vec<_>>(),
        "projects": projects.iter().map(|project| {
            let (total, completed) = counts.get(&project.id).copied().unwrap_or((0, 0));
            json!({
                "id": project.id,
                "slug": project.slug,
                "name": project.name,
                "state": project.state,
                "color": project.color,
                "icon": project.icon,
                "team_keys": team_keys.get(&project.id).cloned().unwrap_or_default(),
                "total_issues": total,
                "completed_issues": completed,
                "progress_percent": percent(completed, total),
            })
        }).collect::<Vec<_>>(),
    });
    // A list cut at its bound says so (PHP lists everything).
    for (key, cut) in [
        ("workspaces_truncated", workspaces_truncated),
        ("teams_truncated", teams_truncated),
        ("projects_truncated", projects_truncated),
    ] {
        if cut {
            answer[key] = json!(true);
        }
    }
    Ok(answer)
}
