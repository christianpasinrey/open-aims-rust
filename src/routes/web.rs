use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::{Throttle, ValidateSignature};
use laravel::prelude::*;

use crate::http::handlers::{auth, dashboard, email_verification, new_password, password_reset_link, welcome};
use crate::modules::issues::routes as issues;
use crate::oauth::handlers as oauth;

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::create);
        route.post("/login", auth::store);
        route.get("/forgot-password", password_reset_link::create);
        route.post("/forgot-password", password_reset_link::store);
        route.get("/reset-password/{token}", new_password::create);
        route.post("/reset-password", new_password::store);
    });

    // PHP also applies `verified` here; it never blocks, because PHP's `User` is not `MustVerifyEmail`.
    route.middleware(Authenticate).group(|route| {
        route.post("/logout", auth::destroy);
        route.get("/dashboard", dashboard::show);
        issues::routes(route);
        route.get("/oauth/authorize", oauth::show);
        route.post("/oauth/authorize", oauth::store);

        // PHP's `throttle:6,1` keeps one counter per user for every route with that limit, as an
        // unnamed `Throttle` does; the signature is checked before the throttle, as in PHP...
        route.get("/email/verify", email_verification::notice);
        route
            .get("/email/verify/{id}/{hash}", email_verification::verify)
            .middleware(ValidateSignature)
            .middleware(Throttle::per_minute(6));
        route
            .post("/email/verification-notification", email_verification::resend)
            .middleware(Throttle::per_minute(6));
    });

    route.fallback(async || laravel::abort(404));
}
