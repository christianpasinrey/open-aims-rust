use laravel::prelude::*;

use crate::modules::views::{list, show, write};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
pub fn routes(route: &mut Router) {
    route.get("/views", list::index);
    route.post("/views", write::store);
    route.get("/views/{view}", show::show);
    route.patch("/views/{view}", write::update);
    route.delete("/views/{view}", write::destroy);
    route.post("/views/{view}/favorite", write::favorite);
}
