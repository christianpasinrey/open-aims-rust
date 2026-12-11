use laravel::auth::Authenticate;
use laravel::http::Method;
use laravel::prelude::*;

use crate::http::guards::{McpTokens, mcp_challenge};
use crate::http::handlers::mcp;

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
}
