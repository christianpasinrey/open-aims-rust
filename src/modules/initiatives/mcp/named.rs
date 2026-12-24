//! The initiative a call names, and what the write tools answer about one.

use laravel::Result as Outcome;
use serde_json::{Value, json};

use super::initiative_url;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::names::{Found, find, listed};
use crate::models::php_date::iso8601;
use crate::modules::initiatives::models::{Initiative, InitiativeProject};
use crate::modules::projects::models::Project;
use crate::modules::workspaces::members::member_users;

pub async fn all_initiatives(ws: &CurrentWorkspace) -> Outcome<Vec<Initiative>> {
    ws.query::<Initiative>()
        .order_by(Initiative::name)
        .order_by(Initiative::id)
        .get()
        .await
}

pub fn named_initiative(all: &[Initiative], reference: &str) -> Result<Initiative, ToolError> {
    match find(
        all,
        reference,
        |initiative| &initiative.name,
        |initiative| &initiative.slug,
    ) {
        Found::One(initiative) | Found::ByWords(initiative) => Ok(initiative.clone()),
        Found::Several(several) => Err(ToolError::message(laravel::lang::get!(
            "Several initiatives match “:text”: :candidates. Which one? Repeat with its slug.",
            text = reference,
            candidates = listed(
                several
                    .iter()
                    .map(|initiative| format!("{} ({})", initiative.name, initiative.slug))
            )
        ))),
        Found::Nothing => Err(ToolError::message(laravel::lang::get!(
            "No initiative matches “:text”. Use initiatives-list to see their names.",
            text = reference
        ))),
    }
}

pub async fn initiative_json(ws: &CurrentWorkspace, initiative: &Initiative) -> Outcome<Value> {
    let owners = member_users(ws, initiative.owner_user_id).await?;
    let parent = match initiative.parent_initiative_id {
        Some(id) => ws.query::<Initiative>().filter(Initiative::id.eq(id)).first().await?,
        None => None,
    };
    let links = ws
        .query::<InitiativeProject>()
        .filter(InitiativeProject::initiative_id.eq(initiative.id))
        .order_by(InitiativeProject::sort_order)
        .order_by(InitiativeProject::id)
        .get()
        .await?;
    let projects = ws
        .query::<Project>()
        .filter(Project::id.is_in(links.iter().map(|link| link.project_id).collect::<Vec<_>>()))
        .get()
        .await?;
    let projects: Vec<Value> = links
        .iter()
        .filter_map(|link| projects.iter().find(|project| project.id == link.project_id))
        .map(|project| json!({ "name": project.name, "slug": project.slug }))
        .collect();

    Ok(json!({
        "slug": initiative.slug,
        "name": initiative.name,
        "description": initiative.description,
        "state": initiative.state,
        "owner": initiative.owner_user_id.and_then(|id| owners.get(&id)).map(|owner| &owner.email),
        "parent": parent.map(|parent| parent.slug),
        "color": initiative.color,
        "icon": initiative.icon,
        "start_date": initiative.start_date.map(|day| day.to_string()),
        "target_date": initiative.target_date.map(|day| day.to_string()),
        "completed_at": initiative.completed_at.as_ref().map(iso8601),
        "projects": projects,
        "url": initiative_url(&initiative.slug),
    }))
}
