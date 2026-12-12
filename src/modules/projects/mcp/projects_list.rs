//! PHP: `App\Modules\Projects\Mcp\Tools\ProjectsList`.
//!
//! A fixed number of queries whatever the page holds: the projects, then the teams, plans, leads
//! and counts of exactly those projects, each in one query (decision D48). Caps, as PHP: `limit`
//! is 1 to 100 (default 50); an unknown `team` filters nothing.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::plans::mcp::plan_summary;
use crate::modules::plans::models::{PROJECT_PLANABLE, Plan};
use crate::modules::projects::counts::{Archived, issue_counts};
use crate::modules::projects::lookup::percent;
use crate::modules::projects::models::{Project, ProjectTeam};
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "List projects in the workspace. Optional filters: team key (only projects linked to \
     that team), status, lead (\"me\"|user_id|email). Each project includes a `plan` summary (or null) so \
     callers can tell at a glance which projects have a plan attached. Call `projects-get` with a slug from \
     this list for the full planning graph (initiative, milestones, issue breakdown by workflow state, full \
     plan body).";

const RULES: Rules = &[
    ("team", "nullable|string|max:16"),
    (
        "status",
        "nullable|string|in:backlog,planned,started,paused,completed,canceled",
    ),
    ("lead", "nullable|string|max:255"),
    ("limit", "nullable|integer|min:1|max:100"),
];

const DEFAULT_LIMIT: u64 = 50;

pub struct ProjectsList;

#[async_trait]
impl Tool for ProjectsList {
    fn name(&self) -> &'static str {
        "projects-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team": { "description": "Team key — only projects linked to this team.", "type": "string" },
                "status": { "description": "backlog|planned|started|paused|completed|canceled", "type": "string" },
                "lead": {
                    "description": "\"me\", numeric user id, or email. Must be a member of the workspace.",
                    "type": "string",
                },
                "limit": { "type": "integer" },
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
        ToolError::output(Box::pin(projects_list(ctx, &arguments)).await)
    }
}

async fn projects_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ProjectsList, arguments)?;

    let mut projects = ws.query::<Project>();
    if let Some(key) = args.filled("team") {
        let team_id = ws
            .query::<Team>()
            .filter(Team::key.eq(php_string(key).to_ascii_uppercase()))
            .value(Team::id)
            .await?;
        if let Some(team_id) = team_id {
            let of_team = ws
                .query::<ProjectTeam>()
                .filter(ProjectTeam::team_id.eq(team_id))
                .select_column(ProjectTeam::project_id);
            projects = projects.filter(Project::id.is_in(of_team));
        }
    }
    if let Some(status) = args.filled("status") {
        projects = projects.filter(Project::state.eq(php_string(status)));
    }
    let lead = args.get("lead").map(php_string);
    match workspace_member(&ws, lead.as_deref(), ctx.user.id).await? {
        Ok(Some(lead_id)) => projects = projects.filter(Project::lead_user_id.eq(lead_id)),
        Ok(None) => {}
        Err(()) => {
            return Err(ToolError::message(format!(
                "Lead '{}' is not a member of workspace '{}'.",
                lead.unwrap_or_default(),
                ws.workspace().slug
            )));
        }
    }

    let limit = args.get("limit").map_or(DEFAULT_LIMIT, |limit| {
        u64::try_from(php_int(limit)).unwrap_or(DEFAULT_LIMIT)
    });
    let projects = projects
        .order_by(Project::name)
        .order_by(Project::id)
        .limit(limit)
        .get()
        .await?;

    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let counts = issue_counts(&ws, &ids, Archived::Included).await?;
    let users = member_users(&ws, projects.iter().filter_map(|project| project.lead_user_id)).await?;
    let teams = teams_by_project(&ws, &ids).await?;
    let plans = current_plans(&ws, &ids).await?;

    let rows: Vec<Value> = projects
        .iter()
        .map(|project| {
            let (total, completed) = counts.get(&project.id).copied().unwrap_or((0, 0));
            json!({
                "slug": project.slug,
                "name": project.name,
                "state": project.state,
                "lead": project.lead_user_id.and_then(|id| users.get(&id)).map(|user| &user.name),
                "teams": teams.get(&project.id).cloned().unwrap_or_default(),
                "total_issues": total,
                "completed_issues": completed,
                "progress_percent": percent(completed, total),
                "target_date": project.target_date.map(|day| day.to_string()),
                "plan": plan_summary(plans.get(&project.id)),
                "url": super::project_url(&project.slug),
            })
        })
        .collect();

    Ok(json!({ "count": rows.len(), "projects": rows }))
}

/// The keys of each project's teams, by key (what MySQL returns for PHP's eager load of `teams`).
pub(crate) async fn teams_by_project(
    ws: &crate::core::workspace::CurrentWorkspace,
    ids: &[u64],
) -> laravel::Result<HashMap<u64, Vec<String>>> {
    let mut by_project: HashMap<u64, Vec<String>> = HashMap::new();
    if ids.is_empty() {
        return Ok(by_project);
    }
    let links = ws
        .query::<ProjectTeam>()
        .filter(ProjectTeam::project_id.is_in(ids.to_vec()))
        .order_by(ProjectTeam::id)
        .get()
        .await?;
    let team_ids: Vec<u64> = links.iter().map(|link| link.team_id).collect();
    let teams: HashMap<u64, String> = ws
        .query::<Team>()
        .filter(Team::id.is_in(team_ids))
        .get()
        .await?
        .into_iter()
        .map(|team| (team.id, team.key))
        .collect();
    for link in &links {
        if let Some(key) = teams.get(&link.team_id) {
            by_project.entry(link.project_id).or_default().push(key.clone());
        }
    }
    for keys in by_project.values_mut() {
        keys.sort();
    }
    Ok(by_project)
}

/// The current plan of each project (the newest, should there ever be two).
async fn current_plans(
    ws: &crate::core::workspace::CurrentWorkspace,
    ids: &[u64],
) -> laravel::Result<HashMap<u64, Plan>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let plans = ws
        .query::<Plan>()
        .filter(
            Plan::planable_type.eq(PROJECT_PLANABLE)
                & Plan::planable_id.is_in(ids.to_vec())
                & Plan::is_current.eq(true),
        )
        .order_by(Plan::id)
        .get()
        .await?;
    Ok(plans.into_iter().map(|plan| (plan.planable_id, plan)).collect())
}
