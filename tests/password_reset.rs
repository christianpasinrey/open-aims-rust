//! Password reset, as Fortify's `PasswordResetLinkController` and `NewPasswordController` with
//! Laravel's database password broker. Ports `tests/Feature/Auth/PasswordResetTest.php` and adds
//! the security checks of Phase 1, Task 1.1.

mod support;

use app::http::handlers::password_reset_link::SendResetLink;
use app::mail::ResetPasswordMail;
use app::models::User;
use laravel::db;
use laravel::hash;
use laravel::mail;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use support::mail::{assert_same_html, normalized, php_mail};

const LINK_SENT: &str = "We have emailed your password reset link.";
const INVALID_TOKEN: &str = "This password reset token is invalid.";
const RESET: &str = "Your password has been reset.";

fn reference_page(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Requests a reset link for `email` and returns the token of the mail it sent.
async fn reset_token(app: &Application, mail: &mail::MailFake, email: &str) -> String {
    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", email)])
        .await
        .assert_redirect_back_without_errors();

    let sent = mail.queued::<ResetPasswordMail>();
    let url = &sent.last().expect("a reset mail was sent").mailable().url;
    token_of(url)
}

fn token_of(url: &str) -> String {
    let path = url.split('?').next().unwrap();
    path.rsplit('/').next().unwrap().to_owned()
}

async fn reset(app: &Application, token: &str, email: &str, password: &str) -> TestResponse {
    app.post("/reset-password")
        .from(&format!("/reset-password/{token}?email={email}"))
        .form([
            ("token", token),
            ("email", email),
            ("password", password),
            ("password_confirmation", password),
        ])
        .await
}

async fn stored_hash(user: &User) -> laravel::Result<String> {
    Ok(db::query!("SELECT password FROM users WHERE id = {user.id}")
        .scalar()
        .await?
        .unwrap())
}

// ---------------------------------------------------------------------------------------------
// PasswordResetTest.php

#[laravel::test]
async fn reset_password_link_screen_can_be_rendered(app: Application) {
    app.get("/forgot-password")
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/ForgotPassword");
}

#[laravel::test]
async fn reset_password_link_can_be_requested(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;

    app.post("/forgot-password")
        .form([("email", user.email.as_str())])
        .await;

    mail.assert_queued_times::<ResetPasswordMail>(1);
    mail.assert_queued_where::<ResetPasswordMail>(|sent| sent.has_to(&user.email));

    Ok(())
}

#[laravel::test]
async fn reset_password_screen_can_be_rendered(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let token = reset_token(&app, &mail, &user.email).await;

    app.get(format!("/reset-password/{token}"))
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/ResetPassword");

    Ok(())
}

#[laravel::test]
async fn password_can_be_reset_with_valid_token(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let token = reset_token(&app, &mail, &user.email).await;

    reset(&app, &token, &user.email, "new-password")
        .await
        .assert_redirect_to("/login")
        .assert_session_has("status", RESET)
        .assert_guest();

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "new-password")])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn password_cannot_be_reset_with_invalid_token(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let before = stored_hash(&user).await?;

    reset(&app, "invalid-token", &user.email, "newpassword123")
        .await
        .assert_redirect_back_with_errors(&["email"])
        .assert_invalid_messages(&[("email", INVALID_TOKEN)])
        .assert_session_missing_input("token");

    assert_eq!(stored_hash(&user).await?, before);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The PHP contract: pages and mail

#[laravel::test]
async fn forgot_password_page_matches_php_fixture(app: Application) {
    let reference = reference_page("inertia-forgot-password.json");

    let response = app.get("/forgot-password").await;
    let page = response.assert_inertia();
    page.component(reference["component"].as_str().unwrap())
        .equals("status", Value::Null);
    assert_eq!(page.page().url, reference["url"].as_str().unwrap());
    assert_same_prop_keys(&page.page().props, &reference["props"]);
}

#[laravel::test]
async fn reset_password_page_matches_php_fixture(app: Application) {
    let reference = reference_page("inertia-reset-password.json");

    let response = app
        .get("/reset-password/fixture-reset-token?email=ada%40example.test")
        .await;
    let page = response.assert_inertia();
    page.component(reference["component"].as_str().unwrap())
        .equals("email", reference["props"]["email"].clone())
        .equals("token", "fixture-reset-token");
    assert_eq!(page.page().url, reference["url"].as_str().unwrap());
    assert_same_prop_keys(&page.page().props, &reference["props"]);
}

fn assert_same_prop_keys(actual: &serde_json::Map<String, Value>, expected: &Value) {
    let mut actual: Vec<_> = actual.keys().filter(|key| *key != "head").cloned().collect();
    let mut expected: Vec<_> = expected.as_object().unwrap().keys().cloned().collect();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected, "top-level prop keys");
}

