use laravel::prelude::*;

use crate::modules::issues::handlers;

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`
/// (`verified` is not ported in Phase 0), with the workspace resolved by the `web` group.
pub fn routes(route: &mut Router) {
    route.get("/issues", handlers::index);
}
