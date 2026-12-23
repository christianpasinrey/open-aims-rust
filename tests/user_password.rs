//! `user:password`: whoever runs the server sets a new password for an account (the fork's
//! `SetUserPasswordCommand`).

mod support;

use app::models::User;
use app::oauth::personal_tokens;
use laravel::testing::prelude::*;
use serde_json::json;

const PASSWORD: &str = "correct-horse-battery";

async fn ada() -> laravel::Result<User> {
    let mut user = User::factory().create().await?;
    laravel::model::update!(user {
        name: "Ada",
        email: "ada@example.test"
    })
    .await?;
    Ok(user)
}

const CONFIRM: &str = "¿Cambiar la contraseña de Ada y cerrar todas sus sesiones y tokens?";

#[laravel::test]
async fn it_sets_the_password_and_ends_every_session_and_token(app: Application) -> laravel::Result<()> {
    let user = ada().await?;
    let signed_in = app
        .post("/login")
        .form([("email", "ada@example.test"), ("password", "password")])
        .await;
    signed_in.assert_redirect();
    let (_, secret) = personal_tokens::issue(user.id, "laptop").await?;
    let call = async || {
        app.post("/mcp")
            .header("authorization", format!("Bearer {secret}"))
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
            .await
    };
    call().await.assert_ok();
    app.post("/forgot-password")
        .form([("email", "ada@example.test")])
        .await
        .assert_redirect();
    app.assert_database_count("password_reset_tokens", 1).await;

    let result = app
        .command("user:password ada@example.test")
        .expects_password("Nueva contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_confirmation(CONFIRM, true)
        .await;
    result.assert_successful();
    result.assert_output_contains("Contraseña cambiada.");
    result
        .assert_output_missing(PASSWORD)
        .assert_error_output_missing(PASSWORD);

    call().await.assert_status(401);
    app.assert_database_count("password_reset_tokens", 0).await;
    app.get("/settings/profile")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/login");
    app.post("/login")
        .form([("email", "ada@example.test"), ("password", PASSWORD)])
        .await
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn it_changes_nothing_without_a_confirmation_or_an_account(app: Application) -> laravel::Result<()> {
    let user = ada().await?;

    app.command("user:password ada@example.test")
        .expects_password("Nueva contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_confirmation(CONFIRM, false)
        .await
        .assert_failed();
    app.command("user:password nobody@example.test")
        .await
        .assert_failed()
        .assert_error_output_contains("No hay ninguna cuenta con ese email.");
    app.command("user:password ada@example.test")
        .expects_password("Nueva contraseña", "short")
        .await
        .assert_failed();

    app.command("user:password ada@example.test --no-interaction")
        .await
        .assert_failed()
        .assert_error_output_contains("user:password is interactive by design; run it from a terminal.");

    assert_eq!(User::find_or_fail(user.id).await?.password, user.password);
    Ok(())
}
