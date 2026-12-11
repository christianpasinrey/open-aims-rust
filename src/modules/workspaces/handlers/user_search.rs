//! PHP's `WorkspaceUserSearchController`: the invite picker's search over every user of the
//! instance (a cross-tenant directory by design, for owners and admins only).

use laravel::prelude::*;
use serde_json::{Value, json};

use super::{door_if_any, no_data};
use crate::core::workspace::CurrentWorkspace;

#[laravel::query]
pub struct UserSearch {
    pub q: Option<String>,
}

/// `GET /workspace/users/search?q=`: nothing without a workspace; for anyone who is not an owner or
/// admin the door answers `403` before the query is looked at, as PHP.
pub async fn index(
    ws: Result<CurrentWorkspace, laravel::Error>,
    Query(query): Query<UserSearch>,
) -> laravel::Result<Json<Value>> {
    let Some(ws) = door_if_any(ws)? else {
        return Ok(no_data());
    };
    let found = ws.users_to_invite(query.q.as_deref().unwrap_or("")).await?;

    Ok(Json(json!({ "data": found })))
}
