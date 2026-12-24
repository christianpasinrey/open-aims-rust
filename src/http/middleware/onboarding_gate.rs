//! PHP's `RequireWorkspace`: a signed-in user who belongs to no workspace is sent to onboarding.

use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::core::workspace::CurrentWorkspace;
use crate::http::handlers::dashboard;
use crate::modules::workspaces::handlers as workspaces;

/// PHP's `ALLOWED_PREFIXES`: `$request->is($prefix) || $request->is($prefix.'/*')`.
const ALLOWED_PREFIXES: [&str; 19] = [
    // A screenshot: its handler tells who may see it, a client's contact among them.
    "support/files",
    "review/media",
    "login",
    "register",
    "logout",
    "forgot-password",
    "reset-password",
    "email",
    // The account routes: confirming the password, two-factor authentication and its codes. PHP lets
    // only `user/confirm-password` through, so nobody could turn 2FA on before onboarding.
    "user",
    "two-factor-challenge",
    "invite",
    "invitations",
    "onboarding",
    "workspaces",
    "gh",
    "build",
    "storage",
    "settings",
    // A client's contact belongs to no workspace, ever.
    "portal",
];

/// Runs right after `resolve_workspace`, as in PHP's web group. Guests, users with a workspace, the
/// onboarding and sign-out routes, and requests that expect JSON pass; every other request of a user
/// without a workspace is redirected to onboarding.
#[middleware]
pub async fn require_workspace(
    door: Result<CurrentWorkspace, laravel::Error>,
    request: Request,
    next: Next,
) -> Response {
    // `resolve_workspace` leaves a guest (or a route that skips it) without a resolution, which is
    // not a `403`; only a user it found no workspace for is.
    let has_no_workspace = door.is_err_and(|error| error.status() == 403);
    if !has_no_workspace || is_allowed(&request) || request.expects_json() {
        return next.run(request).await;
    }

    Redirect::route(workspaces::onboarding, ()).into_response()
}

/// PHP's `ALLOWED_ROUTE_NAMES` (`onboarding`, `workspaces.store`, `workspace.switch`, the invitation
/// pages, `logout`, `dashboard`) and `ALLOWED_PREFIXES`.
fn is_allowed(request: &Request) -> bool {
    // PHP answers an unknown URL with a 404 before any web middleware runs.
    request
        .current_route()
        .is_some_and(|route| route.uri().trim_start_matches('/') == "{fallback}")
        || request.route_is(workspaces::onboarding)
        || request.route_is(workspaces::store)
        || request.route_is(workspaces::switch)
        || request.route_is(dashboard::show)
        || ALLOWED_PREFIXES
            .iter()
            .any(|prefix| request.resembles(prefix) || request.resembles(&format!("{prefix}/*")))
}
