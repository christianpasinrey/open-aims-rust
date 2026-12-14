use laravel::http::middleware::{LimitBody, Throttle};
use laravel::prelude::*;

use crate::oauth::handlers as oauth;

/// The authorization server's endpoints, outside the `web` group: no session, CSRF or prefix.
pub fn routes(route: &mut Router) {
    // PHP's `Mcp::oauthRoutes()`, plus the token and revocation endpoints Passport served. Called
    // by MCP clients, not browsers, so they stay outside the session and its CSRF check.
    route.get("/.well-known/oauth-protected-resource", oauth::protected_resource);
    route.get(
        "/.well-known/oauth-protected-resource/{*path}",
        oauth::nested_protected_resource,
    );
    route.get("/.well-known/oauth-authorization-server", oauth::authorization_server);
    route.get(
        "/.well-known/oauth-authorization-server/{*path}",
        oauth::nested_authorization_server,
    );
    route
        .post("/oauth/register", oauth::register)
        .middleware(Throttle::per_minute(10).bucket("oauth-register"));
    // A coarse flood cap per address; the handler limits each client per address to 60 a minute.
    route
        .post("/oauth/token", oauth::token)
        .middleware(Throttle::per_minute(600).bucket("oauth-token"));
    route
        .post("/oauth/revoke", oauth::revoke)
        .middleware(Throttle::per_minute(600).bucket("oauth-revoke"));

    // PHP's `gh/webhook`, CSRF-exempt and outside the `web` group there too: GitHub calls it, and
    // the signature header is its credential. D99: a delivery may be as large as GitHub sends them
    // (25 MB), on this route only.
    route
        .post("/gh/webhook", crate::modules::github::handlers::webhook)
        .middleware(LimitBody::megabytes(25));
}
