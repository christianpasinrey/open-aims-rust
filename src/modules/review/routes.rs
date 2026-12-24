use laravel::auth::Authenticate;
use laravel::http::middleware::{LimitUploads, Throttle, Timeout};
use laravel::prelude::*;

use super::evidence::{self, MAX_MB};
use super::{handlers, page};
use crate::http::guards::McpTokens;

/// A video of the largest size over a slow line.
const UPLOAD_TIMEOUT_MINUTES: i64 = 30;

pub fn routes(route: &mut Router) {
    route.get("/decide", page::index);
    route.post("/deliveries/{delivery}/approve", handlers::approve);
    route.post("/deliveries/{delivery}/return", handlers::send_back);
    route.post("/deliveries/{delivery}/share", handlers::share);
    route
        .post("/deliveries/{delivery}/media", handlers::add_media)
        .middleware(LimitUploads::megabytes(MAX_MB + 1))
        .middleware(Timeout::after(UPLOAD_TIMEOUT_MINUTES.minutes()));
    route.post("/issues/{identifier}/criteria", handlers::save_criteria);
    route.post("/issues/{identifier}/variants", handlers::create_variants);
    route.post("/issues/{identifier}/decision", handlers::choose_variant);
    route.post("/ideas/{identifier}/decide", handlers::decide_idea);
    route.post("/questions/{question}/answer", handlers::answer_question);
    route.get("/review/media/{delivery}/{media}", evidence::show);
}

/// Inside the portal's group.
pub fn portal_routes(route: &mut Router) {
    route
        .post(
            "/portal/tareas/{identifier}/entregas/{delivery}/veredicto",
            handlers::client_verdict,
        )
        .middleware(Throttle::per_minute(20).bucket("portal-verdicts"));
}

/// Outside the `web` group: agents and scripts send files with the token they use for MCP.
pub fn api(route: &mut Router) {
    route
        .post("/api/deliveries/{delivery}/media", handlers::upload)
        .middleware((
            Authenticate::via::<McpTokens>(),
            Throttle::per_minute(60).bucket("delivery-media"),
        ))
        .middleware(LimitUploads::megabytes(MAX_MB + 1))
        .middleware(Timeout::after(UPLOAD_TIMEOUT_MINUTES.minutes()));
}
