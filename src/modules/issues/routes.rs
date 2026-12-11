use laravel::http::middleware::{LimitUploads, Timeout};
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::modules::issues::{detail, handlers, inbox, preview, resources, write};

/// PHP accepts a file of 25 MB (`max:25600`); the framework's own limit for a form is 16 MB.
const UPLOAD_LIMIT_MB: usize = 26;

/// The framework's 30 s handler timeout also covers reading the body, which a client on a slow
/// uplink needs minutes for (26 MB at 1 Mbit/s is about 3.5 minutes). Only this route gets more.
/// The framework offers no way to read a route's middleware back, so no test can see this line:
/// `a_request_dropped_after_the_file_was_written_leaves_no_file` shows that a route's `Timeout`
/// drops the handler, and the number is pinned by this comment and framework-notes.
const UPLOAD_TIMEOUT_SECONDS: i64 = 300;

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`
/// (`verified` is not ported in Phase 0), with the workspace resolved by the `web` group.
pub fn routes(route: &mut Router) {
    route.get("/inbox", inbox::index);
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
        .middleware(LimitUploads::megabytes(UPLOAD_LIMIT_MB))
        .middleware(Timeout::after(UPLOAD_TIMEOUT_SECONDS.seconds()));
    route.delete("/issues/{identifier}/resources/{id}", resources::destroy);
}
