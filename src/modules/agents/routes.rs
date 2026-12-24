use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use super::{manage, page};
use crate::http::middleware::require_password;

pub fn routes(route: &mut Router) {
    route.get("/agents", page::index);
    route
        .get("/agents/confirm-password", manage::confirmed)
        .middleware(require_password);
    route
        .middleware((require_password, Throttle::per_minute(20).bucket("agent-secrets")))
        .group(|route| {
            route.post("/agents", manage::store);
            route.post("/agents/{agent}/token", manage::token);
            route.put("/agents/{agent}/webhook", manage::webhook);
        });
    route.patch("/agents/{agent}", manage::update);
    route.post("/agents/{agent}/revoke", manage::revoke);
    route.delete("/agents/{agent}", manage::destroy);
    route.put("/agents-instructions", manage::instructions);
}
