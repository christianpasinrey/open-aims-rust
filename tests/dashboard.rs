//! `/dashboard`: PHP's `Route::redirect('dashboard', '/issues')` answers every verb with a 302.

use app::models::User;
use laravel::http::Method;
use laravel::testing::prelude::*;

/// The seven verbs Wayfinder lists for the PHP route (`resources/js/routes/index.ts`): `route:list`
/// shows `GET|HEAD|POST|PUT|PATCH|DELETE|OPTIONS`.
const VERBS: [Method; 7] = [
    Method::GET,
    Method::HEAD,
    Method::POST,
    Method::PUT,
    Method::PATCH,
    Method::DELETE,
    Method::OPTIONS,
];

#[laravel::test]
async fn every_verb_redirects_a_signed_in_user_to_the_issues(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for verb in VERBS {
        app.request(verb.clone(), "/dashboard")
            .acting_as(&user)
            .await
            .assert_status(302)
            .assert_redirect_to("/issues");
    }

    Ok(())
}

#[laravel::test]
async fn every_verb_sends_a_guest_to_the_login_page(app: Application) -> laravel::Result<()> {
    for verb in VERBS {
        app.request(verb.clone(), "/dashboard")
            .await
            .assert_status(302)
            .assert_redirect_to("/login");
    }

    Ok(())
}

/// PHP's `VerifyCsrfToken` runs before the redirect, so a state-changing verb without a valid token is
/// a 419 there. The framework lets a non-GET request through when it is `Sec-Fetch-Site: same-origin` or carries the
/// session token, and otherwise answers 403 with `x-csrf-error` (a difference recorded in framework-notes).
#[laravel::test]
async fn state_changing_verbs_are_csrf_protected(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for verb in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
        app.request(verb.clone(), "/dashboard")
            .acting_as(&user)
            .header("sec-fetch-site", "cross-site")
            .await
            .assert_status(403)
            .assert_header("x-csrf-error", "token-mismatch");
    }

    Ok(())
}
