//! A narrow OAuth 2.1 authorization server for MCP clients: dynamic registration of public
//! clients, the authorization-code grant with mandatory PKCE (S256), refresh-token rotation with
//! reuse detection, and revocation. Opaque tokens; only their SHA-256 is stored.

pub mod connections;
pub mod handlers;
pub mod models;
pub mod personal_tokens;
pub mod pkce;
pub mod prune;
pub mod redirect_uri;
pub mod tokens;

use laravel::http::{HeaderValue, IntoResponse, StatusCode, header};
use laravel::prelude::*;
use serde_json::json;

/// The one scope there is. `mcp:use`, which laravel/mcp advertises, is an alias of it.
pub const SCOPE: &str = "mcp";
pub const ADVERTISED_SCOPE: &str = "mcp:use";

/// The scope a request asks for, normalised; `None` when it asks for anything else.
pub fn normalise_scope(requested: Option<&str>) -> Option<&'static str> {
    let requested = requested.map(str::trim).unwrap_or_default();
    if requested.is_empty() {
        return Some(SCOPE);
    }

    requested
        .split(' ')
        .filter(|scope| !scope.is_empty())
        .all(|scope| scope == SCOPE || scope == ADVERTISED_SCOPE)
        .then_some(SCOPE)
}

/// The issuer identifier: the application URL, as PHP's `url('/')` renders it.
pub fn issuer() -> String {
    laravel::config().app.url.trim_end_matches('/').to_owned()
}

/// An RFC 6749 error. `description` is for developers and never echoes a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthError {
    pub kind: ErrorKind,
    pub description: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    InvalidRequest,
    InvalidClient,
    InvalidGrant,
    UnsupportedGrantType,
    UnsupportedResponseType,
    InvalidScope,
    AccessDenied,
    InvalidRedirectUri,
    InvalidClientMetadata,
}

impl ErrorKind {
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidClient => "invalid_client",
            Self::InvalidGrant => "invalid_grant",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::UnsupportedResponseType => "unsupported_response_type",
            Self::InvalidScope => "invalid_scope",
            Self::AccessDenied => "access_denied",
            Self::InvalidRedirectUri => "invalid_redirect_uri",
            Self::InvalidClientMetadata => "invalid_client_metadata",
        }
    }

    const fn status(self) -> StatusCode {
        match self {
            Self::InvalidClient => StatusCode::UNAUTHORIZED,
            _ => StatusCode::BAD_REQUEST,
        }
    }

    pub const fn with(self, description: &'static str) -> OAuthError {
        OAuthError {
            kind: self,
            description,
        }
    }
}

impl IntoResponse for OAuthError {
    fn into_response(self) -> Response {
        let body = json!({ "error": self.kind.code(), "error_description": self.description });

        no_store(Response::new(Json(body)).with_status(self.kind.status()))
    }
}

/// RFC 6749 section 5.1: token responses must not be cached.
pub fn no_store(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_normalise_to_mcp() {
        assert_eq!(normalise_scope(None), Some("mcp"));
        assert_eq!(normalise_scope(Some("")), Some("mcp"));
        assert_eq!(normalise_scope(Some("mcp:use")), Some("mcp"));
        assert_eq!(normalise_scope(Some("mcp mcp:use")), Some("mcp"));
        assert_eq!(normalise_scope(Some("mcp admin")), None);
        assert_eq!(normalise_scope(Some("admin")), None);
    }
}
