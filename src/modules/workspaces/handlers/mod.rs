//! PHP's `App\Modules\Workspaces\Http\Controllers` for invitations, join requests, discovery and the
//! user search. Every read and write of another workspace's rows goes through the door's named
//! functions (`docs/framework-notes.md`, isolation rule 18).

pub mod accept;
pub mod discovery;
pub mod inbox;
pub mod invitations;
pub mod join_requests;
pub mod user_search;
pub mod workspaces;

// The workspace pages and writes (Task 1.4) keep their old paths, `handlers::store` and so on.
pub use workspaces::*;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;

/// `{"data": []}`, which PHP answers when there is nothing to show or no workspace to look in.
fn no_data() -> Json<Value> {
    Json(json!({ "data": [] }))
}

/// PHP's `whereNumber('id')` route constraint: any other id is no route at all.
fn route_id(raw: &str) -> laravel::Result<u64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(laravel::abort(404));
    }
    raw.parse().map_err(|_| laravel::abort(404))
}

/// PHP's `in_array($membership->role, ['owner', 'admin'])`.
fn is_admin(ws: &CurrentWorkspace) -> bool {
    matches!(ws.role(), "owner" | "admin")
}

/// The workspace of this request, or `None` when the user has none (PHP's unbound
/// `current.workspace`). Any other failure of the extractor is a real error and propagates.
fn door_if_any(door: Result<CurrentWorkspace, laravel::Error>) -> laravel::Result<Option<CurrentWorkspace>> {
    match door {
        Ok(door) => Ok(Some(door)),
        Err(error) if error.status() == 403 => Ok(None),
        Err(error) => Err(error),
    }
}
