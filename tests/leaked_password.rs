//! PHP's `Password::uncompromised()`: a password that appears in a data leak is refused wherever one
//! is chosen. The invitation form's case is in `invitations_behaviour.rs`.

use app::leaked_password::LeakedPasswordCheck;
use app::mail::ResetPasswordMail;
use app::models::User;
use laravel::hash;
use laravel::http::client::{self, HttpFake};
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use sha1::{Digest, Sha1};

const PASSWORD: &str = "Strong-Pass-123!";
const REFUSED: &str = "The given password has appeared in a data leak. Please choose a different password.";

/// The tests refuse `APP_ENV=production`, so production's rules are installed as `src/app.rs` does.
fn production() -> Application {
    app::testing::configure()
        .with_services(|app| {
            app.instance(app::password_defaults(true));
            app.instance(LeakedPasswordCheck { enabled: true });
        })
        .create()
}

fn sha1_of(password: &str) -> String {
    hex::encode_upper(Sha1::digest(password.as_bytes()))
}

/// The leak service, answering that [`PASSWORD`] was seen `count` times.
fn leaks(count: u32) -> HttpFake {
    let suffix = &sha1_of(PASSWORD)[5..];
    let body = format!("0018A45C4D1DEF81644B54AB7F969B88D65:12\r\n{suffix}:{count}\r\n");
    client::fake().with("api.pwnedpasswords.com/*", body)
}

async fn change_password(app: &Application, user: &User, new: &str) -> TestResponse {
    app.put("/settings/password")
        .acting_as(user)
        .from("/settings/security")
        .form([
            ("current_password", "password"),
            ("password", new),
            ("password_confirmation", new),
        ])
        .await
}

async fn has_password(user: &User, password: &str) -> laravel::Result<bool> {
    Ok(hash::check(password, &User::find_or_fail(user.id).await?.password).await)
}

#[laravel::test(app = production)]
async fn a_leaked_password_is_refused_and_only_its_hash_prefix_is_sent(app: Application) -> laravel::Result<()> {
    let http = leaks(3);
    let user = User::factory().create().await?;

    change_password(&app, &user, PASSWORD)
        .await
        .assert_invalid_messages(&[("password", REFUSED)]);

    assert!(has_password(&user, "password").await?);
    http.assert_sent_count(1);
    let url = format!("https://api.pwnedpasswords.com/range/{}", &sha1_of(PASSWORD)[..5]);
    http.assert_sent(|request| request.url() == url && request.has_header("add-padding", "true"));

    Ok(())
}

#[laravel::test(app = production)]
async fn a_padding_entry_is_not_a_leak(app: Application) -> laravel::Result<()> {
    let _http = leaks(0);
    let user = User::factory().create().await?;

    change_password(&app, &user, PASSWORD).await.assert_valid(&["password"]);

    assert!(has_password(&user, PASSWORD).await?);

    Ok(())
}

#[laravel::test(app = production)]
async fn the_password_is_accepted_when_the_service_fails(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let _http = client::fake().with("api.pwnedpasswords.com/*", client::failed_connection());
    change_password(&app, &user, PASSWORD).await.assert_valid(&["password"]);

    assert!(has_password(&user, PASSWORD).await?);

    Ok(())
}

#[laravel::test(app = production)]
async fn a_weak_password_is_refused_without_asking_the_service(app: Application) -> laravel::Result<()> {
    let http = leaks(3);
    let user = User::factory().create().await?;

    change_password(&app, &user, "short")
        .await
        .assert_invalid(&["password"]);

    http.assert_sent_count(0);

    Ok(())
}

#[laravel::test]
async fn outside_production_nothing_is_asked(app: Application) -> laravel::Result<()> {
    let http = leaks(3);
    let user = User::factory().create().await?;

    change_password(&app, &user, PASSWORD).await.assert_valid(&["password"]);

    http.assert_sent_count(0);

    Ok(())
}

#[laravel::test(app = production)]
async fn a_reset_refuses_a_leaked_password(app: Application) -> laravel::Result<()> {
    let _http = leaks(3);
    let mail = mail::fake();
    let user = User::factory().create().await?;
    app.post("/forgot-password").form([("email", &user.email)]).await;
    let sent = mail.queued::<ResetPasswordMail>();
    let path = sent[0].mailable().url.split('?').next().unwrap();
    let token = path.rsplit('/').next().unwrap();

    app.post("/reset-password")
        .form([
            ("token", token),
            ("email", user.email.as_str()),
            ("password", PASSWORD),
            ("password_confirmation", PASSWORD),
        ])
        .await
        .assert_invalid_messages(&[("password", REFUSED)]);

    assert!(has_password(&user, "password").await?);

    Ok(())
}

#[laravel::test(app = production)]
async fn user_create_refuses_a_leaked_password(app: Application) -> laravel::Result<()> {
    let _http = leaks(3);

    app.command("user:create")
        .expects_question("Nombre", "Ines Vega")
        .expects_question("Email", "ines@example.com")
        .expects_password("Contraseña", PASSWORD)
        .await
        .assert_failed()
        .assert_error_output_contains(REFUSED);

    assert_eq!(User::query().count().await?, 0);

    Ok(())
}
