//! Password confirmation, as Fortify's `ConfirmablePasswordController` and
//! `ConfirmedPasswordStatusController` with Laravel's `RequirePassword` (`password.confirm`).
//! Ports `tests/Feature/Auth/PasswordConfirmationTest.php` and adds the checks of Phase 1, Task 1.2.

use std::collections::BTreeSet;

mod support;

use app::models::User;
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::Value;

const INCORRECT: &str = "The provided password was incorrect.";
/// PHP's `auth.password_timeout`.
const TIMEOUT_SECONDS: i64 = 10_800;

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}")))
        .expect("the fixture is valid JSON")
}

fn noon() -> Timestamp {
    "2026-12-10T12:00:00Z".parse().unwrap()
}

/// A guarded endpoint that answers `200` once the password is confirmed.
const GUARDED: &str = "/user/two-factor-recovery-codes";

// ---------------------------------------------------------------------------------------------
// PasswordConfirmationTest.php

#[laravel::test]
async fn confirm_password_screen_can_be_rendered(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    app.get("/user/confirm-password")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/ConfirmPassword");

    Ok(())
}

#[laravel::test]
async fn password_confirmation_requires_authentication(app: Application) {
    app.get("/user/confirm-password").await.assert_redirect_to("/login");
}

// ---------------------------------------------------------------------------------------------
// Rust-only

#[laravel::test]
async fn confirm_password_page_matches_the_php_props(app: Application) -> laravel::Result<()> {
    let reference = fixture("inertia-confirm-password.json");
    let user = support::user_in_workspace().await?;

    let response = app.get("/user/confirm-password").acting_as(&user).await;
    let page = response.assert_inertia();
    page.component(reference["component"].as_str().unwrap());

    let expected = page_only_keys(&reference["props"]);
    let actual = page_only_keys(&Value::Object(page.page().props.clone()));
    assert_eq!(actual, expected, "page props differ from inertia-confirm-password.json");

    Ok(())
}

/// The page's own props: everything but the shared props and the framework's `head`.
fn page_only_keys(props: &Value) -> BTreeSet<String> {
    const SHARED: [&str; 7] = [
        "errors",
        "name",
        "auth",
        "workspace",
        "user_workspaces",
        "sidebarOpen",
        "head",
    ];
    props
        .as_object()
        .unwrap()
        .keys()
        .filter(|key| !SHARED.contains(&key.as_str()))
        .cloned()
        .collect()
}

#[laravel::test]
async fn confirming_stores_the_time_and_returns_to_the_intended_page(app: Application) -> laravel::Result<()> {
    app.travel_to(noon());
    let user = support::user_in_workspace().await?;

    let guarded = app.get(GUARDED).acting_as(&user).await;
    guarded.assert_redirect_to("/user/confirm-password");

    app.post("/user/confirm-password")
        .with_cookies_from(&guarded)
        .acting_as(&user)
        .form([("password", "password")])
        .await
        .assert_redirect_to(GUARDED)
        .assert_session_has("auth.password_confirmed_at", noon().as_second());

    Ok(())
}

