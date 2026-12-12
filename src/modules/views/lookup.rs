//! Which views a member can reach. The door scopes every read to the workspace; what it cannot know
//! is PHP's visibility inside it: a personal view belongs to its owner, a team or workspace view
//! to everyone. A view the caller cannot see answers exactly like one that does not exist.

use laravel::db::Condition;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::views::models::IssueView;

pub const NOT_FOUND: &str = "View not found.";

pub fn not_found() -> laravel::Error {
    laravel::abort_with(404, NOT_FOUND)
}

/// The `{view}` of a URL: digits only (PHP's `whereNumber`; anything else is the router's plain
/// `404`), and a number no `u64` holds names no view (decision D37; PHP: a `TypeError`, `500`).
pub fn route_id(raw: &str) -> Result<Option<u64>, laravel::Error> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(laravel::abort(404));
    }
    Ok(raw.parse().ok())
}

/// Own personal views, and every team and workspace view. An unknown scope is seen by nobody.
pub fn visible_to(user_id: u64) -> Condition {
    (IssueView::scope.eq("personal") & IssueView::owner_user_id.eq(user_id))
        | IssueView::scope.eq("team")
        | IssueView::scope.eq("workspace")
}

/// The view with this id when the caller can see it.
pub async fn visible_view(ws: &CurrentWorkspace, id: Option<u64>) -> laravel::Result<Option<IssueView>> {
    let Some(id) = id else { return Ok(None) };
    ws.query::<IssueView>()
        .filter(IssueView::id.eq(id) & visible_to(ws.user_id()))
        .first()
        .await
}

/// The view with this id when the caller owns it (editing and deleting are the owner's alone).
pub async fn own_view(ws: &CurrentWorkspace, id: Option<u64>) -> laravel::Result<Option<IssueView>> {
    let Some(id) = id else { return Ok(None) };
    ws.query::<IssueView>()
        .filter(IssueView::id.eq(id) & IssueView::owner_user_id.eq(ws.user_id()))
        .first()
        .await
}
