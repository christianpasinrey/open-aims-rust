use laravel::prelude::*;

use crate::modules::workspaces::handlers;

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`
/// (`verified` is not ported in Phase 0), with the workspace resolved by the `web` group.
pub fn routes(route: &mut Router) {
    route.get("/onboarding", handlers::onboarding);
    route.get("/workspace/members", handlers::members);
    route.get("/workspace/settings", handlers::settings);
    route.post("/workspaces", handlers::store);
    route.post("/workspace/switch", handlers::switch);
    route.patch("/workspace/{slug}", handlers::update);
}
