use laravel::prelude::*;

use crate::modules::teams::labels::handlers;

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
/// PHP's `where('id', '\d+')` and `where('key', '[A-Za-z0-9]+')` are the `u64` and the lookup:
/// a segment that does not fit finds nothing and answers `404`.
pub fn routes(route: &mut Router) {
    route.get("/labels/{id}/preview", handlers::preview);
    route.get("/teams/{key}/labels", handlers::index);
    route.post("/teams/{key}/labels", handlers::store);
    route.patch("/labels/{id}", handlers::update);
    route.delete("/labels/{id}", handlers::destroy);
}
