use laravel::auth::Authenticated;
use laravel::axum::body::Bytes;
use laravel::axum::response::{IntoResponse, Response};
use laravel::http::{HeaderValue, StatusCode, header};
use laravel::prelude::*;
use serde_json::Value;

use crate::mcp::{self, McpContext, McpReply, Registry};
use crate::models::User;

pub async fn store(Authenticated(user): Authenticated<User>, registry: Inject<Registry>, body: Bytes) -> Response {
    let ctx = McpContext { user };

    match mcp::handle(&registry, &ctx, &body).await {
        McpReply::Json(body) => json(StatusCode::OK, &body),
        McpReply::Initialized { body, session_id } => {
            let mut response = json(StatusCode::OK, &body);
            if let Ok(value) = HeaderValue::from_str(&session_id) {
                response.headers_mut().insert("mcp-session-id", value);
            }
            response
        }
        McpReply::Accepted => raw_json(StatusCode::ACCEPTED, String::new()),
    }
}

/// PHP's `405` for `/mcp`: an empty HTML response that allows only `POST`.
pub async fn method_not_allowed() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::ALLOW, "POST"),
        ],
    )
        .into_response()
}

fn json(status: StatusCode, body: &Value) -> Response {
    // PHP's json_encode escapes `/`, and a `/` can only occur inside a JSON string...
    raw_json(status, body.to_string().replace('/', "\\/"))
}

fn raw_json(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}
