//! PHP: `App\Modules\Projects\Mcp\Tools\ProjectsGet`.
//!
//! A fixed number of queries whatever the project holds (decision D48). Counts include archived
//! issues, the issue breakdown does not; people are shown only while members of the workspace;
//! the initiative is the lowest-numbered one of this workspace that holds the project.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::initiatives::models::{Initiative, InitiativeProject};
use crate::modules::issues::models::Issue;
use crate::modules::plans::attach::{Planable, current_plan};
use crate::modules::plans::mcp::plan_summary;
use crate::modules::projects::counts::{Archived, issue_counts, milestone_counts_including_archived};
use crate::modules::projects::lookup::{percent, teams_of};
use crate::modules::projects::models::{Project, ProjectMember, ProjectMilestone};
use crate::modules::teams::models::WorkflowState;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "Fetch a project by slug with its full planning graph, so a caller can see the structure \
     without extra round trips: description, lead, members, linked teams, issue counts and progress, plus \
     `initiative` (the initiative this project rolls up to, or null), `milestones` (id, name, description, \
     target_date, completed_at, and their own total_issues / completed_issues / progress_percent — link issues \
     to a milestone with the `milestone` field of issues-create / issues-update) and `issue_breakdown` (issue \
     counts grouped by workflow state, with the state type). Also returns the latest plan attached to the \
     project — `plan` (summary) and `plan_full_content` (full markdown/HTML body) so future Claude sessions \
     can read the plan without scanning the codebase. Note that any Mermaid or Chart.js content in a plan only \
     renders when the plan was stored with plan_format=\"html\"; markdown plans never render diagrams.";

const RULES: Rules = &[("slug", "required|string|max:200")];

/// PHP cuts a description at 4000 characters.
const DESCRIPTION_CHARS: usize = 4000;
/// `AttachesPlan::planFullContent`: a plan over 200 KiB is not inlined.
const PLAN_INLINE_BYTES: usize = 200 * 1024;

pub struct ProjectsGet;

#[async_trait]
impl Tool for ProjectsGet {
    fn name(&self) -> &'static str {
        "projects-get"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "slug": { "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["slug"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(projects_get(ctx, &arguments)).await)
    }
}

async fn projects_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ProjectsGet, arguments)?;
    let slug = args.get("slug").map(php_string).unwrap_or_default();

    let Some(project) = ws.query::<Project>().filter(Project::slug.eq(&slug)).first().await? else {
        return Err(ToolError::message(format!("Project '{slug}' not found.")));
    };

    let (description, truncated) = match &project.description {
        Some(text) if text.chars().count() > DESCRIPTION_CHARS => (
            Some(format!(
                "{}\n\n…(truncated)",
                text.chars().take(DESCRIPTION_CHARS).collect::<String>()
            )),
            true,
        ),
        other => (other.clone(), false),
    };

    let members = ws
        .query::<ProjectMember>()
        .filter(ProjectMember::project_id.eq(project.id))
        .order_by(ProjectMember::id)
        .get()
        .await?;
    let milestones = ws
        .query::<ProjectMilestone>()
        .filter(ProjectMilestone::project_id.eq(project.id))
        .order_by(ProjectMilestone::sort_order)
        .order_by(ProjectMilestone::id)
        .get()
        .await?;
    let teams = teams_of(&ws, &project).await?;
    let users = member_users(
        &ws,
        project
            .lead_user_id
            .into_iter()
            .chain(members.iter().map(|member| member.user_id)),
    )
    .await?;

    let milestone_ids: Vec<u64> = milestones.iter().map(|milestone| milestone.id).collect();
    let (total, completed) = issue_counts(&ws, &[project.id], Archived::Included)
        .await?
        .get(&project.id)
        .copied()
        .unwrap_or((0, 0));
    let milestone_counts = milestone_counts_including_archived(&ws, &milestone_ids).await?;

    let plan = current_plan(&ws, Planable::Project(&project)).await?;
    let plan_full_content = plan
        .as_ref()
        .filter(|plan| plan.content.len() <= PLAN_INLINE_BYTES)
        .map(|plan| plan.content.clone());

    Ok(json!({
        "slug": project.slug,
        "name": project.name,
        "description": description,
        "description_truncated": truncated,
        "state": project.state,
        "icon": project.icon,
        "color": project.color,
        "start_date": project.start_date.map(|day| day.to_string()),
        "target_date": project.target_date.map(|day| day.to_string()),
        "completed_at": project.completed_at.as_ref().map(iso8601),
        "lead": project.lead_user_id.and_then(|id| users.get(&id)).map(|user| json!({
            "id": user.id, "name": user.name, "email": user.email,
        })),
        "members": members.iter().filter_map(|member| {
            let user = users.get(&member.user_id)?;
            Some(json!({ "id": user.id, "name": user.name, "role": member.role }))
        }).collect::<Vec<_>>(),
        "initiative": initiative_of(&ws, &project).await?,
        "milestones": milestones.iter().map(|milestone| {
            let (total, completed) = milestone_counts.get(&milestone.id).copied().unwrap_or((0, 0));
            json!({
                "id": milestone.id,
                "name": milestone.name,
                "description": milestone.description,
                "target_date": milestone.target_date.map(|day| day.to_string()),
                "completed_at": milestone.completed_at.as_ref().map(iso8601),
                "total_issues": total,
                "completed_issues": completed,
                "progress_percent": percent(completed, total),
            })
        }).collect::<Vec<_>>(),
        "teams": teams.iter().map(|team| &team.key).collect::<Vec<_>>(),
        "total_issues": total,
        "completed_issues": completed,
        "issue_breakdown": issue_breakdown(&ws, &project).await?,
        "progress_percent": percent(completed, total),
        "plan": plan_summary(plan.as_ref()),
        "plan_full_content": plan_full_content,
        "url": super::project_url(&project.slug),
    }))
}

