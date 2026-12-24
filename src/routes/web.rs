use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::{Throttle, ValidateSignature};
use laravel::prelude::*;

use crate::actions::github_oauth::CALLBACK_PATH;
use crate::http::handlers::{
    auth, confirmable_password, confirmed_password_status, confirmed_two_factor_authentication, dashboard,
    email_verification, github_oauth, new_password, password_reset_link, recovery_codes, settings,
    two_factor_authentication, two_factor_challenge, two_factor_qr_code, two_factor_secret_key, welcome,
};
use crate::http::middleware::{require_password, resolve_workspace};
use crate::modules::agents::routes as agents;
use crate::modules::changes::routes as changes;
use crate::modules::clients::routes as clients;
use crate::modules::cycles::routes as cycles;
use crate::modules::favourites::routes as favourites;
use crate::modules::graphs::routes as graphs;
use crate::modules::initiatives::routes as initiatives;
use crate::modules::issues::routes as issues;
use crate::modules::offers::routes as offers;
use crate::modules::plans::routes as plans;
use crate::modules::projects::read_routes::read_routes as project_read_routes;
use crate::modules::projects::routes as projects;
use crate::modules::review::routes as review;
use crate::modules::support::routes as support;
use crate::modules::teams::labels::routes as labels;
use crate::modules::teams::routes as teams;
use crate::modules::views::routes as views;
use crate::modules::workspaces::routes as workspaces;
use crate::oauth::handlers as oauth;

/// One counter per client address for the four guest POSTs that cost a hash, a mail or a code check.
/// PHP limits only per identity (the email, the pending login), which a client rotating those never
/// meets; this is the stricter cap on top. Guests are keyed by the address behind the trusted proxies.
fn per_address() -> Throttle {
    Throttle::per_minute(30).bucket("guest-ip")
}

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::create);
        route.post("/login", auth::store).middleware(per_address());
        route.get("/forgot-password", password_reset_link::create);
        route
            .post("/forgot-password", password_reset_link::store)
            .middleware((per_address(), Throttle::per_minute(5).bucket("forgot-password")));
        route.get("/reset-password/{token}", new_password::create);
        route
            .post("/reset-password", new_password::store)
            .middleware(per_address());
        // PHP's `two-factor` limiter (5 a minute per pending login) is counted in the handler...
        route.get("/two-factor-challenge", two_factor_challenge::create);
        route
            .post("/two-factor-challenge", two_factor_challenge::store)
            .middleware(per_address());
    });

    // Open to guests and to signed-in users alike, as PHP's `web`-only routes: sign-in starts here.
    route.get("/gh/redirect", github_oauth::redirect);
    route.get(CALLBACK_PATH, github_oauth::callback);

    // PHP's `['web', 'throttle:10,1']` invitation links: open to guests and to signed-in users alike.
    workspaces::guest_routes(route, per_address());

    clients::portal_routes(route);

    // PHP also applies `verified` here; it never blocks, because PHP's `User` is not `MustVerifyEmail`.
    route.middleware(Authenticate).group(|route| {
        // PHP's `ResolveWorkspace` also answers 403 here; a user whose workspace was taken away
        // must still be able to sign out, so logout skips it.
        route
            .post("/logout", auth::destroy)
            .without_middleware::<resolve_workspace>();
        route.delete("/gh/disconnect", github_oauth::disconnect);
        crate::modules::github::install::routes(route);
        // PHP's `Route::redirect` answers every verb.
        route.any("/dashboard", dashboard::show);
        issues::routes(route);
        clients::routes(route);
        offers::routes(route);
        support::routes(route);
        agents::routes(route);
        review::routes(route);
        changes::routes(route);
        cycles::routes(route);
        favourites::routes(route);
        views::routes(route);
        plans::routes(route);
        crate::modules::media::routes(route);
        project_read_routes(route);
        projects::routes(route);
        initiatives::routes(route);
        labels::routes(route);
        teams::routes(route);
        workspaces::routes(route);
        graphs::routes(route);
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

        route.get("/user/confirm-password", confirmable_password::create);
        route.post("/user/confirm-password", confirmable_password::store);
        route.get("/user/confirmed-password-status", confirmed_password_status::show);

        // PHP's `routes/settings.php`.
        route.any("/settings", settings::index);
        route.get("/settings/profile", settings::profile::edit);
        route.patch("/settings/profile", settings::profile::update);
        route.delete("/settings/profile", settings::profile::destroy);
        route
            .put("/settings/password", settings::security::update)
            .middleware(Throttle::per_minute(6));
        route.get("/settings/appearance", settings::appearance);
        route.get("/settings/developer", settings::developer::show);
        route.post("/settings/developer/clients/dedupe", settings::developer::dedupe);
        route.post(
            "/settings/developer/clients/{clientId}/keep-latest",
            settings::developer::keep_latest,
        );
        route.delete("/settings/developer/clients/{clientId}", settings::developer::destroy);
        route.get("/settings/developer/tokens", settings::personal_tokens::index);
        route
            .post("/settings/developer/tokens", settings::personal_tokens::store)
            .middleware((require_password, Throttle::per_minute(10)));
        // The token forms call the endpoint with `fetch()`, which gets a 423: they send the browser
        // here, which confirms the password and comes back to the page.
        route
            .get("/settings/developer/confirm-password", settings::developer::confirmed)
            .middleware(require_password);
        route.delete(
            "/settings/developer/tokens/{tokenId}",
            settings::personal_tokens::destroy,
        );

        // Fortify's `confirmPassword` option puts every two-factor endpoint, and the security
        // page, behind `password.confirm`.
        route.middleware(require_password).group(|route| {
            route.post("/user/two-factor-authentication", two_factor_authentication::store);
            route.delete("/user/two-factor-authentication", two_factor_authentication::destroy);
            route.post(
                "/user/confirmed-two-factor-authentication",
                confirmed_two_factor_authentication::store,
            );
            route.get("/user/two-factor-qr-code", two_factor_qr_code::show);
            route.get("/user/two-factor-secret-key", two_factor_secret_key::show);
            route.get("/user/two-factor-recovery-codes", recovery_codes::index);
            route.post("/user/two-factor-recovery-codes", recovery_codes::store);
            route.get("/settings/security", settings::security::edit);
        });
    });

    route.fallback(async || laravel::abort(404));
}
