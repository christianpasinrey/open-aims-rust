use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::modules::workspaces::handlers::{
    accept, discovery, inbox, invitations, join_requests, user_search, workspaces,
};

/// PHP's `['web', 'throttle:10,1']` routes, open to guests: the page of an invitation link and the
/// form that accepts it (which may create the account, so it also draws on the per-address bucket of
/// the other guest POSTs that cost a hash). Both share one counter, as PHP's unnamed throttle does.
pub fn guest_routes(route: &mut Router, per_address: Throttle) {
    route
        .get("/invite/{token}", accept::show)
        .middleware(Throttle::per_minute(10));
    route
        .post("/invite/{token}", accept::store)
        .middleware(Throttle::per_minute(10))
        .middleware(per_address);
}

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`
/// (`verified` is not ported, see `docs/framework-notes.md`), with the workspace resolved by the
/// `web` group.
pub fn routes(route: &mut Router) {
    route.get("/onboarding", workspaces::onboarding);
    route.get("/workspace/members", workspaces::members);
    route.get("/workspace/settings", workspaces::settings);
    route.post("/workspaces", workspaces::store);
    route.post("/workspace/switch", workspaces::switch);
    route.patch("/workspace/{slug}", workspaces::update);

    route.post("/workspace/invitations", invitations::store);
    route.get("/workspace/users/search", user_search::index);
    route.get("/workspaces/search", discovery::search);
    route.post("/workspaces/{slug}/join", discovery::join);
    route.get("/workspace/requests", join_requests::index);
    route.post("/workspace/requests/{id}/approve", join_requests::approve);
    route.post("/workspace/requests/{id}/reject", join_requests::reject);
    route.get("/invitations/pending", inbox::pending);
    route.post("/invitations/{id}/accept", inbox::accept);
    route.post("/invitations/{id}/decline", inbox::decline);
}
