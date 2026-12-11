//! Email verification, as Fortify's `EmailVerificationPromptController`, `VerifyEmailController`
//! and `EmailVerificationNotificationController`. Ports `tests/Feature/Auth/EmailVerificationTest.php`
//! and `VerificationNotificationTest.php`, and adds the security checks of Phase 1, Task 1.1.
//! `User` is not `MustVerifyEmail` in PHP, so nothing requires a verified email.

mod support;

use app::mail::VerifyEmailMail;
use app::models::User;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::Value;

use support::mail::{assert_same_html, normalized, php_mail};

fn reference_page(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Asks for a verification mail as `user` and returns the link it carries.
async fn verification_link(app: &Application, mail: &mail::MailFake, user: &User) -> String {
    app.post("/email/verification-notification")
        .acting_as(user)
        .await
        .assert_redirect();
    let sent = mail.sent::<VerifyEmailMail>();
    sent.last()
        .expect("a verification mail was sent")
        .mailable()
        .url
        .clone()
}

/// The path and query of an absolute link, which the test client requests.
fn path_of(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    after_scheme[after_scheme.find('/').unwrap()..].to_owned()
}

async fn verified_at(user: &User) -> laravel::Result<Option<Timestamp>> {
    Ok(User::find_or_fail(user.id).await?.email_verified_at)
}

// ---------------------------------------------------------------------------------------------
// EmailVerificationTest.php

#[laravel::test]
async fn email_verification_screen_can_be_rendered(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;

    app.get("/email/verify")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/VerifyEmail");

    Ok(())
}

#[laravel::test]
async fn email_can_be_verified(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;
    let link = verification_link(&app, &mail, &user).await;

    app.get(path_of(&link))
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard?verified=1");

    assert!(verified_at(&user).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn email_is_not_verified_with_invalid_hash(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = create!(User::factory() { email: "first@example.test", email_verified_at: None::<Timestamp> }).await?;
    let link = verification_link(&app, &mail, &user).await;
    // The hash is of the address the link was sent to: change the address and it no longer matches...
    db::query!("UPDATE users SET email = 'second@example.test' WHERE id = {user.id}")
        .statement()
        .await?;
    let user = User::find_or_fail(user.id).await?;

    app.get(path_of(&link)).acting_as(&user).await.assert_forbidden();

    assert!(verified_at(&user).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn email_is_not_verified_with_invalid_user_id(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;
    let other = User::factory().unverified().create().await?;
    let link = verification_link(&app, &mail, &other).await;

    app.get(path_of(&link)).acting_as(&user).await.assert_forbidden();

    assert!(verified_at(&user).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn verified_user_is_redirected_to_dashboard_from_verification_prompt(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/email/verify")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn already_verified_user_visiting_verification_link_is_redirected(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;
    let link = verification_link(&app, &mail, &user).await;
    app.get(path_of(&link)).acting_as(&user).await;
    let first = verified_at(&user).await?;
    // `acting_as` sends the model as given: reload it, as the session guard would...
    let user = User::find_or_fail(user.id).await?;

    app.travel(5.minutes());
    app.get(path_of(&link))
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard?verified=1");

    assert_eq!(verified_at(&user).await?, first, "verifying twice keeps the first time");

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// VerificationNotificationTest.php

#[laravel::test]
async fn sends_verification_notification(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;

    app.post("/email/verification-notification")
        .acting_as(&user)
        .await
        .assert_redirect_to("/")
        .assert_session_has("status", "verification-link-sent");

    mail.assert_sent_times::<VerifyEmailMail>(1);
    mail.assert_sent_where::<VerifyEmailMail>(|sent| sent.has_to(&user.email));

    Ok(())
}

#[laravel::test]
async fn does_not_send_verification_notification_if_email_is_verified(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().create().await?;

    app.post("/email/verification-notification")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    mail.assert_nothing_sent();

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The PHP contract: page and mail

#[laravel::test]
async fn verify_email_page_matches_php_fixture(app: Application) -> laravel::Result<()> {
    let reference = reference_page("inertia-verify-email.json");
    let user = User::factory().unverified().create().await?;

    let response = app
        .get("/email/verify")
        .acting_as(&user)
        .with_session(json!({ "status": "verification-link-sent" }))
        .await;
    let page = response.assert_inertia();
    page.component(reference["component"].as_str().unwrap())
        .equals("status", "verification-link-sent");
    assert_eq!(page.page().url, reference["url"].as_str().unwrap());
    let mut actual: Vec<_> = page.page().props.keys().filter(|key| *key != "head").cloned().collect();
    let mut expected: Vec<_> = reference["props"].as_object().unwrap().keys().cloned().collect();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected, "top-level prop keys");

    Ok(())
}

#[laravel::test]
async fn verification_mail_matches_php_fixture(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = create!(User::factory() {
        name: "Ada Example",
        email: "ada@example.test",
        email_verified_at: None::<Timestamp>,
    })
    .await?;

    app.post("/email/verification-notification").acting_as(&user).await;

    let sent = mail.sent::<VerifyEmailMail>();
    assert_eq!(sent.len(), 1);
    let rust = normalized(&sent[0], user.id);
    let php = php_mail("mail-verify-email.json");

    assert_eq!(rust["subject"], php["subject"]);
    assert_eq!(rust["from"], php["from"]);
    assert_eq!(rust["to"], php["to"]);
    assert_eq!(rust["text"], php["text"], "text body");
    assert_same_html(rust["html"].as_str().unwrap(), php["html"].as_str().unwrap());

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Security

#[laravel::test]
async fn verification_link_of_user_a_cannot_verify_user_b(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user_a = User::factory().unverified().create().await?;
    let user_b = User::factory().unverified().create().await?;
    let link_a = verification_link(&app, &mail, &user_a).await;

    app.get(path_of(&link_a)).acting_as(&user_b).await.assert_forbidden();

    assert!(verified_at(&user_b).await?.is_none());
    assert!(verified_at(&user_a).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn tampered_verification_link_is_refused(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;
    let link = path_of(&verification_link(&app, &mail, &user).await);

    let (before, signature) = link.split_once("signature=").unwrap();
    let flipped = if signature.starts_with('0') { "1" } else { "0" };
    let tampered = format!("{before}signature={flipped}{}", &signature[1..]);
    app.get(tampered).acting_as(&user).await.assert_forbidden();

    let unsigned = link.split_once('?').unwrap().0.to_owned();
    app.get(unsigned).acting_as(&user).await.assert_forbidden();

    let later = link.replacen("expires=", "expires=9", 1);
    app.get(later).acting_as(&user).await.assert_forbidden();

    assert!(verified_at(&user).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn expired_verification_link_is_refused(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;
    let link = verification_link(&app, &mail, &user).await;

    app.travel(61.minutes());

    app.get(path_of(&link)).acting_as(&user).await.assert_forbidden();
    assert!(verified_at(&user).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn verification_routes_share_the_6_per_minute_throttle(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;
    // The limiter refills one attempt every 10 s on the app's clock: a run slower than that under
    // load let the seventh request through (close-out item 8). A stopped clock makes it exact.
    app.freeze_time();

    for _ in 0..6 {
        app.post("/email/verification-notification")
            .acting_as(&user)
            .await
            .assert_redirect();
    }
    let link = mail.sent::<VerifyEmailMail>()[0].mailable().url.clone();

    app.get(path_of(&link))
        .acting_as(&user)
        .await
        .assert_too_many_requests();
    app.post("/email/verification-notification")
        .acting_as(&user)
        .await
        .assert_too_many_requests();
    mail.assert_sent_times::<VerifyEmailMail>(6);

    Ok(())
}

#[laravel::test]
async fn verification_routes_need_a_login(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;
    let link = verification_link(&app, &mail, &user).await;

    app.get("/email/verify").await.assert_redirect_to("/login");
    app.post("/email/verification-notification")
        .await
        .assert_redirect_to("/login");
    app.get(path_of(&link)).await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn verification_post_is_csrf_protected(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;

    app.post("/email/verification-notification")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");
    mail.assert_nothing_sent();

    Ok(())
}

/// PHP's `verified` middleware never blocks: `User` is not `MustVerifyEmail`.
#[laravel::test]
async fn unverified_users_are_not_blocked(app: Application) -> laravel::Result<()> {
    let user = User::factory().unverified().create().await?;

    app.get("/dashboard")
        .acting_as(&user)
        .await
        .assert_redirect_to("/issues");

    Ok(())
}

/// What a forged `Host` does to the verification link. In production `TrustHosts` answers `400`
/// to any host but `APP_URL`'s before a handler runs. It is off in `local` and `testing`, and
/// there the link is signed for the host the request named: the framework signs the request's
/// origin and offers no public way to sign an absolute URL of our choosing. The link still goes
/// only to the logged-in user's own address and verifies only that user's own address.
#[laravel::test]
async fn verification_link_is_built_for_a_trusted_host_only(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let user = User::factory().unverified().create().await?;

    app.post("/email/verification-notification")
        .acting_as(&user)
        .header("host", "evil.example")
        .await
        .assert_redirect();

    let sent = mail.sent::<VerifyEmailMail>();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].has_to(&user.email));
    assert_eq!(sent[0].to().len(), 1);
    let link = &sent[0].mailable().url;
    assert!(
        link.starts_with("http://evil.example/email/verify/"),
        "with TrustHosts off the link names the forged host: {link}"
    );

    Ok(())
}
