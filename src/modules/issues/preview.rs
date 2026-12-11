//! PHP's `IssuePreviewController::show`: the hover card of an issue reference.

use std::collections::HashSet;

use laravel::prelude::*;
use serde_json::json;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::detail::members_by_id;
use crate::modules::issues::handlers::PRIORITIES;
use crate::modules::issues::identifier;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::WorkflowState;

pub async fn show(
    ws: CurrentWorkspace,
    Params(identifier): Params<String>,
) -> laravel::Result<Json<serde_json::Value>> {
    let (team, issue) = identifier::resolve(&ws, &identifier).await??;

    let state = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.eq(issue.workflow_state_id))
        .first()
        .await?;
    let project = match issue.project_id {
        Some(id) => ws.query::<Project>().filter(Project::id.eq(id)).first().await?,
        None => None,
    };
    let assignee = members_by_id(&ws, issue.assignee_user_id.into_iter().collect::<HashSet<_>>()).await?;
    let assignee = issue.assignee_user_id.and_then(|id| assignee.get(&id));

    Ok(Json(json!({
        "identifier": format!("{}-{}", team.key, issue.number),
        "title": issue.title,
        "priority": issue.priority,
        "priority_label": PRIORITIES.get(usize::from(issue.priority)).copied().unwrap_or(PRIORITIES[0]),
        "state": state.map(|state| json!({ "name": state.name, "type": state.kind, "color": state.color })),
        "assignee": assignee.map(|user| json!({ "id": user.id, "name": user.name, "email": user.email })),
        "project": project.map(|project| json!({
            "name": project.name, "slug": project.slug, "color": project.color, "icon": project.icon,
        })),
        "team": { "key": team.key, "name": team.name, "color": team.color },
    })))
}
