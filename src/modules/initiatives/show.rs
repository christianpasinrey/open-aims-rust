//! PHP's `InitiativeDetailController::show`: one initiative with its parent, children, members and
//! projects.
//!
//! Every model is read once through the door and matched in memory, so the number of queries does not
//! depend on how many children, members or projects there are. Parent, children and projects are the
//! workspace's own (a link to a trashed project or to another workspace's shows nothing); a user is
//! named only while a member of the workspace (D46).

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::initiatives::lookup::initiative_by_slug;
use crate::modules::initiatives::models::{Initiative, InitiativeMember, InitiativeProject};
use crate::modules::projects::counts::{Archived, issue_counts};
use crate::modules::projects::list::workspace_members;
use crate::modules::projects::lookup::{percent, user_json};
use crate::modules::projects::models::Project;
use crate::modules::workspaces::members::member_users;

const TABS: [&str; 3] = ["overview", "projects", "activity"];

#[laravel::query]
pub struct ShowQuery {
    pub tab: Option<String>,
}

pub async fn show(
    ws: CurrentWorkspace,
    Params(slug): Params<String>,
    Query(query): Query<ShowQuery>,
) -> laravel::Result<Page> {
    let tab = query
        .tab
        .and_then(|tab| TABS.iter().find(|candidate| **candidate == tab).copied())
        .unwrap_or(TABS[0]);
    let initiative = initiative_by_slug(&ws, &slug).await?;

    let parent = match initiative.parent_initiative_id {
        Some(id) => ws.query::<Initiative>().filter(Initiative::id.eq(id)).first().await?,
        None => None,
    };
    let children = ws
        .query::<Initiative>()
        .filter(Initiative::parent_initiative_id.eq(initiative.id))
        .order_by(Initiative::sort_order)
        .order_by(Initiative::id)
        .get()
        .await?;
    // PHP's eager load has no ORDER BY and MySQL walks the unique index (initiative_id, user_id):
    // by user id (recorded: `initiatives-members-order.json`, review 3.7 M4).
    let member_rows = ws
        .query::<InitiativeMember>()
        .filter(InitiativeMember::initiative_id.eq(initiative.id))
        .order_by(InitiativeMember::user_id)
        .order_by(InitiativeMember::id)
        .get()
        .await?;

    let links = ws
        .query::<InitiativeProject>()
        .filter(InitiativeProject::initiative_id.eq(initiative.id))
        .get()
        .await?;
    let order_of: HashMap<u64, u32> = links.iter().map(|link| (link.project_id, link.sort_order)).collect();
    let mut projects = if links.is_empty() {
        Vec::new()
    } else {
        ws.query::<Project>()
            .filter(Project::id.is_in(links.iter().map(|link| link.project_id).collect::<Vec<_>>()))
            .order_by(Project::name)
            .order_by(Project::id)
            .get()
            .await?
    };
    // PHP orders by the link's `sort_order`, then by name: the stable sort keeps the name order.
    projects.sort_by_key(|project| order_of[&project.id]);
    let project_ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let counts = issue_counts(&ws, &project_ids, Archived::Included).await?;

    let mut available = ws.query::<Project>();
    if !project_ids.is_empty() {
        available = available.filter(Project::id.is_not_in(project_ids.clone()));
    }
    let available = available.order_by(Project::name).order_by(Project::id).get().await?;

    let users = member_users(
        &ws,
        initiative
            .owner_user_id
            .into_iter()
            .chain(projects.iter().filter_map(|project| project.lead_user_id))
            .chain(member_rows.iter().map(|member| member.user_id)),
    )
    .await?;

    let (mut total_issues, mut completed_issues) = (0_u64, 0_u64);
    let project_rows: Vec<Value> = projects
        .iter()
        .map(|project| {
            let (total, completed) = counts.get(&project.id).copied().unwrap_or((0, 0));
            total_issues += total;
            completed_issues += completed;
            json!({
                "id": project.id,
                "name": project.name,
                "slug": project.slug,
                "state": project.state,
                "color": project.color,
                "icon": project.icon,
                "target_date": project.target_date.map(|day| day.to_string()),
                "lead": project.lead_user_id.and_then(|id| users.get(&id)).map(user_json),
                "total_issues": total,
                "completed_issues": completed,
                "progress": percent(completed, total),
            })
        })
        .collect();

    Ok(inertia::render(
        "initiatives/Show",
        props! {
            tab => tab,
            initiative => json!({
                "id": initiative.id,
                "name": initiative.name,
                "slug": initiative.slug,
                "description": initiative.description,
                "state": initiative.state,
                "color": initiative.color,
                "icon": initiative.icon,
                "start_date": initiative.start_date.map(|day| day.to_string()),
                "target_date": initiative.target_date.map(|day| day.to_string()),
                "completed_at": initiative.completed_at.as_ref().map(iso8601),
                "owner": initiative.owner_user_id.and_then(|id| users.get(&id)).map(user_json),
                "parent": parent.as_ref().map(|parent| json!({ "id": parent.id, "name": parent.name, "slug": parent.slug })),
                "children": children.iter().map(|child| json!({
                    "id": child.id,
                    "name": child.name,
                    "slug": child.slug,
                    "state": child.state,
                    "color": child.color,
                    "icon": child.icon,
                })).collect::<Vec<_>>(),
                "members": member_rows.iter().filter_map(|member| users.get(&member.user_id).map(|user| json!({
                    "id": user.id,
                    "name": user.name,
                    "email": user.email,
                    "role": member.role,
                }))).collect::<Vec<_>>(),
            }),
            projects => project_rows,
            available_projects => available.iter().map(|project| json!({
                "id": project.id,
                "name": project.name,
                "slug": project.slug,
                "color": project.color,
                "icon": project.icon,
                "state": project.state,
            })).collect::<Vec<_>>(),
            members => workspace_members(&ws).await?,
            progress => json!({
                "total_projects": projects.len(),
                "total_issues": total_issues,
                "completed_issues": completed_issues,
                "percent": percent(completed_issues, total_issues),
            }),
        },
    ))
}
