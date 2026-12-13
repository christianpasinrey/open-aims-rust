use laravel::prelude::*;

use crate::modules::favourites::handlers;

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
pub fn routes(route: &mut Router) {
    route.post("/favourites/toggle", handlers::toggle);
    route.patch("/favourites/{id}", handlers::update);
    route.delete("/favourites/{id}", handlers::destroy);
}