#[laravel::test]
async fn reset_mail_matches_php_fixture(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = create!(User::factory() { name: "Ada Example", email: "ada@example.test" }).await?;

    app.post("/forgot-password").form([("email", "ada@example.test")]).await;

    let sent = mail.queued::<ResetPasswordMail>();
    assert_eq!(sent.len(), 1);
    let rust = normalized(&sent[0], user.id);
    let php = php_mail("mail-password-reset.json");

    assert_eq!(rust["subject"], php["subject"]);
    assert_eq!(rust["from"], php["from"]);
    assert_eq!(rust["to"], php["to"]);
    assert_eq!(rust["text"], php["text"], "text body");
    assert_same_html(rust["html"].as_str().unwrap(), php["html"].as_str().unwrap());

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Requesting a link: what Fortify answers

#[laravel::test]
async fn known_email_gets_the_sent_status(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let user = User::factory().create().await?;

    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", user.email.to_uppercase().as_str())])
        .await
        .assert_redirect_to("/forgot-password")
        .assert_session_has("status", LINK_SENT);

    Ok(())
}

/// The answer to an unknown address is the one a known address gets, so the page does not tell
/// whether an account exists (PHP's own answer was a validation error).
#[laravel::test]
async fn unknown_email_gets_the_answer_of_a_known_one(app: Application) {
    let mail = mail::fake();

    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", "nobody@example.test")])
        .await
        .assert_redirect_back_without_errors()
        .assert_session_has("status", LINK_SENT);

    mail.assert_nothing_sent();
}

/// The request does the same for every address, so its duration tells nothing either.
#[laravel::test]
async fn a_link_request_only_queues_a_job(app: Application) -> laravel::Result<()> {
    let queue = laravel::queue::fake();
    let user = User::factory().create().await?;

    for email in [user.email.as_str(), "nobody@example.test"] {
        app.post("/forgot-password").form([("email", email)]).await;
        queue.assert_pushed_where::<SendResetLink>(|job| job.email == email);
    }

    queue.assert_pushed_times::<SendResetLink>(2);
    app.assert_database_count("password_reset_tokens", 0).await;

    Ok(())
}

#[laravel::test]
async fn five_link_requests_a_minute_per_address(app: Application) {
    let ask = async |ip: [u8; 4], n: usize| {
        let email = format!("rotating{n}@example.test");
        app.post("/forgot-password")
            .with_ip(ip)
            .form([("email", email.as_str())])
            .await
    };
    app.travel_to(laravel::now().timestamp());
    for n in 0..5 {
        ask([203, 0, 113, 60], n).await.assert_redirect();
    }
    ask([203, 0, 113, 60], 5).await.assert_too_many_requests();
    ask([203, 0, 113, 61], 6).await.assert_redirect();
}

#[laravel::test]
async fn forgot_password_validates_the_email(app: Application) {
    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", "")])
        .await
        .assert_invalid_messages(&[("email", "The email field is required.")]);

    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", "not-an-email")])
        .await
        .assert_invalid_messages(&[("email", "The email field must be a valid email address.")]);
}

#[laravel::test]
async fn reset_link_requests_are_throttled_for_60_seconds(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let first = reset_token(&app, &mail, &user.email).await;

    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", user.email.as_str())])
        .await
        .assert_redirect_back_without_errors()
        .assert_session_has("status", LINK_SENT);
    mail.assert_queued_times::<ResetPasswordMail>(1);

    app.travel(61.seconds());
    let second = reset_token(&app, &mail, &user.email).await;
    mail.assert_queued_times::<ResetPasswordMail>(2);

    reset(&app, &first, &user.email, "new-password")
        .await
        .assert_invalid_messages(&[("email", INVALID_TOKEN)]);
    reset(&app, &second, &user.email, "new-password")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Security

#[laravel::test]
async fn reset_token_cannot_be_used_twice(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let token = reset_token(&app, &mail, &user.email).await;

    reset(&app, &token, &user.email, "first-password")
        .await
        .assert_redirect_to("/login");
    let after_first = stored_hash(&user).await?;

    reset(&app, &token, &user.email, "second-password")
        .await
        .assert_invalid_messages(&[("email", INVALID_TOKEN)]);

    assert_eq!(stored_hash(&user).await?, after_first);
    let count: i64 = db::query!("SELECT COUNT(*) FROM password_reset_tokens")
        .scalar()
        .await?
        .unwrap();
    assert_eq!(count, 0, "the used token is deleted");

    Ok(())
}

#[laravel::test]
async fn expired_reset_token_is_refused(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let token = reset_token(&app, &mail, &user.email).await;
    let before = stored_hash(&user).await?;

    app.travel(61.minutes());

    reset(&app, &token, &user.email, "new-password")
        .await
        .assert_invalid_messages(&[("email", INVALID_TOKEN)]);
    assert_eq!(stored_hash(&user).await?, before);

    Ok(())
}

#[laravel::test]
async fn token_still_works_just_before_it_expires(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let token = reset_token(&app, &mail, &user.email).await;

    app.travel(59.minutes());

    reset(&app, &token, &user.email, "new-password")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn token_of_user_a_cannot_reset_user_b(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user_a = User::factory().create().await?;
    let user_b = User::factory().create().await?;
    let token_a = reset_token(&app, &mail, &user_a.email).await;
    let b_before = stored_hash(&user_b).await?;

    reset(&app, &token_a, &user_b.email, "taken-over")
        .await
        .assert_invalid_messages(&[("email", INVALID_TOKEN)]);

    assert_eq!(stored_hash(&user_b).await?, b_before);
    reset(&app, &token_a, &user_a.email, "new-password")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn reset_token_is_stored_hashed_and_never_flashed(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let token = reset_token(&app, &mail, &user.email).await;

    assert_eq!(token.len(), 64, "Laravel's token shape: 64 hex characters");
    let row = db::query!("SELECT email, token FROM password_reset_tokens")
        .select_one()
        .await?
        .unwrap();
    let stored: String = row.try_get("token")?;
    assert_eq!(row.try_get::<String>("email")?, user.email);
    assert_ne!(stored, token);
    assert!(!stored.contains(&token));
    assert!(stored.starts_with("$2y$"), "bcrypt, as PHP's Hash::make: {stored}");
    assert!(hash::check(&token, &stored).await);

    // A failed reset must not copy the token into the session as old input...
    app.post("/reset-password")
        .from("/reset-password/x")
        .form([
            ("token", token.as_str()),
            ("email", user.email.as_str()),
            ("password", "short"),
            ("password_confirmation", "short"),
        ])
        .await
        .assert_redirect_back_with_errors(&["password"])
        .assert_session_has_input("email", user.email.as_str())
        .assert_session_missing_input("token")
        .assert_session_missing_input("password");

    Ok(())
}

#[laravel::test]
async fn a_php_issued_token_row_is_honoured(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = "a".repeat(64);
    let hashed = hash::make(&token).await?;
    let now = laravel::now().timestamp();
    db::query!("INSERT INTO password_reset_tokens (email, token, created_at) VALUES ({user.email}, {hashed}, {now})")
        .statement()
        .await?;

    reset(&app, &token, &user.email, "new-password")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn reset_rehashes_rotates_remember_token_and_keeps_two_factor(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = create!(User::factory() {
        remember_token: "old-remember-token",
        two_factor_secret: "secret",
        two_factor_confirmed_at: laravel::now().timestamp(),
    })
    .await?;
    let token = reset_token(&app, &mail, &user.email).await;

    reset(&app, &token, &user.email, "new-password")
        .await
        .assert_redirect_to("/login");

    let row = db::query!(
        "SELECT password, remember_token, two_factor_secret, two_factor_confirmed_at FROM users WHERE id = {user.id}"
    )
    .select_one()
    .await?
    .unwrap();
    let password: String = row.try_get("password")?;
    assert!(password.starts_with("$2y$04$"), "bcrypt at BCRYPT_ROUNDS: {password}");
    assert!(hash::check("new-password", &password).await);
    let remember: String = row.try_get("remember_token")?;
    assert_ne!(remember, "old-remember-token");
    assert_eq!(remember.len(), 60, "Str::random(60)");
    assert_eq!(row.try_get::<String>("two_factor_secret")?, "secret");
    assert!(
        row.try_get::<Option<laravel::time::Timestamp>>("two_factor_confirmed_at")?
            .is_some()
    );

    Ok(())
}

/// Deviation: PHP keeps the user's other sessions alive after a reset (no `AuthenticateSession`);
/// the framework's session guard binds every session to the password hash, so they end.
#[laravel::test]
async fn reset_ends_the_users_other_sessions(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    login.assert_authenticated_as(&user);
    let token = reset_token(&app, &mail, &user.email).await;

    reset(&app, &token, &user.email, "new-password")
        .await
        .assert_redirect_to("/login");

    app.get("/dashboard")
        .with_cookies_from(&login)
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn password_rules_run_only_after_the_token_is_accepted(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;

    reset(&app, "invalid-token", &user.email, "short")
        .await
        .assert_invalid(&["email"])
        .assert_valid(&["password"]);

    let token = reset_token(&app, &mail, &user.email).await;
    reset(&app, &token, &user.email, "short")
        .await
        .assert_invalid_messages(&[("password", "The password field must be at least 8 characters.")])
        .assert_valid(&["email"]);

    app.post("/reset-password")
        .from("/reset-password/x")
        .form([
            ("token", token.as_str()),
            ("email", user.email.as_str()),
            ("password", "new-password"),
            ("password_confirmation", "different"),
        ])
        .await
        .assert_invalid_messages(&[("password", "The password field confirmation does not match.")]);

    // A failed password check leaves the token usable...
    reset(&app, &token, &user.email, "new-password")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn reset_request_validation_runs_first(app: Application) {
    app.post("/reset-password")
        .from("/reset-password/x")
        .form([("token", ""), ("email", "not-an-email"), ("password", "")])
        .await
        .assert_invalid_messages(&[
            ("token", "The token field is required."),
            ("email", "The email field must be a valid email address."),
            ("password", "The password field is required."),
        ]);

    app.post("/reset-password")
        .from("/reset-password/x")
        .form([("token", "secret-token"), ("email", "not-an-email"), ("password", "x")])
        .await
        .assert_invalid(&["email"])
        .assert_session_missing_input("token");
}

#[laravel::test]
async fn unknown_email_on_reset_reads_like_a_wrong_token(app: Application) {
    reset(&app, &"a".repeat(64), "nobody@example.test", "new-password")
        .await
        .assert_invalid_messages(&[("email", INVALID_TOKEN)]);
}

/// The test harness refuses `APP_ENV=production` (it drops tables), so the production rule is
/// installed the way `src/app.rs` installs it when `APP_ENV` is `production`.
fn production() -> Application {
    app::testing::configure()
        .with_services(|app| {
            app.instance(app::password_defaults(true));
        })
        .create()
}

/// `Password::defaults` in production: min 12, mixed case, letters, numbers, symbols. PHP also
/// checks haveibeenpwned (`uncompromised`), which the framework does not offer (deviation).
#[laravel::test(app = production)]
async fn production_requires_strong_passwords(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let token = reset_token(&app, &mail, &user.email).await;

    reset(&app, &token, &user.email, "password")
        .await
        .assert_invalid_messages(&[("password", "The password field must be at least 12 characters.")]);
    reset(&app, &token, &user.email, "alllowercase-1")
        .await
        .assert_invalid_messages(&[(
            "password",
            "The password field must contain at least one uppercase and one lowercase letter.",
        )]);
    reset(&app, &token, &user.email, "NoSymbolsHere123")
        .await
        .assert_invalid_messages(&[("password", "The password field must contain at least one symbol.")]);
    reset(&app, &token, &user.email, "No-Numbers-Here!")
        .await
        .assert_invalid_messages(&[("password", "The password field must contain at least one number.")]);
    reset(&app, &token, &user.email, "Strong-Pass-123!")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn reset_pages_are_for_guests_only(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for path in ["/forgot-password", "/reset-password/some-token"] {
        app.get(path).acting_as(&user).await.assert_redirect_to("/dashboard");
    }
    app.post("/forgot-password")
        .acting_as(&user)
        .form([("email", user.email.as_str())])
        .await
        .assert_redirect_to("/dashboard");
    app.post("/reset-password")
        .acting_as(&user)
        .form([
            ("token", "x"),
            ("email", user.email.as_str()),
            ("password", "new-password"),
        ])
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn reset_posts_are_csrf_protected(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;

    app.post("/forgot-password")
        .header("sec-fetch-site", "cross-site")
        .form([("email", user.email.as_str())])
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");
    mail.assert_nothing_sent();

    app.post("/reset-password")
        .header("sec-fetch-site", "cross-site")
        .form([
            ("token", "x"),
            ("email", user.email.as_str()),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Fix round 1: host poisoning, token claim, referrer

/// The origin of an absolute URL, unmasked: `scheme://host[:port]`.
fn origin_of(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap();
    let authority = rest.split(['/', '?']).next().unwrap();
    format!("{scheme}://{authority}")
}

/// `TrustHosts` is off in `local` and `testing`, so a forged host reaches the handler here: the
/// link must still point at `APP_URL`.
#[laravel::test]
async fn reset_link_ignores_the_request_host(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;
    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();

    app.post("/forgot-password")
        .header("host", "evil.example")
        .form([("email", user.email.as_str())])
        .await
        .assert_redirect();
    app.travel(61.seconds());
    app.post("/forgot-password")
        .header("x-forwarded-host", "evil.example")
        .header("x-forwarded-proto", "https")
        .form([("email", user.email.as_str())])
        .await
        .assert_redirect();

    let sent = mail.queued::<ResetPasswordMail>();
    assert_eq!(sent.len(), 2);
    for email in &sent {
        let url = &email.mailable().url;
        assert_eq!(origin_of(url), app_url, "link {url}");
        assert!(!email.text().unwrap().contains("evil.example"));
        assert!(!email.html().unwrap().contains("evil.example"));
    }

    Ok(())
}

/// The reset deletes the row only if it still holds the token that was checked: a token replaced
/// in between (a new link) is not consumed by the old one. The harness runs every query of a test
/// on one connection, so the race is shown through the claim itself, not two live requests.
#[laravel::test]
async fn a_replaced_token_cannot_be_claimed(app: Application) -> laravel::Result<()> {
    use app::actions::password_broker;

    let mail = mail::fake();
    let user = User::factory().create().await?;
    let first = reset_token(&app, &mail, &user.email).await;
    let checked = password_broker::validate_reset(&user.email, &first)
        .await?
        .expect("a valid token");
    let before = stored_hash(&user).await?;

    app.travel(61.seconds());
    let second = reset_token(&app, &mail, &user.email).await;

    assert!(
        !password_broker::claim_token(&checked).await?,
        "the checked row was replaced"
    );
    assert_eq!(
        stored_hash(&user).await?,
        before,
        "a refused claim leaves the password alone"
    );
    reset(&app, &second, &user.email, "new-password")
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn reset_page_keeps_the_token_out_of_cross_origin_referers(app: Application) {
    app.get("/reset-password/some-token?email=a%40example.test")
        .await
        .assert_ok()
        .assert_header("referrer-policy", "same-origin");
}
