use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{auth, dashboard, welcome};
use crate::modules::issues::routes as issues;
use crate::oauth::handlers as oauth;

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::create);
        route.post("/login", auth::store);
    });

    // PHP also applies `verified` here; email verification is not ported in Phase 0.
    route.middleware(Authenticate).group(|route| {
        route.post("/logout", auth::destroy);
        route.get("/dashboard", dashboard::show);
        issues::routes(route);
        route.get("/oauth/authorize", oauth::show);
        route.post("/oauth/authorize", oauth::store);
    });

    route.fallback(async || laravel::abort(404));
}
