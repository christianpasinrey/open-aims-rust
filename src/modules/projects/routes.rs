use laravel::http::middleware::{LimitUploads, Timeout};
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::modules::media::files::{UPLOAD_LIMIT_MB, UPLOAD_TIMEOUT_SECONDS};
use crate::modules::projects::{backlog, labels, lifecycle, members, milestones, resources, write};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
pub fn routes(route: &mut Router) {
    route.post("/projects", write::store);
    route.patch("/projects/{slug}", write::update);
    route.put("/projects/{slug}/backlog/order", backlog::reorder);
    route.post("/projects/{slug}/milestones", milestones::store);
    route.patch("/projects/{slug}/milestones/{milestone}", milestones::update);
    route.delete("/projects/{slug}", lifecycle::destroy);
    route.post("/projects/{slug}/restore", lifecycle::restore);
    route.delete("/projects/{slug}/force", lifecycle::force_destroy);
    route.post("/projects/{slug}/members", members::store);
    route.delete("/projects/{slug}/members/{userId}", members::destroy);
    route.post("/projects/{slug}/labels", labels::store);
    route.delete("/projects/{slug}/labels/{labelId}", labels::destroy);

    // An upload route: the same body limit and timeout as the issue resources (see `media::files`).
    route
        .post("/projects/{slug}/resources", resources::store)
        .middleware(LimitUploads::megabytes(UPLOAD_LIMIT_MB))
        .middleware(Timeout::after(UPLOAD_TIMEOUT_SECONDS.seconds()));
    route.delete("/projects/{slug}/resources/{id}", resources::destroy);
}
