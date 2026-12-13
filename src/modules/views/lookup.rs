//! Which views a member can reach. The door scopes every read to the workspace; what it cannot know
//! is PHP's visibility inside it: a personal view belongs to its owner, a team or workspace view
//! to everyone. A view the caller cannot see answers exactly like one that does not exist.

use laravel::db::Condition;

use crate::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use crate::modules::views::models::IssueView;

pub const NOT_FOUND: &str = "View not found.";

pub fn not_found() -> laravel::Error {
    laravel::abort_with(404, NOT_FOUND)
}

/// The door's refusal of a call on the row this request just read through the same door
/// (`ws.lock`, `ws.update`, `ws.force_delete` of the view or favourite it looked up): the row was
/// deleted since (another tab, the owner), so the route answers its own `not_found` instead of the
/// door's `403` (task 3.12's rule for issues and projects; final review m1). Every other error,
/// a reference refusal included, passes through unchanged.
pub fn gone_since_read(error: laravel::Error, not_found: impl FnOnce() -> laravel::Error) -> laravel::Error {
    match error.downcast_ref::<WorkspaceViolation>() {
        Some(WorkspaceViolation::OutsideWorkspace) => not_found(),
        _ => error,
    }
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

#[cfg(test)]
mod tests {
    use super::{NOT_FOUND, WorkspaceViolation, gone_since_read, not_found};

    #[test]
    fn only_the_rows_own_refusal_becomes_not_found() {
        let mapped = gone_since_read(WorkspaceViolation::OutsideWorkspace.into(), not_found);
        assert_eq!(
            (mapped.status().as_u16(), mapped.to_string()),
            (404, NOT_FOUND.to_owned())
        );
        let foreign_team = WorkspaceViolation::ForeignParent {
            column: "team_id",
            model: "Team",
        };
        assert!(
            gone_since_read(foreign_team.into(), not_found)
                .downcast_ref::<WorkspaceViolation>()
                .is_some(),
            "a reference refusal stays the door's"
        );
        let other = gone_since_read(laravel::Error::msg("connection lost"), not_found);
        assert_eq!(other.to_string(), "connection lost");
    }
}
