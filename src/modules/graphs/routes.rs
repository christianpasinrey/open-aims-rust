use laravel::prelude::*;

use crate::modules::graphs::handlers;

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
/// PHP's `whereIn('type', ..)` and `whereNumber` constraints are checked in the handlers (a `404`
/// before anything else, as the router's).
pub fn routes(route: &mut Router) {
    route.get("/map", handlers::map_page);
    route.get("/graphs/owners/{type}/{id}", handlers::owner_graphs);
    route.get("/graphs/map", handlers::map);
    route.get("/graphs/{graph}", handlers::show);
    route.get("/graphs/{graph}/impact", handlers::impact);
}
