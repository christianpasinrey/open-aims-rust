//! PHP's `IssueViewListController::index`: the views the caller can see (their own personal ones and
//! every team and workspace view), optionally by scope and team. Three queries whatever the number
//! of views: the views, the workspace's teams (the page lists them and every view's team is one of
//! them) and the owners (users only while they are members, decision D46).

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::teams::models::Team;
use crate::modules::views::filters::as_php_array;
use crate::modules::views::lookup::visible_to;
use crate::modules::views::models::IssueView;
use crate::modules::workspaces::members::member_users;

const SCOPES: [&str; 3] = ["personal", "team", "workspace"];

#[laravel::query]
pub struct ViewsQuery {
    pub scope: Option<String>,
    pub team: Option<String>,
}

pub async fn index(ws: CurrentWorkspace, Query(query): Query<ViewsQuery>) -> laravel::Result<Page> {
    let scope = query.scope.filter(|scope| SCOPES.contains(&scope.as_str()));
    let team_key = query
        .team
        .filter(|key| !key.is_empty())
        .map(|key| key.to_ascii_uppercase());

    let teams = ws.query::<Team>().order_by(Team::name).order_by(Team::id).get().await?;
    let team_id = team_key
        .as_deref()
        .and_then(|key| teams.iter().find(|team| team.key.eq_ignore_ascii_case(key)))
        .map(|team| team.id);

    let mut views = ws.query::<IssueView>().filter(visible_to(ws.user_id()));
    if let Some(scope) = &scope {
        views = views.filter(IssueView::scope.eq(scope.as_str()));
    }
    if let Some(team_id) = team_id {
        views = views.filter(IssueView::team_id.eq(team_id));
    }
    let views = views
        .order_by(IssueView::scope)
        .order_by(IssueView::sort_order)
        .order_by(IssueView::name)
        .order_by(IssueView::id)
        .get()
        .await?;

    let owners = member_users(&ws, views.iter().map(|view| view.owner_user_id)).await?;
    let teams_by_id: HashMap<u64, &Team> = teams.iter().map(|team| (team.id, team)).collect();
    let team_json = |team: &Team| json!({ "id": team.id, "name": team.name, "key": team.key, "color": team.color });

    let views: Vec<Value> = views
        .iter()
        .map(|view| {
            let owner = owners.get(&view.owner_user_id);
            json!({
                "id": view.id,
                "name": view.name,
                "description": view.description,
                "scope": view.scope,
                "team": view.team_id.and_then(|id| teams_by_id.get(&id)).map(|team| team_json(team)),
                "filters": filters_json(&view.filters),
                "grouping": view.grouping,
                "sorting": view.sorting,
                "is_favorite": view.is_favorite,
                "is_owner": owner.is_some() && view.owner_user_id == ws.user_id(),
                "owner": owner.map(|owner| json!({ "id": owner.id, "name": owner.name, "email": owner.email })),
                "updated_at": view.updated_at.as_ref().map(iso8601),
            })
        })
        .collect();

    Ok(inertia::render(
        "views/Index",
        props! {
            views => views,
            teams => teams.iter().map(team_json).collect::<Vec<_>>(),
            filters => json!({ "scope": scope, "team": team_key }),
            scopes => json!({
                "personal": laravel::lang::get!("Personal"),
                "team": laravel::lang::get!("Team"),
                "workspace": laravel::lang::get!("Workspace"),
            }),
        },
    ))
}

/// PHP's `$v->filters ?? []` after the `array` cast decoded the column: `[]` for nothing, and at every
/// level an empty object is `[]` and an object with the keys `0`, `1`, ... in order is a list.
fn filters_json(filters: &Value) -> Value {
    match filters {
        Value::Null => json!([]),
        other => as_php_array(other.clone()),
    }
}
