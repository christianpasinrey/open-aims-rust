//! Two-factor authentication, as Fortify's two-factor controllers and actions with its google2fa
//! provider. Ports `tests/Feature/Auth/TwoFactorChallengeTest.php` and the two-factor case of
//! `AuthenticationTest.php`, and adds the security checks of Phase 1, Task 1.2.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

mod support;

use app::actions::two_factor;
use app::models::User;
use laravel::crypt;
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::Value;

const SECRET: &str = "JBSWY3DPEHPK3PXP";
const INVALID_CODE: &str = "The provided two factor authentication code was invalid.";
const INVALID_RECOVERY_CODE: &str = "The provided two factor recovery code was invalid.";
const CREDENTIALS_FAILED: &str = "These credentials do not match our records.";
const UNUSABLE: &str = "Two-factor authentication for this account must be set up again.";

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}")))
        .expect("the fixture is valid JSON")
}

/// Five seconds into a TOTP step, so a test's requests never straddle a step boundary.
fn step_start() -> Timestamp {
    "2026-12-10T12:00:05Z".parse().unwrap()
}

/// The code of [`SECRET`] `offset` steps away from the one [`step_start`] is in.
fn code(offset: i64) -> String {
    two_factor::code_at(SECRET, step_start().as_second() + offset * 30).unwrap()
}

fn recovery_codes() -> Vec<String> {
    (1..=8).map(|n| format!("recovery{n:02}-abcdefghij")).collect()
}

/// A user with two-factor enabled on [`SECRET`] and [`recovery_codes`], confirmed or not.
async fn two_factor_user(confirmed: bool) -> laravel::Result<User> {
    let secret = crypt::encrypt_string(SECRET)?;
    let codes = crypt::encrypt_string(&serde_json::to_string(&recovery_codes())?)?;
    let mut user = create!(User::factory() {
        two_factor_secret: secret,
        two_factor_recovery_codes: codes,
    })
    .await?;
    support::give_workspace(&user).await?;
    if confirmed {
        update!(user {
            two_factor_confirmed_at: laravel::now()
        })
        .await?;
    }

    Ok(user)
}

async fn log_in(app: &Application, user: &User, remember: bool) -> TestResponse {
    let mut form = vec![("email", user.email.as_str()), ("password", "password")];
    if remember {
        form.push(("remember", "on"));
    }
    app.post("/login").from("/login").form(form).await
}

async fn challenge(app: &Application, pending: &TestResponse, field: &str, value: &str) -> TestResponse {
    app.post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .with_cookies_from(pending)
        .form([(field, value)])
        .await
}

async fn stored_codes(user: &User) -> laravel::Result<Vec<String>> {
    let user = User::find_or_fail(user.id).await?;
    Ok(two_factor::recovery_codes(&user)?.unwrap())
}

