//! The GitHub App's endpoints (PHP's `GithubAppController`).

use laravel::axum::body::Bytes;
use laravel::axum::http::HeaderMap;
use laravel::axum::response::{IntoResponse, Response};
use laravel::http::StatusCode;
use serde_json::json;

use super::ingest;

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or("")
}

/// `POST /gh/webhook`: GitHub's deliveries. Outside the `web` group (no session, no CSRF); the
/// `X-Hub-Signature-256` header is its only credential.
///
/// PHP's answers: `200 {"ok":true}`; `401` for a signature that does not verify; `422` for a
/// delivery it refuses. D87: never a `500`. A failure of ours answers `200`, so GitHub does not
/// mark the hook as failing for something a redelivery would not change; it is logged without the
/// payload.
pub async fn webhook(headers: HeaderMap, body: Bytes) -> Response {
    let event = header(&headers, "x-github-event");
    let outcome = ingest::receive(
        event,
        header(&headers, "x-github-delivery"),
        header(&headers, "x-hub-signature-256"),
        &body,
    )
    .await;
    let (status, body) = match outcome {
        Ok(outcome) if outcome.handled => (StatusCode::OK, json!({ "ok": true })),
        Ok(outcome) => {
            let reason = outcome.reason.unwrap_or_else(|| "rejected".to_owned());
            let status = if reason == "invalid signature" {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            (status, json!({ "ok": false, "reason": reason }))
        }
        Err(_) => {
            tracing::warn!(event_type = event, "github-app: webhook delivery not ingested");
            (StatusCode::OK, json!({ "ok": true }))
        }
    };
    (status, laravel::axum::Json(body)).into_response()
}
