use laravel::prelude::*;

use crate::modules::issues::{detail, handlers, inbox, preview, write};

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
}
