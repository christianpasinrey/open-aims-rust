//! A client's contact uses the portal and their own account, and nothing else.

use laravel::auth::Auth;
use laravel::http::{Method, Next, middleware};
use laravel::prelude::*;

use crate::http::handlers::auth as login;
use crate::models::User;

/// Route patterns as they are registered, so the path a request spells cannot dodge them.
const ALLOWED: [&str; 12] = [
    "/portal",
    "/logout",
    "/settings/profile",
    "/settings/security",
    "/settings/password",
    "/settings/appearance",
    "/user/confirm-password",
    "/user/confirmed-password-status",
    "/user/confirmed-two-factor-authentication",
    "/support/files/{file}",
    "/review/media/{delivery}/{media}",
    // An address that is no route: the `404` of everybody.
    "/{fallback}",
];
const ALLOWED_PREFIXES: [&str; 3] = ["/portal/", "/email/", "/user/two-factor-"];

/// Fails closed: a route that is not listed is refused, so a new one never opens to clients by
/// accident. Runs before `resolve_workspace`. A disabled account is signed out on its next request.
#[middleware]
pub async fn confine_clients(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    let Some(user) = auth.user().await? else {
        return Ok(next.run(request).await);
    };
    if user.disabled_at.is_some() {
        auth.logout().await?;
        if request.expects_json() {
            return Err(laravel::abort(401));
        }
        return Ok(Redirect::route(login::create, ()).into_response());
    }
    if user.client_id.is_none() || is_allowed(&request) {
        return Ok(next.run(request).await);
    }
    if request.method() == Method::GET && !request.expects_json() {
        return Ok(Redirect::to("/portal").into_response());
    }
    Err(laravel::abort(403))
}

fn is_allowed(request: &Request) -> bool {
    request.current_route().is_some_and(|route| {
        let uri = route.uri();
        ALLOWED.contains(&uri) || ALLOWED_PREFIXES.iter().any(|prefix| uri.starts_with(prefix))
    })
}
