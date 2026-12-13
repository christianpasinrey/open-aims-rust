use laravel::prelude::*;

use crate::modules::initiatives::{list, show, write};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
pub fn routes(route: &mut Router) {
    route.get("/initiatives", list::index);
    route.post("/initiatives", write::store);
    route.get("/initiatives/{slug}", show::show);
    route.patch("/initiatives/{slug}", write::update);
    route.post("/initiatives/{slug}/projects", write::attach_project);
    route.delete("/initiatives/{slug}/projects/{project}", write::detach_project);
}
