//! Phase 1 review B-M2: a database error while the challenge applies a held GitHub adoption must
//! not leave the user signed in behind an error page. The held link is written before the session
//! is authenticated, so the failure ends the request with the user still a guest.
//!
//! The failure is injected with a `before_executing` hook, which is process-wide: one test per file.

use app::models::User;
use laravel::crypt;
use laravel::db;
use laravel::http::client::{self, HttpFake};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

const STATE: &str = "state-of-this-attempt-0123456789abcdef0";
const SECRET: &str = "JBSWY3DPEHPK3PXP";

fn configured() -> Application {
    app::testing::configure()
        .with_envs([
            ("GITHUB_CLIENT_ID", "fake-client-id"),
            ("GITHUB_CLIENT_SECRET", "fake-secret"),
            ("APP_URL", "https://aims.example.test"),
        ])
        .create()
}

fn github() -> HttpFake {
    client::fake()
        .with(
            "github.com/login/oauth/access_token",
            json!({ "access_token": "gho_token" }),
        )
        .with(
            "api.github.com/user/emails",
            json!([{ "email": "two@example.test", "primary": true, "verified": true }]),
        )
        .with(
            "api.github.com/user",
            json!({ "id": 583231, "login": "octocat", "name": "The Octocat", "avatar_url": null }),
        )
}

#[laravel::test(app = configured)]
async fn a_failed_held_adoption_leaves_the_user_signed_out(app: Application) -> laravel::Result<()> {
    let _http = github();
    let secret = crypt::encrypt_string(SECRET)?;
    let codes = crypt::encrypt_string(&serde_json::to_string(&["recovery01-abcdefghij"])?)?;
    let mut user = create!(User::factory() {
        email: "two@example.test",
        two_factor_secret: secret,
        two_factor_recovery_codes: codes,
    })
    .await?;
    update!(user {
        two_factor_confirmed_at: laravel::now(),
        github_id: None::<String>,
    })
    .await?;

    let pending = app
        .get(format!("/gh/callback?code=the-code&state={STATE}"))
        .with_session(json!({ "gh_intent": "login", "gh_state": STATE }))
        .await;
    pending.assert_redirect_to("/two-factor-challenge").assert_guest();

    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        if sql.starts_with("update") && sql.contains("`users`") && sql.contains("github_id") {
            Err(laravel::Error::msg("injected failure"))
        } else {
            Ok(())
        }
    });
    let code = app::actions::two_factor::code_at(SECRET, laravel::now().timestamp().as_second()).unwrap();
    let answer = app
        .post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .with_cookies_from(&pending)
        .form([("code", code.as_str())])
        .await;

    assert_eq!(answer.status().as_u16(), 500, "the injected failure surfaces");
    answer.assert_guest();
    let user = User::find_or_fail(user.id).await?;
    assert!(user.github_id.is_none(), "nothing was linked");
    Ok(())
}
