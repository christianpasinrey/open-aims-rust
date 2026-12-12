use laravel::prelude::*;

use crate::modules::projects::{milestones, write};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
pub fn routes(route: &mut Router) {
    route.post("/projects", write::store);
    route.patch("/projects/{slug}", write::update);
    route.post("/projects/{slug}/milestones", milestones::store);
    route.patch("/projects/{slug}/milestones/{milestone}", milestones::update);
}
