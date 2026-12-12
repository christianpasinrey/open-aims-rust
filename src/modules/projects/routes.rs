use laravel::prelude::*;

use crate::modules::projects::{labels, lifecycle, members, milestones, write};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
pub fn routes(route: &mut Router) {
    route.post("/projects", write::store);
    route.patch("/projects/{slug}", write::update);
    route.post("/projects/{slug}/milestones", milestones::store);
    route.patch("/projects/{slug}/milestones/{milestone}", milestones::update);
    route.delete("/projects/{slug}", lifecycle::destroy);
    route.post("/projects/{slug}/restore", lifecycle::restore);
    route.delete("/projects/{slug}/force", lifecycle::force_destroy);
    route.post("/projects/{slug}/members", members::store);
    route.delete("/projects/{slug}/members/{userId}", members::destroy);
    route.post("/projects/{slug}/labels", labels::store);
    route.delete("/projects/{slug}/labels/{labelId}", labels::destroy);
}
