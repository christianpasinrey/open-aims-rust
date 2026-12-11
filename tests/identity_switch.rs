//! A second person on the same browser must not inherit the first one's session state, and a user
//! whose workspace was taken away must still be able to sign out.

mod support;

use app::actions::two_factor;
use app::models::User;
use laravel::crypt;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use support::two_workspaces;

fn left_behind() -> Value {
    json!({
        "current_workspace_id": 4242,
        "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() },
    })
}

/// Stricter than Laravel, whose login regenerates the session id but keeps its data.
#[laravel::test]
async fn signing_in_forgets_the_previous_identitys_session_keys(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/login")
        .with_session(left_behind())
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect()
        .assert_session_missing("current_workspace_id")
        .assert_session_missing("auth.password_confirmed_at");

    Ok(())
}

#[laravel::test]
async fn completing_the_challenge_forgets_the_previous_identitys_session_keys(app: Application) -> laravel::Result<()> {
    let now: Timestamp = "2026-12-10T12:00:05Z".parse().unwrap();
    app.travel_to(now);
    let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
    let mut user = create!(User::factory() {
        two_factor_secret: crypt::encrypt_string(secret)?,
        two_factor_recovery_codes: crypt::encrypt_string("[]")?,
    })
    .await?;
    update!(user {
        two_factor_confirmed_at: laravel::now()
    })
    .await?;

    let pending = app
        .post("/login")
        .with_session(left_behind())
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    pending.assert_redirect_to("/two-factor-challenge");

    let code = two_factor::code_at(secret, now.as_second()).unwrap();
    app.post("/two-factor-challenge")
        .with_cookies_from(&pending)
        .form([("code", code.as_str())])
        .await
        .assert_redirect()
        .assert_session_missing("current_workspace_id")
        .assert_session_missing("auth.password_confirmed_at");

    Ok(())
}

/// PHP's `ResolveWorkspace` is appended to the `web` group, so its `403` also catches logout; this
/// app lets logout through (deviation: stricter on the user's behalf, never a trap).
#[laravel::test]
async fn a_user_whose_workspace_answers_403_can_still_log_out(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let stale = json!({ "current_workspace_id": b.workspace.id });

    app.get("/dashboard")
        .acting_as(&a.user)
        .with_session(stale.clone())
        .await
        .assert_status(403);

    app.post("/logout")
        .acting_as(&a.user)
        .with_session(stale)
        .await
        .assert_redirect_to("/")
        .assert_guest();

    Ok(())
}
