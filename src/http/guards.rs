use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::http::{HeaderValue, Next, StatusCode, header, middleware};
use laravel::prelude::*;

use crate::models::User;
use crate::oauth;

/// The guard for `/mcp`: an OAuth access token, presented as a bearer token, that is unrevoked,
/// unexpired and carries the `mcp` scope.
#[singleton]
pub struct McpTokens;

impl RequestGuard for McpTokens {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        match request.bearer_token() {
            Some(token) => oauth::tokens::user_for(token).await,
            None => Ok(None),
        }
    }
}

/// Adds the RFC 6750 / RFC 9728 challenge to the guard's `401`, so an MCP client can discover
/// the authorization server. PHP sends no such header; the MCP authorization spec requires it.
#[middleware]
pub async fn mcp_challenge(mut request: Request, next: Next) -> Response {
    let presented_token = request.header(header::AUTHORIZATION).is_some();
    // Without a JSON `Accept`, the framework would send a guest to the login page; an MCP client
    // needs the `401` and its challenge to find the authorization server...
    if !request
        .header(header::ACCEPT)
        .is_some_and(|accept| accept.contains("json"))
    {
        request
            .headers_mut()
            .insert(header::ACCEPT, HeaderValue::from_static("application/json"));
    }
    // RFC 9728 section 3.1: the document whose `resource` is the URL the client called...
    let metadata = format!(
        "{}/.well-known/oauth-protected-resource{}",
        oauth::issuer(),
        request.path()
    );
    let mut response = next.run(request).await;

    if response.status() == StatusCode::UNAUTHORIZED {
        let challenge = if presented_token {
            format!(r#"Bearer resource_metadata="{metadata}", error="invalid_token""#)
        } else {
            format!(r#"Bearer resource_metadata="{metadata}""#)
        };
        if let Ok(value) = HeaderValue::from_str(&challenge) {
            response.headers_mut().insert(header::WWW_AUTHENTICATE, value);
        }
    }

    response
}
