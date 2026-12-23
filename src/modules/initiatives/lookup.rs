//! Finding an initiative: what the pages and the writes share.

use crate::core::workspace::CurrentWorkspace;
use crate::modules::initiatives::models::Initiative;

/// An initiative of the workspace by slug: "Initiative not found." (404) for anything else, an
/// initiative of another workspace included (PHP's `resolve`).
pub async fn initiative_by_slug(ws: &CurrentWorkspace, slug: &str) -> laravel::Result<Initiative> {
    ws.query::<Initiative>()
        .filter(Initiative::slug.eq(slug))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Initiative not found.")))
}
