use laravel::prelude::*;

use crate::modules::cycles::{list, show, write};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
/// The cycle resources (`/cycles/{number}/resources`) are task 3.5's.
pub fn routes(route: &mut Router) {
    route.get("/cycles", list::index);
    route.post("/cycles", write::store);
    route.get("/cycles/{number}", show::show);
    route.patch("/cycles/{number}", write::update);
}
