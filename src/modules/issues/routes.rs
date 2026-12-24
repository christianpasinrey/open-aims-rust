use laravel::http::middleware::{LimitUploads, Timeout};
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::modules::issues::{comments, detail, handlers, inbox, preview, resources, write};
use crate::modules::media::files::{UPLOAD_LIMIT_MB, UPLOAD_TIMEOUT_SECONDS};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`
/// (`verified` is not ported in Phase 0), with the workspace resolved by the `web` group.
pub fn routes(route: &mut Router) {
    route.get("/inbox", inbox::index);
    route.post("/inbox/read", inbox::read);
    route.get("/issues", handlers::index);
    route.post("/issues", write::store);
    route.patch("/issues/{identifier}", write::update);
    route.post("/issues/{identifier}/archive", write::archive);
    route.post("/issues/{identifier}/unarchive", write::unarchive);
    route.delete("/issues/{identifier}", write::destroy);
    route.get("/issues/{identifier}", detail::show);
    route.get("/issues/{identifier}/preview", preview::show);

    route.post("/issues/{identifier}/comments", comments::store);
    route
        .post("/issues/{identifier}/resources", resources::store)
        .middleware(LimitUploads::megabytes(UPLOAD_LIMIT_MB))
        .middleware(Timeout::after(UPLOAD_TIMEOUT_SECONDS.seconds()));
    route.delete("/issues/{identifier}/resources/{id}", resources::destroy);
}
