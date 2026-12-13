//! PHP's `ProjectListController::index`: the workspace's projects with their counts, filtered and
//! sorted by the query string.
//!
//! Counts include archived issues and exclude trashed ones (D49) and are tallied in memory (D48).
//! A lead or member who has left the workspace is not shown (D46).

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::projects::counts::{Archived, issue_counts};
use crate::modules::projects::lookup::{percent, team_json, user_json};
use crate::modules::projects::models::{Project, ProjectMember, ProjectTeam};
use crate::modules::teams::models::Team;
use crate::modules::workspaces::members::member_users;
use crate::modules::workspaces::models::WorkspaceMember;

/// `ProjectState::cases()`, in PHP's declaration order.
pub const STATES: [&str; 6] = ["backlog", "planned", "started", "paused", "completed", "canceled"];
/// PHP's `CASE state WHEN 'started' THEN 0 ...`: the order of `sort=status`; any other state is last.
const STATUS_ORDER: [&str; 6] = ["started", "planned", "paused", "backlog", "completed", "canceled"];
const GROUPS: [&str; 3] = ["none", "status", "lead"];
const SORTS: [&str; 4] = ["status", "name", "target", "issues"];
const DESCRIPTION_CHARS: usize = 200;

#[laravel::query]
pub struct ProjectListQuery {
    pub team: Option<String>,
    pub status: Option<String>,
    pub lead: Option<String>,
    pub group: Option<String>,
    pub sort: Option<String>,
}

pub async fn index(ws: CurrentWorkspace, Query(query): Query<ProjectListQuery>) -> laravel::Result<Page> {
    let team_key = query
        .team
        .filter(|key| !key.is_empty())
        .map(|key| key.to_ascii_uppercase());
    let status = query
        .status
        .map(|status| status.to_ascii_lowercase())
        .filter(|status| STATES.contains(&status.as_str()));
    let lead = query.lead.as_deref().and_then(digits_to_int);
    let group = one_of(query.group, &GROUPS);
    let sort = one_of(query.sort, &SORTS);

    let team = match &team_key {
        Some(key) => ws.query::<Team>().filter(Team::key.eq(key)).first().await?,
        None => None,
    };

    let mut projects = ws.query::<Project>();
    if let Some(team) = &team {
        let of_team = ws
            .query::<ProjectTeam>()
            .filter(ProjectTeam::team_id.eq(team.id))
            .select_column(ProjectTeam::project_id);
        projects = projects.filter(Project::id.is_in(of_team));
    }
    if let Some(status) = &status {
        projects = projects.filter(Project::state.eq(status));
    }
    if let Some(lead) = lead {
        projects = projects.filter(match u64::try_from(lead) {
            Ok(id) => Project::lead_user_id.eq(id),
            Err(_) => Project::id.is_in(Vec::<u64>::new()),
        });
    }
    // The inner order by name is the database's; the other keys are applied (stably) in memory so
    // that `issues` can use the counts and `target` can put the projects without a date last.
    let mut projects = projects.order_by(Project::name).get().await?;

    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let counts = issue_counts(&ws, &ids, Archived::Included).await?;
    let total = |project: &Project| counts.get(&project.id).map_or(0, |(total, _)| *total);
    match sort {
        "name" => {}
        "target" => projects.sort_by_key(|project| (project.target_date.is_none(), project.target_date)),
        "issues" => projects.sort_by_key(|project| std::cmp::Reverse(total(project))),
        _ => projects.sort_by_key(|project| {
            STATUS_ORDER
                .iter()
                .position(|state| *state == project.state)
                .unwrap_or(6)
        }),
    }

    let member_rows = if ids.is_empty() {
        Vec::new()
    } else {
        ws.query::<ProjectMember>()
            .filter(ProjectMember::project_id.is_in(ids))
            .order_by(ProjectMember::id)
            .get()
            .await?
    };
    let users = member_users(
        &ws,
        projects
            .iter()
            .filter_map(|project| project.lead_user_id)
            .chain(member_rows.iter().map(|member| member.user_id)),
    )
    .await?;
    let mut members_of: HashMap<u64, Vec<Value>> = HashMap::new();
    for member in &member_rows {
        if let Some(user) = users.get(&member.user_id) {
            members_of
                .entry(member.project_id)
                .or_default()
                .push(json!({ "id": user.id, "name": user.name, "email": user.email }));
        }
    }

    let rows: Vec<Value> = projects
        .iter()
        .map(|project| {
            let (total, completed) = counts.get(&project.id).copied().unwrap_or((0, 0));
            json!({
                "id": project.id,
                "name": project.name,
                "slug": project.slug,
                "state": project.state,
                "color": project.color,
                "icon": project.icon,
                "description": project.description.as_deref().filter(|text| !text.is_empty() && *text != "0").map(|text| text.chars().take(DESCRIPTION_CHARS).collect::<String>()),
                "start_date": project.start_date.map(|day| day.to_string()),
                "target_date": project.target_date.map(|day| day.to_string()),
                "completed_at": project.completed_at.as_ref().map(iso8601),
                "lead": project.lead_user_id.and_then(|id| users.get(&id)).map(user_json),
                "members": members_of.get(&project.id).cloned().unwrap_or_default(),
                "total_issues": total,
                "completed_issues": completed,
                "progress": percent(completed, total),
            })
        })
        .collect();

    Ok(inertia::render(
        "projects/Index",
        props! {
            team => team.as_ref().map(team_json),
            projects => rows,
            states => states_json(),
            members => workspace_members(&ws).await?,
            filters => json!({
                "team": team_key,
                "status": status,
                "lead": lead,
                "group": group,
                "sort": sort,
            }),
        },
    ))
}

/// `{value: Ucfirst}` in the enum's order.
fn states_json() -> Value {
    Value::Object(
        STATES
            .iter()
            .map(|state| {
                let mut label = state.to_string();
                label[..1].make_ascii_uppercase();
                ((*state).to_owned(), Value::String(label))
            })
            .collect(),
    )
}

/// The workspace's members by name, as the new-project dialog and the lead filter list them.
pub async fn workspace_members(ws: &CurrentWorkspace) -> laravel::Result<Vec<Value>> {
    Ok(workspace_users(ws).await?.iter().map(user_json).collect())
}

/// [`workspace_members`] as users.
pub async fn workspace_users(ws: &CurrentWorkspace) -> laravel::Result<Vec<User>> {
    let ids = ws.query::<WorkspaceMember>().pluck(WorkspaceMember::user_id).await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    User::query()
        .filter(User::id.is_in(ids))
        .order_by(User::name)
        .get()
        .await
}

/// `$value` when it is one of `allowed`, else the first (the default).
fn one_of(value: Option<String>, allowed: &[&'static str]) -> &'static str {
    value
        .and_then(|value| allowed.iter().find(|candidate| **candidate == value).copied())
        .unwrap_or(allowed[0])
}

/// `ctype_digit($value) && $value !== ''` then `(int) $value`, which saturates.
fn digits_to_int(value: &str) -> Option<i64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.parse().unwrap_or(i64::MAX))
}
