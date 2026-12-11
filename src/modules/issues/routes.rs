use laravel::http::middleware::LimitUploads;
use laravel::prelude::*;

use crate::modules::issues::{detail, handlers, preview, resources, write};

/// PHP accepts a file of 25 MB (`max:25600`); the framework's own limit for a form is 16 MB.
const UPLOAD_LIMIT_MB: usize = 26;

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`
/// (`verified` is not ported in Phase 0), with the workspace resolved by the `web` group.
pub fn routes(route: &mut Router) {
    route.get("/issues", handlers::index);
    route.post("/issues", write::store);
    route.patch("/issues/{identifier}", write::update);
    route.post("/issues/{identifier}/archive", write::archive);
    route.post("/issues/{identifier}/unarchive", write::unarchive);
    route.delete("/issues/{identifier}", write::destroy);
    // Task 2.3
    route.get("/issues/{identifier}", detail::show);
    route.get("/issues/{identifier}/preview", preview::show);

    // ---- Phase 2 task 4 ----
    route
        .post("/issues/{identifier}/resources", resources::store)
        .middleware(LimitUploads::megabytes(UPLOAD_LIMIT_MB));
    route.delete("/issues/{identifier}/resources/{id}", resources::destroy);
}