/// A session whose password was confirmed just now.
fn confirmed_session() -> Value {
    json!({ "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } })
}

// ---------------------------------------------------------------------------------------------
// AuthenticationTest.php, TwoFactorChallengeTest.php

#[laravel::test]
async fn users_with_two_factor_enabled_are_redirected_to_two_factor_challenge(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;

    log_in(&app, &user, false)
        .await
        .assert_redirect_to("/two-factor-challenge")
        .assert_session_has("login.id", user.id)
        .assert_guest();

    // Fortify's JSON answer for the same step.
    app.post("/login")
        .with_ip([203, 0, 113, 9])
        .header("accept", "application/json")
        .json(json!({ "email": user.email, "password": "password" }))
        .await
        .assert_ok()
        .assert_exact_json(json!({ "two_factor": true }))
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn two_factor_challenge_redirects_to_login_when_not_authenticated(app: Application) {
    app.get("/two-factor-challenge").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn two_factor_challenge_can_be_rendered(app: Application) -> laravel::Result<()> {
    let reference = fixture("inertia-two-factor-challenge.json");
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;

    let response = app.get("/two-factor-challenge").with_cookies_from(&pending).await;
    response.assert_ok();
    let page = response.assert_inertia();
    page.component(reference["component"].as_str().unwrap());

    let page_props = |props: &Value| -> BTreeSet<String> {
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
    };
    assert_eq!(
        page_props(&Value::Object(page.page().props.clone())),
        page_props(&reference["props"]),
        "page props differ from inertia-two-factor-challenge.json"
    );
    assert_eq!(
        page.page().props["auth"]["user"],
        Value::Null,
        "nobody is logged in during the challenge"
    );

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The login state machine

#[laravel::test]
async fn two_factor_login_requires_the_code(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;

    let pending = log_in(&app, &user, true).await;
    pending
        .assert_redirect_to("/two-factor-challenge")
        .assert_guest()
        .assert_session_has("login.id", user.id)
        .assert_session_has("login.remember", true);

    app.get("/dashboard")
        .with_cookies_from(&pending)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn challenge_cannot_be_bypassed_by_visiting_protected_routes(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;
    pending.assert_redirect_to("/two-factor-challenge");

    for path in [
        "/dashboard",
        "/issues",
        "/oauth/authorize?client_id=x",
        "/user/two-factor-recovery-codes",
        "/user/two-factor-secret-key",
        "/user/confirm-password",
        "/email/verify",
    ] {
        app.get(path)
            .with_cookies_from(&pending)
            .await
            .assert_redirect_to("/login")
            .assert_guest();
    }
    app.post("/user/two-factor-authentication")
        .with_cookies_from(&pending)
        .await
        .assert_redirect_to("/login");
    app.post("/user/confirm-password")
        .with_cookies_from(&pending)
        .form([("password", "password")])
        .await
        .assert_redirect_to("/login");

    // The pending login survives all of that, and only the code completes it; the last page a guest
    // asked for is the intended one, as with any login.
    challenge(&app, &pending, "code", &code(0))
        .await
        .assert_redirect_to("/email/verify")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn code_completes_the_login(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;

    let done = challenge(&app, &pending, "code", &code(0)).await;
    done.assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user)
        .assert_session_missing("login.id")
        .assert_session_missing("login.remember");

    app.get("/dashboard")
        .with_cookies_from(&done)
        .await
        .assert_redirect_to("/issues");

    Ok(())
}

#[laravel::test]
async fn challenge_answers_json(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;

    app.post("/two-factor-challenge")
        .with_cookies_from(&pending)
        .header("accept", "application/json")
        .json(json!({ "code": "000000" }))
        .await
        .assert_status(422)
        .assert_json_path("errors.code.0", INVALID_CODE);

    let done = app
        .post("/two-factor-challenge")
        .with_cookies_from(&pending)
        .header("accept", "application/json")
        .json(json!({ "code": code(0) }))
        .await;
    done.assert_no_content().assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn wrong_code_keeps_the_pending_login(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;

    let wrong = challenge(&app, &pending, "code", "123456").await;
    wrong
        .assert_redirect_to("/two-factor-challenge")
        .assert_invalid_messages(&[("code", INVALID_CODE)])
        .assert_session_has("login.id", user.id)
        .assert_guest();

    let empty = challenge(&app, &pending, "code", "").await;
    empty.assert_invalid_messages(&[("code", INVALID_CODE)]);

    challenge(&app, &pending, "code", &code(0))
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn wrong_recovery_code_reports_on_recovery_code(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;

    challenge(&app, &pending, "recovery_code", "not-a-code")
        .await
        .assert_redirect_to("/two-factor-challenge")
        .assert_invalid_messages(&[("recovery_code", INVALID_RECOVERY_CODE)])
        .assert_session_has("login.id", user.id)
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn totp_code_cannot_be_replayed(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;

    let first = log_in(&app, &user, false).await;
    let done = challenge(&app, &first, "code", &code(0)).await;
    done.assert_authenticated_as(&user);
    app.post("/logout").with_cookies_from(&done).await.assert_guest();

    // Same step, same code, a new login.
    let second = log_in(&app, &user, false).await;
    challenge(&app, &second, "code", &code(0))
        .await
        .assert_invalid_messages(&[("code", INVALID_CODE)])
        .assert_guest();

    // Still refused at the end of its window.
    app.travel(50.seconds());
    challenge(&app, &second, "code", &code(0))
        .await
        .assert_invalid_messages(&[("code", INVALID_CODE)])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn totp_code_outside_the_window_is_refused(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;

    let pending = log_in(&app, &user, false).await;
    for outside in [-2, 2] {
        challenge(&app, &pending, "code", &code(outside))
            .await
            .assert_invalid_messages(&[("code", INVALID_CODE)])
            .assert_guest();
    }
    challenge(&app, &pending, "code", &code(-1))
        .await
        .assert_authenticated_as(&user);

    let next = log_in(&app, &user, false).await;
    challenge(&app, &next, "code", &code(1))
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn recovery_code_is_single_use_and_replaced(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;
    let used = recovery_codes()[0].clone();

    let pending = log_in(&app, &user, false).await;
    let done = challenge(&app, &pending, "recovery_code", &used).await;
    done.assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user)
        .assert_session_missing("login.id");

    let codes = stored_codes(&user).await?;
    assert_eq!(codes.len(), 8);
    assert!(!codes.contains(&used), "the used code is gone");
    assert_eq!(codes[1..], recovery_codes()[1..], "the other codes are untouched");
    assert!(
        is_recovery_code(&codes[0]),
        "the replacement is a Fortify recovery code: {}",
        codes[0]
    );

    app.post("/logout").with_cookies_from(&done).await;
    let again = log_in(&app, &user, false).await;
    challenge(&app, &again, "recovery_code", &used)
        .await
        .assert_invalid_messages(&[("recovery_code", INVALID_RECOVERY_CODE)])
        .assert_guest();

    Ok(())
}

fn is_recovery_code(code: &str) -> bool {
    let halves: Vec<&str> = code.split('-').collect();
    halves.len() == 2
        && halves
            .iter()
            .all(|half| half.len() == 10 && half.chars().all(|c| c.is_ascii_alphanumeric()))
}

#[laravel::test]
async fn challenge_is_rate_limited(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;

    for _ in 0..5 {
        challenge(&app, &pending, "code", "000000")
            .await
            .assert_redirect_to("/two-factor-challenge");
    }
    challenge(&app, &pending, "code", &code(0))
        .await
        .assert_too_many_requests()
        .assert_guest();

    // The limit follows the pending login (`login.id`), not the address.
    let other = two_factor_user(true).await?;
    let elsewhere = log_in(&app, &other, false).await;
    challenge(&app, &elsewhere, "recovery_code", &recovery_codes()[0])
        .await
        .assert_authenticated_as(&other);

    Ok(())
}

#[laravel::test]
async fn challenge_limit_survives_a_new_session_and_password_step(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;
    for _ in 0..5 {
        challenge(&app, &pending, "code", "000000")
            .await
            .assert_redirect_to("/two-factor-challenge");
    }

    // A fresh cookie jar and the password again: a new session, the same pending user.
    let fresh = app
        .post("/login")
        .with_ip([198, 51, 100, 4])
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    fresh.assert_redirect_to("/two-factor-challenge");
    challenge(&app, &fresh, "code", &code(0))
        .await
        .assert_too_many_requests()
        .assert_guest();

    Ok(())
}

/// Production's cache store (`database`): its reads and writes are queries that yield, so two
/// futures joined in one test can both read before either writes. The in-memory store never
/// yields, and a get-then-put claim would pass unnoticed there. Two whole HTTP requests joined in
/// one test do not line up on the claim even so (their awaits are offset), so the race is pinned
/// on `verify` itself (`concurrent_verifications_of_one_code_pass_once`); the HTTP test checks the
/// end-to-end outcome.
fn database_cache() -> Application {
    app::testing::configure()
        .with_envs([("CACHE_STORE", "database")])
        .create()
}

/// The same code verified twice at once, with production's cache store: the claim is one atomic
/// `add`, so exactly one passes even when both reads happen before either write.
#[laravel::test(app = database_cache)]
async fn concurrent_verifications_of_one_code_pass_once(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());

    let code = code(0);
    let (a, b) = tokio::join!(two_factor::verify(SECRET, &code), two_factor::verify(SECRET, &code));
    assert_eq!(
        [a?, b?].iter().filter(|passed| **passed).count(),
        1,
        "one code, one pass"
    );

    Ok(())
}

/// Two sessions pending for one user send the same TOTP code at once. An end-to-end outcome
/// check, not a race pin: the joined requests do not reach the claim together (see
/// `database_cache`); the race itself is pinned by `concurrent_verifications_of_one_code_pass_once`.
#[laravel::test(app = database_cache)]
async fn concurrent_challenges_with_one_totp_code_end_to_end(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let first = log_in(&app, &user, false).await;
    let second = app
        .post("/login")
        .with_ip([198, 51, 100, 5])
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    second.assert_redirect_to("/two-factor-challenge");

    let code = code(0);
    let (a, b) = tokio::join!(
        challenge(&app, &first, "code", &code),
        challenge(&app, &second, "code", &code)
    );
    let signed_in = [&a, &b]
        .iter()
        .filter(|response| {
            response
                .headers()
                .get("location")
                .is_some_and(|to| to.to_str().unwrap().ends_with("/dashboard"))
        })
        .count();
    assert_eq!(signed_in, 1, "one code, one session");

    Ok(())
}

/// Two sessions pending for one user send the same recovery code at once.
#[laravel::test]
async fn concurrent_challenges_with_one_recovery_code_sign_in_once(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;
    let first = log_in(&app, &user, false).await;
    let second = app
        .post("/login")
        .with_ip([198, 51, 100, 6])
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    second.assert_redirect_to("/two-factor-challenge");

    let used = recovery_codes()[0].clone();
    let (a, b) = tokio::join!(
        challenge(&app, &first, "recovery_code", &used),
        challenge(&app, &second, "recovery_code", &used)
    );
    let signed_in = [&a, &b]
        .iter()
        .filter(|response| {
            response
                .headers()
                .get("location")
                .is_some_and(|to| to.to_str().unwrap().ends_with("/dashboard"))
        })
        .count();
    assert_eq!(signed_in, 1, "one recovery code, one session");
    assert!(!stored_codes(&user).await?.contains(&used));

    Ok(())
}

/// The swap only applies to the list it read: a copy of the user read before another use of a
/// code no longer matches the stored ciphertext, so it cannot use (or bring back) any code.
#[laravel::test]
async fn recovery_code_swap_refuses_a_stale_read(_app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;
    let stale = User::find_or_fail(user.id).await?;
    let codes = recovery_codes();

    assert!(two_factor::use_recovery_code(&stale, &codes[0]).await?);
    assert!(
        !two_factor::use_recovery_code(&stale, &codes[1]).await?,
        "the stored list changed since `stale` was read"
    );
    let stored = stored_codes(&user).await?;
    assert!(!stored.contains(&codes[0]), "the used code did not come back");
    assert!(stored.contains(&codes[1]), "the refused code is still usable");

    Ok(())
}

/// The TOTP claim is the cache's atomic `add` on a per-secret, per-step key: once a step is
/// accepted, any other request for that step is refused, whichever path it takes.
#[laravel::test]
async fn totp_step_is_claimed_once(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());

    assert!(two_factor::verify(SECRET, &code(0)).await?);
    assert!(!two_factor::verify(SECRET, &code(0)).await?, "the step is claimed");
    assert!(two_factor::verify(SECRET, &code(1)).await?, "another step is not");

    Ok(())
}

#[laravel::test]
async fn challenge_without_a_pending_login_redirects_to_login(app: Application) -> laravel::Result<()> {
    app.get("/two-factor-challenge").await.assert_redirect_to("/login");

    let refused = app
        .post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .form([("code", "123456")])
        .await;
    refused
        .assert_redirect_to("/two-factor-challenge")
        .assert_invalid_messages(&[("code", INVALID_CODE)])
        .assert_guest();
    app.get("/two-factor-challenge")
        .with_cookies_from(&refused)
        .await
        .assert_redirect_to("/login");

    // A pending login for a user deleted meanwhile is no pending login.
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;
    db::query!("DELETE FROM users WHERE id = {user.id}").delete().await?;
    app.get("/two-factor-challenge")
        .with_cookies_from(&pending)
        .await
        .assert_redirect_to("/login");

    // Signed-in users never see it.
    let signed_in = support::user_in_workspace().await?;
    app.get("/two-factor-challenge")
        .acting_as(&signed_in)
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn unconfirmed_two_factor_does_not_challenge(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(false).await?;

    log_in(&app, &user, false)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user)
        .assert_session_missing("login.id");

    Ok(())
}

#[laravel::test]
async fn undecryptable_two_factor_secret_fails_closed(app: Application) -> laravel::Result<()> {
    // The shape of a value Laravel's PHP encrypter wrote: valid base64 JSON, a MAC this key never made.
    let php = "eyJpdiI6IkFBQUFBQUFBQUFBQUFBQUFBQUFBQUE9PSIsInZhbHVlIjoiQUFBQSIsIm1hYyI6IjAwIiwidGFnIjoiIn0=";
    let mut user = support::user_in_workspace().await?;
    update!(user {
        two_factor_secret: Some(php.to_owned()),
        two_factor_recovery_codes: Some(php.to_owned()),
        two_factor_confirmed_at: laravel::now(),
    })
    .await?;

    let refused = log_in(&app, &user, false).await;
    refused
        .assert_redirect_to("/login")
        .assert_invalid_messages(&[("email", UNUSABLE)])
        .assert_session_missing("login.id")
        .assert_guest();
    app.get("/two-factor-challenge")
        .with_cookies_from(&refused)
        .await
        .assert_redirect_to("/login");

    // A wrong password still gets the ordinary message, so this cannot probe which accounts use 2FA.
    app.post("/login")
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "wrong-password")])
        .await
        .assert_invalid_messages(&[("email", CREDENTIALS_FAILED)]);

    Ok(())
}

#[laravel::test]
async fn remember_me_is_honoured_after_the_challenge(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;

    let remembered = log_in(&app, &user, true).await;
    challenge(&app, &remembered, "code", &code(0))
        .await
        .assert_authenticated_as(&user)
        .assert_cookie_present("remember_web");

    let other = two_factor_user(true).await?;
    let forgotten = log_in(&app, &other, false).await;
    challenge(&app, &forgotten, "recovery_code", &recovery_codes()[0])
        .await
        .assert_authenticated_as(&other)
        .assert_cookie_missing("remember_web");

    Ok(())
}

#[laravel::test]
async fn intended_url_survives_the_challenge(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;
    let codes = recovery_codes();

    let complete = async |n: u8, intended: &str, code: &str| {
        let pending = app
            .post("/login")
            .with_ip([10, 0, 1, n])
            .with_session(json!({ "url": { "intended": intended } }))
            .form([("email", user.email.as_str()), ("password", "password")])
            .await;
        pending.assert_redirect_to("/two-factor-challenge");
        challenge(&app, &pending, "recovery_code", code).await
    };

    complete(1, "/oauth/authorize?client_id=x&state=y", &codes[0])
        .await
        .assert_redirect_to("/oauth/authorize?client_id=x&state=y")
        .assert_authenticated_as(&user);
    complete(2, "https://evil.example.test/steal", &codes[1])
        .await
        .assert_redirect_to("/dashboard");
    complete(3, "//evil.example.test/steal", &codes[2])
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Hardening, stricter than Fortify (Task 1.2 fix round)

/// H1: a session id planted before the password step must not end up holding the pending login.
#[laravel::test]
async fn password_step_regenerates_the_session(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;

    let planted = app.get("/login").await;
    let pending = app
        .post("/login")
        .from("/login")
        .with_cookies_from(&planted)
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    pending.assert_redirect_to("/two-factor-challenge");

    app.get("/two-factor-challenge")
        .with_cookies_from(&planted)
        .await
        .assert_redirect_to("/login");
    app.get("/two-factor-challenge")
        .with_cookies_from(&pending)
        .await
        .assert_ok();

    Ok(())
}

/// H2: a remember cookie issued before two-factor was confirmed (or before a forced re-enable)
/// cannot sign the user back in without the challenge.
#[laravel::test]
async fn confirming_two_factor_retires_old_remember_cookies(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = support::user_in_workspace().await?;

    let remembered = log_in(&app, &user, true).await;
    let cookie = remembered.cookie("remember_web").expect("a remember cookie");
    app.get("/dashboard")
        .cookie("remember_web", &cookie)
        .await
        .assert_redirect_to("/issues");

    // The remembered device itself turns two-factor on, as the Security page would.
    let confirmed = app
        .post("/user/confirm-password")
        .with_cookies_from(&remembered)
        .form([("password", "password")])
        .await;
    confirmed.assert_redirect();
    let enabling = app
        .post("/user/two-factor-authentication")
        .with_cookies_from(&confirmed)
        .await;
    enabling.assert_redirect();
    let secret = two_factor::secret(&User::find_or_fail(user.id).await?)?.unwrap();
    let now = two_factor::code_at(&secret, step_start().as_second()).unwrap();
    let token_before = remember_token_of(&user).await?;
    let confirming = app
        .post("/user/confirmed-two-factor-authentication")
        .with_cookies_from(&enabling)
        .form([("code", now.as_str())])
        .await;
    confirming.assert_redirect().assert_valid(&[]);

    // Confirmed and retired in one write.
    let after = User::find_or_fail(user.id).await?;
    assert!(after.two_factor_confirmed_at.is_some());
    assert_ne!(
        remember_token_of(&user).await?,
        token_before,
        "the remember token changed with the confirmation"
    );

    // This device stays signed in for its session, but its remember cookie no longer recalls it.
    app.get("/dashboard")
        .with_cookies_from(&confirming)
        .await
        .assert_redirect_to("/issues");
    app.get("/dashboard")
        .cookie("remember_web", &cookie)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    // A forced re-enable retires the cookies issued since, too.
    let pending = log_in(&app, &user, true).await;
    let next = two_factor::code_at(&secret, step_start().as_second() + 30).unwrap();
    let signed_in = challenge(&app, &pending, "code", &next).await;
    let cookie = signed_in.cookie("remember_web").expect("a remember cookie");
    app.get("/dashboard")
        .cookie("remember_web", &cookie)
        .await
        .assert_redirect_to("/issues");
    let enabled: User = User::find_or_fail(user.id).await?;
    app.post("/user/two-factor-authentication")
        .acting_as(&enabled)
        .with_session(confirmed_session())
        .form([("force", "1")])
        .await
        .assert_redirect();
    app.get("/dashboard")
        .cookie("remember_web", &cookie)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

async fn remember_token_of(user: &User) -> laravel::Result<Option<String>> {
    Ok(db::query!("SELECT remember_token FROM users WHERE id = {user.id}")
        .scalar::<Option<String>>()
        .await?
        .flatten())
}

/// H4: two-factor turned off between the two steps ends the pending login without an error.
#[laravel::test]
async fn disabling_two_factor_between_the_steps_drops_the_pending_login(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;

    let mut disabled: User = User::find_or_fail(user.id).await?;
    two_factor::disable(&mut disabled).await?;

    let response = challenge(&app, &pending, "code", &code(0)).await;
    response
        .assert_redirect_to("/login")
        .assert_session_missing("login.id")
        .assert_valid(&[])
        .assert_guest();

    Ok(())
}

/// H5: recovery codes that cannot be decrypted fail closed with the clear message, not a 500.
#[laravel::test]
async fn undecryptable_recovery_codes_fail_closed(app: Application) -> laravel::Result<()> {
    let mut user: User = two_factor_user(true).await?;
    update!(user {
        two_factor_recovery_codes: Some("not-our-ciphertext".to_owned())
    })
    .await?;

    let pending = log_in(&app, &user, false).await;
    app.post("/two-factor-challenge")
        .with_cookies_from(&pending)
        .header("accept", "application/json")
        .json(json!({ "recovery_code": recovery_codes()[0] }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[("recovery_code", UNUSABLE)]);

    // A browser lands on the login page, which shows the message (on `email`, as the password
    // step does for an unusable secret).
    let again = log_in(&app, &user, false).await;
    challenge(&app, &again, "recovery_code", &recovery_codes()[0])
        .await
        .assert_redirect_to("/login")
        .assert_session_missing("login.id")
        .assert_guest();
    let landed = app
        .post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .with_cookies_from(&log_in(&app, &user, false).await)
        .form([("recovery_code", recovery_codes()[0].as_str())])
        .follow_redirects()
        .await;
    landed
        .assert_ok()
        .assert_inertia()
        .component("auth/Login")
        .equals("errors.email", two_factor::UNUSABLE);

    Ok(())
}

/// A secret that became undecryptable after the password step: the browser ends on the login page
/// with the message, not on a challenge page that has nothing to show it with.
#[laravel::test]
async fn undecryptable_secret_at_the_challenge_reaches_the_login_page(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;
    let mut broken: User = User::find_or_fail(user.id).await?;
    update!(broken {
        two_factor_secret: Some("not-our-ciphertext".to_owned())
    })
    .await?;

    let landed = app
        .post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .with_cookies_from(&pending)
        .form([("code", code(0).as_str())])
        .follow_redirects()
        .await;
    landed
        .assert_ok()
        .assert_guest()
        .assert_inertia()
        .component("auth/Login")
        .equals("errors.email", two_factor::UNUSABLE);

    Ok(())
}

/// Neither code goes back to the session as old input when the challenge refuses it.
#[laravel::test]
async fn challenge_never_flashes_the_codes(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;
    let pending = log_in(&app, &user, false).await;

    challenge(&app, &pending, "code", "000000")
        .await
        .assert_invalid_messages(&[("code", INVALID_CODE)])
        .assert_session_missing_input("code");
    challenge(&app, &pending, "recovery_code", "not-a-code")
        .await
        .assert_invalid_messages(&[("recovery_code", INVALID_RECOVERY_CODE)])
        .assert_session_missing_input("recovery_code");

    Ok(())
}

/// The framework's `TrimStrings` (PHP's too) trims both fields, so a pasted code with spaces
/// around it is accepted, as in PHP.
#[laravel::test]
async fn whitespace_around_a_code_is_ignored(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;

    let pending = log_in(&app, &user, false).await;
    challenge(&app, &pending, "code", &format!("  {}\t", code(0)))
        .await
        .assert_authenticated_as(&user);

    let other = two_factor_user(true).await?;
    let pending = log_in(&app, &other, false).await;
    challenge(&app, &pending, "recovery_code", &format!(" {} ", recovery_codes()[0]))
        .await
        .assert_authenticated_as(&other);

    Ok(())
}

/// H6: a pending login left in the session does not outlive an ordinary sign-in.
#[laravel::test]
async fn ordinary_sign_in_forgets_a_pending_login(app: Application) -> laravel::Result<()> {
    let challenged = two_factor_user(true).await?;
    let other = support::user_in_workspace().await?;

    let pending = log_in(&app, &challenged, true).await;
    pending.assert_session_has("login.id", challenged.id);

    app.post("/login")
        .with_cookies_from(&pending)
        .form([("email", other.email.as_str()), ("password", "password")])
        .await
        .assert_authenticated_as(&other)
        .assert_session_missing("login.id")
        .assert_session_missing("login.remember");

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Managing two-factor (the endpoints the Security page calls)

const MANAGEMENT: [(&str, &str); 7] = [
    ("POST", "/user/two-factor-authentication"),
    ("DELETE", "/user/two-factor-authentication"),
    ("POST", "/user/confirmed-two-factor-authentication"),
    ("GET", "/user/two-factor-qr-code"),
    ("GET", "/user/two-factor-secret-key"),
    ("GET", "/user/two-factor-recovery-codes"),
    ("POST", "/user/two-factor-recovery-codes"),
];

fn request(app: &Application, method: &str, uri: &str) -> laravel::testing::TestRequest {
    match method {
        "GET" => app.get(uri),
        "POST" => app.post(uri),
        "DELETE" => app.delete(uri),
        other => panic!("no {other} in the table"),
    }
}

#[laravel::test]
async fn password_confirm_guards_every_two_factor_endpoint(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;

    for (method, uri) in MANAGEMENT {
        request(&app, method, uri)
            .acting_as(&user)
            .await
            .assert_redirect_to("/user/confirm-password");
        request(&app, method, uri)
            .acting_as(&user)
            .header("accept", "application/json")
            .await
            .assert_status(423)
            .assert_exact_json(json!({ "message": "Password confirmation required." }));
        request(&app, method, uri).await.assert_redirect_to("/login");
    }

    let unchanged = User::find_or_fail(user.id).await?;
    assert_eq!(unchanged.two_factor_secret, user.two_factor_secret);
    assert_eq!(unchanged.two_factor_recovery_codes, user.two_factor_recovery_codes);
    assert!(unchanged.two_factor_confirmed_at.is_some());

    Ok(())
}

#[laravel::test]
async fn state_changing_endpoints_are_csrf_protected(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    for (method, uri) in MANAGEMENT.iter().filter(|(method, _)| *method != "GET") {
        request(&app, method, uri)
            .acting_as(&user)
            .with_session(confirmed_session())
            .header("sec-fetch-site", "cross-site")
            .await
            .assert_forbidden();
    }
    app.post("/two-factor-challenge")
        .header("sec-fetch-site", "cross-site")
        .form([("code", "123456")])
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn enabling_generates_a_secret_and_eight_recovery_codes(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    app.post("/user/two-factor-authentication")
        .from("/settings/security")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_redirect_to("/settings/security")
        .assert_session_has("status", "two-factor-authentication-enabled");

    let enabled = User::find_or_fail(user.id).await?;
    let secret = two_factor::secret(&enabled)?.expect("a secret");
    assert_eq!(secret.len(), 16);
    assert!(
        secret
            .bytes()
            .all(|byte| b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".contains(&byte))
    );
    let codes = two_factor::recovery_codes(&enabled)?.expect("recovery codes");
    assert_eq!(codes.len(), 8);
    assert!(codes.iter().all(|code| is_recovery_code(code)));
    assert_eq!(codes.iter().collect::<BTreeSet<_>>().len(), 8, "codes are distinct");
    assert!(enabled.two_factor_confirmed_at.is_none(), "not confirmed yet");

    // Enabling again keeps the secret unless `force` is set (`acting_as` signs in the value given).
    app.post("/user/two-factor-authentication")
        .acting_as(&enabled)
        .with_session(confirmed_session())
        .header("accept", "application/json")
        .await
        .assert_ok();
    assert_eq!(
        two_factor::secret(&User::find_or_fail(user.id).await?)?.as_deref(),
        Some(secret.as_str())
    );

    app.post("/user/two-factor-authentication")
        .acting_as(&enabled)
        .with_session(confirmed_session())
        .form([("force", "1")])
        .await
        .assert_redirect();
    assert_ne!(
        two_factor::secret(&User::find_or_fail(user.id).await?)?.as_deref(),
        Some(secret.as_str())
    );

    Ok(())
}

#[laravel::test]
async fn confirming_two_factor_needs_a_valid_code(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = two_factor_user(false).await?;

    app.post("/user/confirmed-two-factor-authentication")
        .from("/settings/security")
        .acting_as(&user)
        .with_session(confirmed_session())
        .form([("code", "000000")])
        .await
        .assert_redirect_to("/settings/security")
        .assert_invalid_in("confirmTwoFactorAuthentication", &["code"])
        .assert_session_missing_input("code");
    assert!(User::find_or_fail(user.id).await?.two_factor_confirmed_at.is_none());

    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .header("accept", "application/json")
        .json(json!({ "code": "000000" }))
        .await
        .assert_status(422)
        .assert_json_path("errors.code.0", INVALID_CODE);

    app.post("/user/confirmed-two-factor-authentication")
        .from("/settings/security")
        .acting_as(&user)
        .with_session(confirmed_session())
        .form([("code", code(0).as_str())])
        .await
        .assert_redirect_to("/settings/security")
        .assert_session_has("status", "two-factor-authentication-confirmed");
    assert!(User::find_or_fail(user.id).await?.two_factor_confirmed_at.is_some());

    Ok(())
}

#[laravel::test]
async fn confirmation_errors_reach_the_page_in_their_error_bag(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(false).await?;

    let refused = app
        .post("/user/confirmed-two-factor-authentication")
        .from("/user/confirm-password")
        .acting_as(&user)
        .with_session(confirmed_session())
        .form([("code", "000000")])
        .await;

    let version = app.get("/login").await.assert_inertia().page().version.clone();
    let page = app
        .get("/user/confirm-password")
        .with_cookies_from(&refused)
        .acting_as(&user)
        .header("x-inertia", "true")
        .header("x-inertia-version", version.as_str())
        .header("x-inertia-error-bag", "confirmTwoFactorAuthentication")
        .await;
    page.assert_inertia()
        .equals("errors.confirmTwoFactorAuthentication.code", INVALID_CODE);

    Ok(())
}

#[laravel::test]
async fn qr_code_and_secret_key_describe_the_secret(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(false).await?;

    let qr = app
        .get("/user/two-factor-qr-code")
        .acting_as(&user)
        .with_session(confirmed_session())
        .header("accept", "application/json")
        .await;
    qr.assert_ok();
    let body = qr.json();
    assert_eq!(body.as_object().unwrap().keys().collect::<Vec<_>>(), ["svg", "url"]);
    let issuer = "Laravel";
    let email = user.email.replace('@', "%40");
    assert_eq!(
        body["url"],
        format!("otpauth://totp/{issuer}:{email}?secret={SECRET}&issuer={issuer}&algorithm=SHA1&digits=6&period=30")
    );
    let svg = body["svg"].as_str().unwrap();
    assert!(
        svg.starts_with("<svg") && svg.ends_with("</svg>"),
        "inline SVG without the XML declaration"
    );

    app.get("/user/two-factor-secret-key")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_ok()
        .assert_exact_json(json!({ "secretKey": SECRET }));

    Ok(())
}

#[laravel::test]
async fn secret_endpoints_answer_like_fortify_when_two_factor_is_off(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    app.get("/user/two-factor-qr-code")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_ok()
        .assert_exact_json(json!([]));
    app.get("/user/two-factor-recovery-codes")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_ok()
        .assert_exact_json(json!([]));
    app.get("/user/two-factor-secret-key")
        .acting_as(&user)
        .with_session(confirmed_session())
        .header("accept", "application/json")
        .await
        .assert_not_found()
        .assert_exact_json(json!({ "message": "Two factor authentication has not been enabled." }));

    Ok(())
}

#[laravel::test]
async fn recovery_codes_can_be_listed_and_regenerated(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;

    app.get("/user/two-factor-recovery-codes")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_ok()
        .assert_exact_json(json!(recovery_codes()));

    app.post("/user/two-factor-recovery-codes")
        .from("/settings/security")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_redirect_to("/settings/security")
        .assert_session_has("status", "recovery-codes-generated");

    let codes = stored_codes(&user).await?;
    assert_eq!(codes.len(), 8);
    assert!(
        codes
            .iter()
            .all(|code| !recovery_codes().contains(code) && is_recovery_code(code))
    );

    app.post("/user/two-factor-recovery-codes")
        .acting_as(&user)
        .with_session(confirmed_session())
        .header("accept", "application/json")
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn disabling_two_factor_clears_all_three_columns(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;

    app.delete("/user/two-factor-authentication")
        .from("/settings/security")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_redirect_to("/settings/security")
        .assert_session_has("status", "two-factor-authentication-disabled");

    let row = db::query!(
        "SELECT two_factor_secret IS NULL AND two_factor_recovery_codes IS NULL AND two_factor_confirmed_at IS NULL AS cleared FROM users WHERE id = {user.id}"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(row, Some(1));

    // And the account signs in with its password alone again.
    log_in(&app, &user, false)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn two_factor_can_be_set_up_end_to_end(app: Application) -> laravel::Result<()> {
    app.travel_to(step_start());
    let user = support::user_in_workspace().await?;

    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_redirect();
    // `acting_as` signs in the value it is given, so it must be read again after each change.
    let user = User::find_or_fail(user.id).await?;
    let secret = app
        .get("/user/two-factor-secret-key")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .json()["secretKey"]
        .as_str()
        .unwrap()
        .to_owned();
    let now = two_factor::code_at(&secret, step_start().as_second()).unwrap();
    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .form([("code", now.as_str())])
        .await
        .assert_valid(&[]);

    // The code used to confirm can't also sign in: the next step's can.
    let pending = log_in(&app, &user, false).await;
    pending.assert_redirect_to("/two-factor-challenge");
    challenge(&app, &pending, "code", &now).await.assert_guest();
    app.travel(30.seconds());
    let next = two_factor::code_at(&secret, step_start().as_second() + 30).unwrap();
    challenge(&app, &pending, "code", &next)
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Secrets at rest and in transit

#[laravel::test]
async fn two_factor_secrets_are_encrypted_at_rest(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;

    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_redirect();
    let user = User::find_or_fail(user.id).await?;
    let secret = app
        .get("/user/two-factor-secret-key")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .json()["secretKey"]
        .as_str()
        .unwrap()
        .to_owned();
    let codes: Vec<String> = serde_json::from_value(
        app.get("/user/two-factor-recovery-codes")
            .acting_as(&user)
            .with_session(confirmed_session())
            .await
            .json(),
    )?;
    assert_eq!(codes.len(), 8);

    let row = db::query!("SELECT two_factor_secret, two_factor_recovery_codes FROM users WHERE id = {user.id}")
        .select_one()
        .await?
        .unwrap();
    let raw = format!(
        "{}{}",
        row.try_get::<String>("two_factor_secret")?,
        row.try_get::<String>("two_factor_recovery_codes")?
    );
    assert!(!raw.contains(&secret), "the secret is not stored in clear");
    for code in &codes {
        assert!(
            !raw.contains(code.as_str()),
            "recovery code {code} is not stored in clear"
        );
        for half in code.split('-') {
            assert!(!raw.contains(half), "no half of a recovery code is stored in clear");
        }
    }

    Ok(())
}

#[laravel::test]
async fn secrets_never_reach_inertia_props_or_logs(app: Application) -> laravel::Result<()> {
    let logs = Captured::install();
    app.travel_to(step_start());
    let user = two_factor_user(true).await?;

    let pending = log_in(&app, &user, false).await;
    let version = app.get("/login").await.assert_inertia().page().version.clone();
    let challenge_page = app
        .get("/two-factor-challenge")
        .with_cookies_from(&pending)
        .header("x-inertia", "true")
        .header("x-inertia-version", version.as_str())
        .await;
    challenge(&app, &pending, "code", "000000").await.assert_guest();
    challenge(&app, &pending, "recovery_code", "wrong-code")
        .await
        .assert_guest();
    let done = challenge(&app, &pending, "recovery_code", &recovery_codes()[0]).await;
    done.assert_authenticated_as(&user);
    let signed_in_page = app
        .get("/no-such-page")
        .with_cookies_from(&done)
        .header("x-inertia", "true")
        .header("x-inertia-version", version.as_str())
        .await;
    app.post("/logout").with_cookies_from(&done).await;
    let again = log_in(&app, &user, false).await;
    challenge(&app, &again, "code", &code(0))
        .await
        .assert_authenticated_as(&user);

    // Every management endpoint, so whatever they log is captured too.
    let current = User::find_or_fail(user.id).await?;
    for (method, uri) in MANAGEMENT
        .iter()
        .filter(|(_, uri)| !uri.ends_with("two-factor-authentication"))
    {
        request(&app, method, uri)
            .acting_as(&current)
            .with_session(confirmed_session())
            .header("accept", "application/json")
            .json(json!({ "code": code(1) }))
            .await
            .assert_successful();
    }

    let mut seen = String::new();
    for page in [&challenge_page, &signed_in_page] {
        seen.push_str(&page.text());
    }
    seen.push_str(&serde_json::to_string(&user)?);
    let stored = User::find_or_fail(user.id).await?;
    let mut secrets = vec![SECRET.to_owned()];
    secrets.extend(recovery_codes());
    secrets.extend(two_factor::recovery_codes(&stored)?.unwrap());
    secrets.push(stored.two_factor_secret.clone().unwrap());
    secrets.push(stored.two_factor_recovery_codes.clone().unwrap());

    let logged = logs.text();
    assert!(!logged.is_empty(), "the capture sees the request spans");
    for secret in &secrets {
        assert!(!seen.contains(secret.as_str()), "a page carried a two-factor secret");
        assert!(!logged.contains(secret.as_str()), "the log carried a two-factor secret");
    }

    Ok(())
}

/// Every tracing event and span field this test binary records, from any thread, at any level.
/// Tests never install the framework's logger (only `Application::run` does), so the process-wide
/// subscriber is free; every test of this file then writes into the same capture.
struct Captured {
    lines: Arc<Mutex<String>>,
}

impl Captured {
    fn install() -> &'static Self {
        static CAPTURED: std::sync::OnceLock<Captured> = std::sync::OnceLock::new();
        CAPTURED.get_or_init(|| {
            let lines = Arc::new(Mutex::new(String::new()));
            tracing::subscriber::set_global_default(Recorder(lines.clone()))
                .expect("no other subscriber is installed in tests");
            Captured { lines }
        })
    }

    fn text(&self) -> String {
        self.lines.lock().unwrap().clone()
    }
}

struct Recorder(Arc<Mutex<String>>);

struct Fields<'a>(&'a mut String);

impl tracing::field::Visit for Fields<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!("{}={value:?} ", field.name()));
    }
}

impl tracing::Subscriber for Recorder {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        let mut lines = self.0.lock().unwrap();
        lines.push_str(span.metadata().name());
        lines.push(' ');
        span.record(&mut Fields(&mut lines));
        lines.push('\n');
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut Fields(&mut self.0.lock().unwrap()));
    }

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut lines = self.0.lock().unwrap();
        event.record(&mut Fields(&mut lines));
        lines.push('\n');
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

// ---------------------------------------------------------------------------------------------
// The JSON shapes Fortify answers, against the PHP reference

#[laravel::test]
async fn json_shapes_match_the_php_reference(app: Application) -> laravel::Result<()> {
    let reference = fixture("two-factor-json.json");
    let cases = reference.as_array().unwrap();
    let case = |name: &str| -> &Value {
        cases
            .iter()
            .find(|case| case["name"] == name)
            .unwrap_or_else(|| panic!("no case {name} in two-factor-json.json"))
    };
    let assert_case = |name: &str, response: &TestResponse, body: Value| {
        let expected = case(name);
        assert_eq!(
            response.status().as_u16(),
            expected["status"].as_u64().unwrap() as u16,
            "{name}: status"
        );
        assert_eq!(body, expected["body"], "{name}: body");
    };
    let json = |request: laravel::testing::TestRequest| request.header("accept", "application/json");

    let user = support::user_in_workspace().await?;
    let session = confirmed_session();

    let response = json(
        app.post("/login")
            .json(json!({ "email": user.email, "password": "password" })),
    )
    .await;
    assert_case("login", &response, response.json());
    let response = json(
        app.get("/user/two-factor-qr-code")
            .acting_as(&user)
            .with_session(session.clone()),
    )
    .await;
    assert_case("qr_code_disabled", &response, response.json());
    let response = json(
        app.get("/user/two-factor-secret-key")
            .acting_as(&user)
            .with_session(session.clone()),
    )
    .await;
    assert_case("secret_key_disabled", &response, response.json());
    let response = json(
        app.get("/user/two-factor-recovery-codes")
            .acting_as(&user)
            .with_session(session.clone()),
    )
    .await;
    assert_case("recovery_codes_disabled", &response, response.json());
    let response = json(app.get("/user/two-factor-qr-code").acting_as(&user)).await;
    assert_case("password_confirmation_required", &response, response.json());
    let response = json(app.get("/user/confirmed-password-status").acting_as(&user)).await;
    assert_case("confirmed_password_status_unconfirmed", &response, response.json());
    let response = json(
        app.post("/user/confirm-password")
            .acting_as(&user)
            .json(json!({ "password": "wrong" })),
    )
    .await;
    assert_case("confirm_password_wrong", &response, response.json());
    let response = json(
        app.post("/user/confirm-password")
            .acting_as(&user)
            .json(json!({ "password": "password" })),
    )
    .await;
    assert_case("confirm_password", &response, response.json());

    let response = json(
        app.post("/user/two-factor-authentication")
            .acting_as(&user)
            .with_session(session.clone()),
    )
    .await;
    assert_case("enable", &response, response.json());
    let user = User::find_or_fail(user.id).await?;
    let secret = two_factor::secret(&user)?.unwrap();

    let response = json(
        app.get("/user/two-factor-qr-code")
            .acting_as(&user)
            .with_session(session.clone()),
    )
    .await;
    let mut body = response.json();
    body["svg"] = json!("<svg>");
    body["url"] = json!(
        body["url"]
            .as_str()
            .unwrap()
            .replace(&secret, "<secret>")
            .replace("Laravel", "<app_name>")
            .replace(&user.email.replace('@', "%40"), "ada%40example.test")
    );
    assert_case("qr_code", &response, body);
    let response = json(
        app.get("/user/two-factor-secret-key")
            .acting_as(&user)
            .with_session(session.clone()),
    )
    .await;
    let mut body = response.json();
    body["secretKey"] = json!("<secret>");
    assert_case("secret_key", &response, body);
    let response = json(
        app.get("/user/two-factor-recovery-codes")
            .acting_as(&user)
            .with_session(session.clone()),
    )
    .await;
    let body = json!(
        response
            .json()
            .as_array()
            .unwrap()
            .iter()
            .map(|_| "<recovery_code>")
            .collect::<Vec<_>>()
    );
    assert_case("recovery_codes", &response, body);
    let response = json(
        app.post("/user/two-factor-recovery-codes")
            .acting_as(&user)
            .with_session(session.clone()),
    )
    .await;
    assert_case("regenerate_recovery_codes", &response, response.json());
    let response = json(
        app.post("/user/confirmed-two-factor-authentication")
            .acting_as(&user)
            .with_session(session.clone())
            .json(json!({ "code": "000000" })),
    )
    .await;
    assert_case("confirm_wrong_code", &response, response.json());
    let now = two_factor::code_at(&secret, laravel::now().timestamp().as_second()).unwrap();
    let response = json(
        app.post("/user/confirmed-two-factor-authentication")
            .acting_as(&user)
            .with_session(session.clone())
            .json(json!({ "code": now })),
    )
    .await;
    assert_case("confirm", &response, response.json());

    let response = json(
        app.post("/login")
            .json(json!({ "email": user.email, "password": "password" })),
    )
    .await;
    assert_case("login_two_factor", &response, response.json());
    let response = json(
        app.post("/two-factor-challenge")
            .with_cookies_from(&response)
            .json(json!({ "code": "000000" })),
    )
    .await;
    assert_case("challenge_wrong_code", &response, response.json());

    let response = json(
        app.delete("/user/two-factor-authentication")
            .acting_as(&user)
            .with_session(session),
    )
    .await;
    assert_case("disable", &response, response.json());

    Ok(())
}

/// The QR code, the setup key and the recovery codes are secrets: no cache may keep them.
#[laravel::test]
async fn two_factor_secrets_are_not_cacheable(app: Application) -> laravel::Result<()> {
    let user = two_factor_user(true).await?;

    for path in [
        "/user/two-factor-qr-code",
        "/user/two-factor-secret-key",
        "/user/two-factor-recovery-codes",
    ] {
        app.get(path)
            .acting_as(&user)
            .with_session(confirmed_session())
            .await
            .assert_ok()
            .assert_header_contains("cache-control", "no-store");
    }

    Ok(())
}
