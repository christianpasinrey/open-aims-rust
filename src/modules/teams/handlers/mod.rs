//! PHP's `App\Modules\Teams\Http\Controllers`: the team list, settings, write and member routes.

pub mod members;
pub mod teams;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::teams::models::Team;

/// PHP's `where('key', '[A-Za-z0-9]+')` route constraint: any other key is no route at all.
fn route_key(key: &str) -> laravel::Result<String> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(laravel::abort(404));
    }
    Ok(key.to_ascii_uppercase())
}

/// The team the URL names, in this workspace only: a key of another workspace is a missing team.
pub(in crate::modules::teams) async fn team_by_key(ws: &CurrentWorkspace, key: &str) -> laravel::Result<Team> {
    let key = route_key(key)?;
    ws.query::<Team>()
        .filter(Team::key.eq(key))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Team not found."))
}

/// PHP's `in_array($membership->role, ['owner', 'admin'])`.
fn require_admin(ws: &CurrentWorkspace, message: &'static str) -> laravel::Result<()> {
    if matches!(ws.role(), "owner" | "admin") {
        Ok(())
    } else {
        Err(laravel::abort_with(403, message))
    }
}
