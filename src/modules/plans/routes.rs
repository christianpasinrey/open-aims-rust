use laravel::prelude::*;

use crate::modules::plans::handlers;

/// Registered inside the `web` group's `Authenticate` routes, as PHP's `['auth', 'verified']`.
pub fn routes(route: &mut Router) {
    route.get("/plans/{plan}/raw", handlers::raw);
}
