use laravel::prelude::*;

use crate::modules::projects::{list, milestone_show, preview, show};

/// The four read routes, inside the `web` group's `Authenticate` routes: PHP's
/// `['web', 'auth', 'verified']`, with the workspace resolved by the `web` group. The write routes
/// live in their own file.
pub fn read_routes(route: &mut Router) {
    route.get("/projects", list::index);
    route.get("/projects/{slug}", show::show);
    route.get("/projects/{slug}/preview", preview::show);
    route.get("/projects/{slug}/milestones/{milestone}", milestone_show::show);
}
