//! PHP's `TrashController::index`: the workspace's projects in the trash.

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::Issue;
use crate::modules::projects::lookup::user_json;
use crate::modules::projects::models::Project;
use crate::modules::workspaces::members::member_users;

pub async fn index(ws: CurrentWorkspace) -> laravel::Result<Page> {
    let projects = ws
        .query_with_trashed::<Project>()
        .filter(Project::deleted_at.is_not_null())
        .order_by(Project::deleted_at.desc())
        .order_by(Project::id)
        .get()
        .await?;

    // PHP counts once per project, and across workspaces...
    let project_ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let mut trashed_issues: HashMap<u64, u64> = HashMap::new();
    for project_id in ws
        .query_with_trashed::<Issue>()
        .filter(Issue::project_id.is_in(project_ids) & Issue::deleted_at.is_not_null())
        .pluck(Issue::project_id)
        .await?
        .into_iter()
        .flatten()
    {
        *trashed_issues.entry(project_id).or_default() += 1;
    }
    let leads = member_users(&ws, projects.iter().filter_map(|project| project.lead_user_id)).await?;

    let rows: Vec<Value> = projects
        .iter()
        .map(|project| {
            json!({
                "id": project.id,
                "name": project.name,
                "slug": project.slug,
                "color": project.color,
                "icon": project.icon,
                "state": project.state,
                "deleted_at": project.deleted_at.as_ref().map(iso8601),
                "issues_count": trashed_issues.get(&project.id).copied().unwrap_or(0),
                "lead": project.lead_user_id.and_then(|id| leads.get(&id)).map(user_json),
            })
        })
        .collect();

    Ok(inertia::render("trash/Index", props! { projects => rows }))
}
