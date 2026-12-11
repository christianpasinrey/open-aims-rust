use laravel::prelude::*;

use crate::modules::teams::handlers::{members, teams};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`
/// (`verified` is not ported, see `docs/framework-notes.md`), with the workspace resolved by the
/// `web` group.
pub fn routes(route: &mut Router) {
    route.post("/teams", teams::store);
    route.get("/workspace/teams", teams::index);
    route.get("/teams/{key}/members", members::index);
    route.post("/teams/{key}/members", members::store);
    route.delete("/teams/{key}/members/{user_id}", members::destroy);
    route.get("/teams/{key}/settings", teams::settings);
    route.patch("/teams/{key}", teams::update);
}