/// The initiative of this workspace with the lowest id that holds the project, or `null`. The link
/// rows are read through the door, which does not hide a link to a project of another workspace,
/// so the initiatives are read through it too: only this workspace's count.
async fn initiative_of(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Value> {
    let initiative_ids = ws
        .query::<InitiativeProject>()
        .filter(InitiativeProject::project_id.eq(project.id))
        .pluck(InitiativeProject::initiative_id)
        .await?;
    if initiative_ids.is_empty() {
        return Ok(Value::Null);
    }
    let initiative = ws
        .query::<Initiative>()
        .filter(Initiative::id.is_in(initiative_ids))
        .order_by(Initiative::id)
        .first()
        .await?;
    Ok(initiative.map_or(Value::Null, |initiative| {
        json!({
            "slug": initiative.slug,
            "name": initiative.name,
            "state": initiative.state,
            "target_date": initiative.target_date.map(|day| day.to_string()),
            "url": format!("/initiatives/{}", initiative.slug),
        })
    }))
}

/// Issue counts by workflow state name, the groups in order of the state's position (ties in the
/// order the groups first appear, which is the issues' id order), each with the type of the group's
/// first issue's state. Archived issues are left out.
async fn issue_breakdown(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Vec<Value>> {
    let state_ids = ws
        .query::<Issue>()
        .filter(Issue::project_id.eq(project.id) & Issue::archived_at.is_null())
        .order_by(Issue::id)
        .pluck(Issue::workflow_state_id)
        .await?;
    let mut distinct = state_ids.clone();
    distinct.sort_unstable();
    distinct.dedup();
    let states: HashMap<u64, WorkflowState> = if distinct.is_empty() {
        HashMap::new()
    } else {
        ws.query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(distinct))
            .get()
            .await?
            .into_iter()
            .map(|state| (state.id, state))
            .collect()
    };

    struct Group {
        name: String,
        kind: Option<String>,
        position: u16,
        count: u64,
    }
    let mut groups: Vec<Group> = Vec::new();
    for id in state_ids {
        let state = states.get(&id);
        let name = state.map_or("Unknown", |state| state.name.as_str());
        match groups.iter_mut().find(|group| group.name == name) {
            Some(group) => group.count += 1,
            None => groups.push(Group {
                name: name.to_owned(),
                kind: state.map(|state| state.kind.clone()),
                position: state.map_or(0, |state| state.position),
                count: 1,
            }),
        }
    }
    groups.sort_by_key(|group| group.position);
    Ok(groups
        .into_iter()
        .map(|group| json!({ "state": group.name, "type": group.kind, "count": group.count }))
        .collect())
}
