//! PHP's `PlanRawController`: the plan's body, served as it is stored.
//!
//! The body is HTML written by workspace members, served from the application's own origin. PHP
//! sends `nosniff` and the content type only; this adds `Content-Security-Policy: sandbox ...` (ruling
//! D9), so a script in a plan runs in an opaque origin and cannot read the session or call the app as
//! the reader. See "Before production" in `docs/framework-notes.md` for what is still missing.

use laravel::prelude::*;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::plans::models::Plan;

/// Opaque origin, scripts and popups allowed: a plan may be an interactive document, but never the app.
const CONTENT_SECURITY_POLICY: &str = "sandbox allow-scripts allow-popups";

/// `GET /plans/{plan}/raw`. Another workspace's plan, the plan of a trashed issue or project, a
/// non-numeric segment and an unknown id are all `404` (PHP: `$plan->planable` is null, or the segment
/// names no row).
pub async fn raw(ws: CurrentWorkspace, Params(plan): Params<String>) -> laravel::Result<Response> {
    let Some(id) = numeric_id(&plan) else {
        return Err(laravel::abort(404));
    };
    // The door hides a plan whose issue or project is trashed, or whose type it does not list.
    let Some(plan) = ws.query::<Plan>().filter(Plan::id.eq(id)).first().await? else {
        return Err(laravel::abort(404));
    };

    let content_type = if plan.format == "html" {
        "text/html; charset=UTF-8"
    } else {
        "text/plain; charset=UTF-8"
    };
    Ok(plan
        .content
        .into_response()
        .with_header("content-type", content_type)
        .with_header("x-content-type-options", "nosniff")
        .with_header("cache-control", "no-cache, private")
        .with_header("content-security-policy", CONTENT_SECURITY_POLICY))
}

/// PHP's implicit binding looks the segment up as an id; only digits can name a row here.
fn numeric_id(segment: &str) -> Option<u64> {
    if segment.is_empty() || !segment.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    segment.parse().ok()
}
