use std::collections::HashMap;

use laravel::http::{Next, middleware};
use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::core::workspace::{CurrentWorkspace, memberships_of};
use crate::models::User;
use crate::modules::cycles::models::Cycle;
use crate::modules::favourites::models::UserFavourite;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::models::Workspace;

const FAVOURITES_LIMIT: u64 = 50;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        let user_id = user.as_ref().map(|user| user.id);
        let door = request.extension::<SharedWorkspace>().map(|shared| shared.0.clone());
        let sidebar_open = request.cookie("sidebar_state").is_none_or(|state| state == "true");

        // PHP shares `workspace` and `user_workspaces` as closures: evaluated only when the page includes them...
        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({ "user": user }),
            workspace => inertia::lazy(async move || match door {
                Some(door) => workspace_payload(&door).await,
                None => Ok(Value::Null),
            }),
            user_workspaces => inertia::lazy(async move || match user_id {
                Some(user_id) => user_workspaces_payload(user_id).await,
                None => Ok(Value::Null),
            }),
            sidebarOpen => sidebar_open,
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

/// The door `resolve_workspace` opened, for `share`, which gets the request but no extractors.
#[derive(Clone)]
struct SharedWorkspace(CurrentWorkspace);

/// Runs between `resolve_workspace` and the Inertia middleware. Without a workspace (a guest, or a
/// user with no membership) nothing is shared and `workspace` is `null`, as in PHP.
#[middleware]
pub async fn share_workspace(
    door: Result<CurrentWorkspace, laravel::Error>,
    mut request: Request,
    next: Next,
) -> Response {
    if let Ok(door) = door {
        request.extensions_mut().insert(SharedWorkspace(door));
    }
    next.run(request).await
}

/// PHP's `HandleInertiaRequests::workspacePayload`.
async fn workspace_payload(ws: &CurrentWorkspace) -> laravel::Result<Value> {
    // PHP binds `now()` as `Y-m-d H:i:s`, whatever the connection's time precision...
    let now = Timestamp::from_second(laravel::now().timestamp().as_second())?;
    let teams = ws.query::<Team>().order_by(Team::name).get().await?;
    let open_cycles = || ws.query::<Cycle>().filter(Cycle::completed_at.is_null());
    let current = first_number_per_team(
        open_cycles()
            .filter(Cycle::starts_at.le(now) & Cycle::ends_at.ge(now))
            .order_by(Cycle::starts_at)
            .get()
            .await?
            .iter()
            .map(|cycle| (cycle.team_id, cycle.number)),
    );
    let upcoming = first_number_per_team(
        open_cycles()
            .filter(Cycle::starts_at.gt(now))
            .order_by(Cycle::starts_at)
            .get()
            .await?
            .iter()
            .map(|cycle| (cycle.team_id, cycle.number)),
    );
    let favourites = ws
        .query::<UserFavourite>()
        .filter(UserFavourite::user_id.eq(ws.user_id()))
        .order_by(UserFavourite::sort_order)
        .order_by(UserFavourite::id)
        .limit(FAVOURITES_LIMIT)
        .get()
        .await?;

    let workspace = ws.workspace();
    Ok(json!({
        "id": workspace.id,
        "name": workspace.name,
        "slug": workspace.slug,
        "color": workspace_color(workspace),
        "logo_url": workspace.logo_url,
        "teams": teams.iter().map(|team| json!({
            "id": team.id,
            "name": team.name,
            "key": team.key,
            "icon": team.icon,
            "color": team.color,
            "current_cycle_number": current.get(&team.id),
            "upcoming_cycle_number": upcoming.get(&team.id),
        })).collect::<Vec<_>>(),
        "favourites": favourites.iter().map(|favourite| json!({
            "id": favourite.id,
            "kind": favourite.kind,
            "label": favourite.label,
            "icon": favourite.icon,
            "color": favourite.color,
            "href": favourite.href,
            "target_id": favourite.target_id,
            "target_type": favourite.target_type,
        })).collect::<Vec<_>>(),
    }))
}

/// PHP runs one `->value('number')` query per team; these are the same rows, read once for all teams.
fn first_number_per_team(cycles: impl IntoIterator<Item = (u64, u32)>) -> HashMap<u64, u32> {
    let mut numbers = HashMap::new();
    for (team_id, number) in cycles {
        numbers.entry(team_id).or_insert(number);
    }
    numbers
}

/// PHP's `HandleInertiaRequests::userWorkspacesPayload`.
async fn user_workspaces_payload(user_id: u64) -> laravel::Result<Value> {
    let memberships = memberships_of(user_id).await?;

    Ok(Value::Array(
        memberships
            .iter()
            .map(|membership| {
                let workspace = &membership.workspace;
                json!({
                    "id": workspace.id,
                    "name": workspace.name,
                    "slug": workspace.slug,
                    "color": workspace_color(workspace),
                    "logo_url": workspace.logo_url,
                    "role": membership.role,
                })
            })
            .collect(),
    ))
}

/// PHP's `workspaceColor`: a non-empty string `settings.color`, else the default repo purple.
pub fn workspace_color(workspace: &Workspace) -> &str {
    workspace
        .settings
        .as_ref()
        .and_then(|settings| settings.get("color"))
        .and_then(Value::as_str)
        .filter(|color| !color.is_empty())
        .unwrap_or(crate::palette::ENTITY)
}
