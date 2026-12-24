use laravel::inertia::{self, props};
use laravel::prelude::*;

use super::queries::Map;
use crate::core::workspace::CurrentWorkspace;
use crate::modules::github::app;
use crate::modules::graphs::models::Graph;

const SPANS: [i64; 3] = [7, 30, 90];
const DEFAULT_SPAN: i64 = 30;

#[laravel::query]
pub struct Shown {
    days: Option<String>,
}

/// Names issues of every project, so guests get the drawn graphs instead.
pub async fn index(ws: CurrentWorkspace, Query(shown): Query<Shown>) -> laravel::Result<Response> {
    if !ws.is_editor() {
        return Ok(Redirect::to("/map").into_response());
    }
    let days = shown
        .days
        .and_then(|days| days.parse().ok())
        .filter(|days| SPANS.contains(days))
        .unwrap_or(DEFAULT_SPAN);
    let page = inertia::render(
        "changes/Index",
        props! {
            map => Map::of(&ws, days).await?.json(),
            app_configured => app::is_configured(),
            is_admin => ws.is_admin(),
            has_graphs => ws.query::<Graph>().exists().await?,
        },
    );
    Ok(page.into_response())
}