#[laravel::test]
async fn confirming_without_an_intended_page_goes_to_the_dashboard(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    app.post("/user/confirm-password")
        .acting_as(&user)
        .form([("password", "password")])
        .await
        .assert_redirect_to("/dashboard");

    // An absolute intended URL on another origin is never followed.
    app.post("/user/confirm-password")
        .acting_as(&user)
        .with_session(json!({ "url": { "intended": "https://evil.example.test/" } }))
        .form([("password", "password")])
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn confirming_answers_json_with_201(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    let response = app
        .post("/user/confirm-password")
        .acting_as(&user)
        .header("accept", "application/json")
        .json(json!({ "password": "password" }))
        .await;
    response.assert_status(201);
    assert_eq!(
        response.json(),
        json!(""),
        "Fortify answers `new JsonResponse('', 201)`"
    );

    Ok(())
}

#[laravel::test]
async fn wrong_password_is_not_confirmed(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    app.post("/user/confirm-password")
        .from("/user/confirm-password")
        .acting_as(&user)
        .form([("password", "wrong-password")])
        .await
        .assert_redirect_back_with_errors(&["password"])
        .assert_invalid_messages(&[("password", INCORRECT)])
        .assert_session_missing("auth.password_confirmed_at");

    app.post("/user/confirm-password")
        .from("/user/confirm-password")
        .acting_as(&user)
        .form([("other", "x")])
        .await
        .assert_invalid_messages(&[("password", INCORRECT)]);

    app.post("/user/confirm-password")
        .acting_as(&user)
        .header("accept", "application/json")
        .json(json!({ "password": "wrong-password" }))
        .await
        .assert_status(422)
        .assert_json_path("errors.password.0", INCORRECT);

    Ok(())
}

#[laravel::test]
async fn confirming_never_rehashes_the_password(app: Application) -> laravel::Result<()> {
    let php = fixture("password-hash.json");
    let hash = php["hash"].as_str().unwrap();
    let user = create!(User::factory() { password: PasswordHash::from(hash) }).await?;
    support::give_workspace(&user).await?;

    app.post("/user/confirm-password")
        .acting_as(&user)
        .form([("password", php["plain"].as_str().unwrap())])
        .await
        .assert_redirect_to("/dashboard");

    let stored: String = db::query!("SELECT password FROM users WHERE id = {user.id}")
        .scalar()
        .await?
        .unwrap();
    assert_eq!(stored, hash);

    Ok(())
}

#[laravel::test]
async fn password_confirmation_is_rate_limited(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    for _ in 0..5 {
        app.post("/user/confirm-password")
            .from("/user/confirm-password")
            .acting_as(&user)
            .form([("password", "wrong-password")])
            .await
            .assert_redirect_back_with_errors(&["password"]);
    }

    app.post("/user/confirm-password")
        .from("/user/confirm-password")
        .acting_as(&user)
        .form([("password", "password")])
        .await
        .assert_too_many_requests();

    // Keyed by the user alone: another address does not reset the count (stricter than a
    // user + IP key, which a signed-in attacker could rotate through proxies)...
    app.post("/user/confirm-password")
        .with_ip([203, 0, 113, 40])
        .acting_as(&user)
        .form([("password", "password")])
        .await
        .assert_too_many_requests();

    // ...and another user is not affected.
    let other = support::user_in_workspace().await?;
    app.post("/user/confirm-password")
        .acting_as(&other)
        .form([("password", "password")])
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn password_confirm_expires(app: Application) -> laravel::Result<()> {
    app.travel_to(noon());
    let user = support::user_in_workspace().await?;
    let confirmed = json!({ "auth": { "password_confirmed_at": noon().as_second() } });

    app.travel(TIMEOUT_SECONDS.seconds());
    app.get(GUARDED)
        .acting_as(&user)
        .with_session(confirmed.clone())
        .await
        .assert_ok();

    app.travel(1.second());
    app.get(GUARDED)
        .acting_as(&user)
        .with_session(confirmed.clone())
        .await
        .assert_redirect_to("/user/confirm-password");
    app.get(GUARDED)
        .acting_as(&user)
        .with_session(confirmed)
        .header("accept", "application/json")
        .await
        .assert_status(423)
        .assert_exact_json(json!({ "message": "Password confirmation required." }));

    Ok(())
}

#[laravel::test]
async fn confirmed_password_status_reports_the_confirmation(app: Application) -> laravel::Result<()> {
    app.travel_to(noon());
    let user = support::user_in_workspace().await?;

    let unconfirmed = app.get("/user/confirmed-password-status").acting_as(&user).await;
    unconfirmed
        .assert_ok()
        .assert_exact_json(json!({ "confirmed": false }))
        .assert_header_missing("x-retry-after");

    app.travel(60.seconds());
    let confirmed = app
        .get("/user/confirmed-password-status")
        .acting_as(&user)
        .with_session(json!({ "auth": { "password_confirmed_at": noon().as_second() } }))
        .await;
    confirmed
        .assert_ok()
        .assert_exact_json(json!({ "confirmed": true }))
        .assert_header("x-retry-after", "60");

    // Fortify lets the caller ask about a shorter span with `seconds`.
    app.get("/user/confirmed-password-status?seconds=30")
        .acting_as(&user)
        .with_session(json!({ "auth": { "password_confirmed_at": noon().as_second() } }))
        .await
        .assert_exact_json(json!({ "confirmed": false }));

    app.get("/user/confirmed-password-status")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn confirm_password_is_csrf_protected(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    app.post("/user/confirm-password")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .form([("password", "password")])
        .await
        .assert_forbidden();

    Ok(())
}
