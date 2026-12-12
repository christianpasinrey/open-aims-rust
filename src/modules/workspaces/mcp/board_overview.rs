//! PHP: `App\Modules\Workspaces\Mcp\Tools\BoardOverview`.
//!
//! What a client needs to draw a workspace sidebar, in a fixed number of queries whatever the
//! workspace holds (teams, their states, the active cycles, projects, their team links and issue
//! counts, the caller's memberships: each read once with its ids batched and matched in memory).
//! The counts are those of `projects-list`: archived issues count, trashed ones and the issues of a
//! trashed project do not, and another workspace's rows are never read (the door). The only user
//! named is the caller.
//!
//! PHP lists every team and every project; here a workspace shows [`MAX_TEAMS`] teams and
//! [`MAX_PROJECTS`] projects (by name, then id), the caller's [`MAX_WORKSPACES`] workspaces, and an
//! active cycle is looked for among the [`MAX_ACTIVE_CYCLES`] newest active ones (recorded
//! deviations, `docs/framework-notes.md` "Task 3.10"). Of two cycles spanning now the one that
//! started later wins, the higher id between equal starts.

use std::collections::HashMap;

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
/// The caller's workspaces it lists. PHP lists every membership.
pub const MAX_WORKSPACES: usize = 100;
/// Active cycles read to find each team's: the newest ones first.
pub const MAX_ACTIVE_CYCLES: u64 = 1000;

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

    let teams = ws
        .query::<Team>()
        .order_by(Team::name)
        .order_by(Team::id)
        .limit(MAX_TEAMS)
        .get()
        .await?;
    let team_ids: Vec<u64> = teams.iter().map(|team| team.id).collect();
    let (mut states, mut active) = (HashMap::<u64, Vec<WorkflowState>>::new(), HashMap::<u64, Cycle>::new());
    if !teams.is_empty() {
        for state in ws
            .query::<WorkflowState>()
            .filter(WorkflowState::team_id.is_in(team_ids.clone()))
            .order_by(WorkflowState::position)
            .order_by(WorkflowState::id)
            .get()
            .await?
        {
            states.entry(state.team_id).or_default().push(state);
        }
        let now = laravel::now().timestamp();
        // Newest start first, so the first one of a team is the one that wins.
        for cycle in ws
            .query::<Cycle>()
            .filter(
                Cycle::team_id.is_in(team_ids)
                    & Cycle::completed_at.is_null()
                    & Cycle::starts_at.le(now)
                    & Cycle::ends_at.ge(now),
            )
            .order_by(Cycle::starts_at.desc())
            .order_by(Cycle::id.desc())
            .limit(MAX_ACTIVE_CYCLES)
            .get()
            .await?
        {
            active.entry(cycle.team_id).or_insert(cycle);
        }
    }

    let projects = ws
        .query::<Project>()
        .order_by(Project::name)
        .order_by(Project::id)
        .limit(MAX_PROJECTS)
        .get()
        .await?;
    let project_ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let counts = issue_counts(&ws, &project_ids, Archived::Included).await?;
    let team_keys = teams_by_project(&ws, &project_ids).await?;

    let reachable = available_workspaces(ctx).await?;

    Ok(json!({
        "workspace": { "id": workspace.id, "name": workspace.name, "slug": workspace.slug },
        "me": { "id": ctx.user.id, "name": ctx.user.name, "email": ctx.user.email },
        "workspaces": reachable.iter().take(MAX_WORKSPACES).map(|other| json!({
            "slug": other.slug,
            "name": other.name,
            "is_active": other.id == workspace.id,
        })).collect::<Vec<_>>(),
        "teams": teams.iter().map(|team| json!({
            "id": team.id,
            "key": team.key,
            "name": team.name,
            "color": team.color,
            "icon": team.icon,
            "states": states.get(&team.id).map_or_else(Vec::new, |own| own.iter().map(|state| json!({
                "id": state.id,
                "name": state.name,
                "type": state.kind,
                "color": state.color,
                "position": state.position,
            })).collect()),
            "active_cycle": active.get(&team.id).map(|cycle| json!({
                "number": cycle.number,
                "name": cycle.name,
                "starts_at": iso8601(&cycle.starts_at),
                "ends_at": iso8601(&cycle.ends_at),
            })),
        })).collect::<Vec<_>>(),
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
    }))
}
