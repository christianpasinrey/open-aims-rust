use laravel::auth::Authenticate;
use laravel::http::Method;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::guards::{McpTokens, mcp_challenge};
use crate::http::handlers::mcp;
use crate::oauth::handlers as oauth;

/// No session, CSRF or prefix: `/mcp` is a stateless JSON-RPC endpoint, like PHP's `auth:api` route.
pub fn routes(route: &mut Router) {
    route
        .middleware((mcp_challenge, Authenticate::via::<McpTokens>()))
        .group(|route| {
            route.post("/mcp", mcp::store);
        });

    // Outside the guard: PHP refuses the method before authenticating...
    route.on(
        &[Method::GET, Method::PUT, Method::PATCH, Method::DELETE],
        "/mcp",
        mcp::method_not_allowed,
    );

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
}
