//! The settings pages. Ports `ProfileUpdateTest.php`, `ProfileTelegramUsernameTest.php`,
//! `SecurityTest.php` and `PersonalTokensTest.php`, and adds the port's own guarantees.

mod support;

use app::models::User;
use app::modules::issues::models::Issue;
use laravel::db;
use laravel::hash;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::mcp::fixture;
use support::normalize::normalize;
use support::{two_workspaces, user_in_workspace};

fn confirmed_session() -> Value {
    json!({ "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } })
}

/// The page's component, URL and own props (`names`) against the PHP fixture.
fn assert_matches_php(response: &TestResponse, name: &str, names: &[&str]) {
    let page = response.assert_inertia();
    let page = page.page();
    let expected = fixture(name);
    assert_eq!(json!(page.component), expected["component"]);
    assert_eq!(json!(page.url), expected["url"]);
    for prop in names {
        // The test server's URL has a port; the dump's has none.
        let actual = normalize(&json!(page.props.get(*prop)))
            .to_string()
            .replace(":8000/", "/");
        assert_eq!(
            serde_json::from_str::<Value>(&actual).unwrap(),
            expected["props"][prop],
            "{name}: {prop}"
        );
    }
}

fn toast(response: &TestResponse) -> Value {
    response.assert_inertia().page().flash["toast"].clone()
}

#[laravel::test]
async fn the_pages_match_the_php_contract(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    app.any_settings_redirect(&user).await;
    let profile = app.get("/settings/profile").acting_as(&user).await;
    assert_matches_php(
        &profile,
        "inertia-settings-profile.json",
        &["mustVerifyEmail", "status"],
    );
    let appearance = app.get("/settings/appearance").acting_as(&user).await;
    assert_matches_php(&appearance, "inertia-settings-appearance.json", &[]);
    let developer = app.get("/settings/developer").acting_as(&user).await;
    assert_matches_php(&developer, "inertia-settings-developer.json", &["mcp"]);
    let security = app
        .get("/settings/security")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await;
    assert_matches_php(
        &security,
        "inertia-settings-security.json",
        &["canManageTwoFactor", "twoFactorEnabled", "requiresConfirmation"],
    );

    Ok(())
}

trait SettingsRedirect {
    async fn any_settings_redirect(&self, user: &User);
}

impl SettingsRedirect for Application {
    async fn any_settings_redirect(&self, user: &User) {
        self.get("/settings")
            .acting_as(user)
            .await
            .assert_redirect_to("/settings/profile");
        self.post("/settings")
            .acting_as(user)
            .await
            .assert_redirect_to("/settings/profile");
    }
}

#[laravel::test]
async fn guests_are_sent_to_the_login_page(app: Application) {
    for uri in [
        "/settings/profile",
        "/settings/security",
        "/settings/appearance",
        "/settings/developer",
    ] {
        app.get(uri).await.assert_redirect_to("/login");
    }
}

// ---------------------------------------------------------------------------------------------
// Profile

async fn save_profile(app: &Application, user: &User, form: &[(&str, &str)]) -> TestResponse {
    app.patch("/settings/profile")
        .acting_as(user)
        .with_session(confirmed_session())
        .from("/settings/profile")
        .form(form.to_vec())
        .await
}

#[laravel::test]
async fn the_profile_can_be_updated_and_a_new_email_is_unverified(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    assert!(user.email_verified_at.is_some());

    let saved = save_profile(&app, &user, &[("name", " Test User "), ("email", "test@example.com")]).await;
    saved.assert_redirect_to("/settings/profile");
    let page = app
        .get("/settings/profile")
        .with_cookies_from(&saved)
        .acting_as(&user)
        .await;
    assert_eq!(
        toast(&page),
        json!({ "type": "success", "message": "Profile updated." })
    );

    let user = User::find_or_fail(user.id).await?;
    assert_eq!(
        (user.name.as_str(), user.email.as_str()),
        ("Test User", "test@example.com")
    );
    assert!(user.email_verified_at.is_none());

    Ok(())
}

#[laravel::test]
async fn changing_the_email_asks_for_the_password_and_the_rest_does_not(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let save = async |name: &'static str, email: String| {
        app.patch("/settings/profile")
            .acting_as(&user)
            .from("/settings/profile")
            .form([("name", name.to_owned()), ("email", email)])
            .await
    };

    save("Thief", "thief@example.test".to_owned())
        .await
        .assert_redirect_to("/user/confirm-password");
    let stored = User::find_or_fail(user.id).await?;
    assert_eq!((&stored.name, &stored.email), (&user.name, &user.email));

    save("Renamed", user.email.clone())
        .await
        .assert_redirect_to("/settings/profile");
    assert_eq!(User::find_or_fail(user.id).await?.name, "Renamed");

    Ok(())
}

#[laravel::test]
async fn an_unchanged_email_stays_verified(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    save_profile(&app, &user, &[("name", "Test User"), ("email", &user.email)])
        .await
        .assert_redirect_to("/settings/profile");

    assert!(User::find_or_fail(user.id).await?.email_verified_at.is_some());

    Ok(())
}

#[laravel::test]
async fn invalid_profiles_are_refused(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let other = user_in_workspace().await?;
    let long = "x".repeat(256);

    for (name, email, field) in [
        ("", "a@example.test", "name"),
        (long.as_str(), "a@example.test", "name"),
        ("A", "", "email"),
        ("A", "not-an-email", "email"),
        ("A", other.email.as_str(), "email"),
    ] {
        save_profile(&app, &user, &[("name", name), ("email", email)])
            .await
            .assert_redirect_back_with_errors(&[field]);
    }

    let unchanged = User::find_or_fail(user.id).await?;
    assert_eq!((unchanged.name, unchanged.email), (user.name, user.email));

    Ok(())
}

#[laravel::test]
async fn the_telegram_username_is_saved_cleared_and_validated(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let stored = async || -> laravel::Result<Option<String>> {
        Ok(db::query!("SELECT telegram_username FROM users WHERE id = {user.id}")
            .scalar::<Option<String>>()
            .await?
            .flatten())
    };
    let form = |telegram: &'static str| {
        [
            ("name", user.name.clone()),
            ("email", user.email.clone()),
            ("telegram_username", telegram.to_owned()),
        ]
    };
    let save = async |telegram: &'static str| {
        // As stored now: `acting_as` hands the app this very row, and only changed fields are written.
        let user = User::find_or_fail(user.id).await.unwrap();
        app.patch("/settings/profile")
            .acting_as(&user)
            .from("/settings/profile")
            .form(form(telegram))
            .await
    };

    save("@ana_lopez").await.assert_redirect_to("/settings/profile");
    let saved = stored().await?;
    assert_eq!(saved.as_deref(), Some("ana_lopez"), "stored without its @, as PHP does");
    let saved_user = User::find_or_fail(user.id).await?;
    let page = app.get("/settings/profile").acting_as(&saved_user).await;
    let page = page.assert_inertia();
    assert_eq!(page.page().props["auth"]["user"]["telegram_username"], "@ana_lopez");

    for refused in ["bad handle!", "@abc", "@@ana_lopez"] {
        save(refused)
            .await
            .assert_redirect_back_with_errors(&["telegram_username"]);
    }
    app.patch("/settings/profile")
        .acting_as(&user)
        .json(json!({ "name": "A", "email": user.email, "telegram_username": 1234567 }))
        .await
        .assert_status(422);
    assert_eq!(stored().await?, saved, "a refused name changes nothing");

    save("").await.assert_redirect_to("/settings/profile");
    assert_eq!(stored().await?, None);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Deleting the account

async fn count_where(table: &'static str, column: &'static str, id: u64) -> laravel::Result<i64> {
    Ok(db::table(table)
        .filter(db::col(column).eq(id))
        .count()
        .await?
        .try_into()?)
}

#[laravel::test]
async fn deleting_the_account_takes_what_php_takes_and_nothing_else(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    support::join(&b.workspace, &a.user, "member").await?;
    let written_in_b = create!(Issue::factory() {
        workspace_id: b.workspace.id,
        team_id: b.issues[0].team_id,
        workflow_state_id: b.issues[0].workflow_state_id,
        creator_user_id: a.user.id,
        number: 900_u64,
        title: "By the one who leaves",
    })
    .await?;
    let token = new_token(&app, &a.user, "laptop").await;

    let response = app
        .delete("/settings/profile")
        .acting_as(&a.user)
        .from("/settings/profile")
        .form([("password", "password")])
        .await;
    response.assert_redirect_to("/");
    app.get("/settings/profile")
        .with_cookies_from(&response)
        .await
        .assert_redirect_to("/login");

    assert_eq!(count_where("users", "id", a.user.id).await?, 0);
    assert_eq!(count_where("workspaces", "id", a.workspace.id).await?, 0);
    assert_eq!(count_where("issues", "id", written_in_b.id).await?, 0);
    assert_eq!(count_where("users", "id", b.user.id).await?, 1);
    assert_eq!(
        count_where("issues", "workspace_id", b.workspace.id).await?,
        b.issues.len() as i64
    );
    mcp_status(&app, &token.secret, 401).await;

    Ok(())
}

#[laravel::test]
async fn deleting_the_account_needs_the_password_and_is_no_oracle_for_it(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let delete = async |password: &'static str| {
        app.delete("/settings/profile")
            .acting_as(&user)
            .from("/settings/profile")
            .form([("password", password)])
            .await
    };

    delete("").await.assert_redirect_back_with_errors(&["password"]);
    for _ in 0..4 {
        delete("wrong-password")
            .await
            .assert_redirect_back_with_errors(&["password"]);
    }
    // The sixth attempt in a minute is refused even with the right password...
    delete("password").await.assert_too_many_requests();
    assert!(User::find(user.id).await?.is_some());

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Security

#[laravel::test]
async fn the_security_page_requires_a_confirmed_password(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    app.get("/settings/security")
        .acting_as(&user)
        .await
        .assert_redirect_to("/user/confirm-password");

    Ok(())
}

/// Fortify's `ensureStateIsValid`: the setup survives the page load that follows it and is dropped by
/// a later one.
#[laravel::test]
async fn an_abandoned_two_factor_setup_is_dropped(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let has_secret =
        async || -> laravel::Result<bool> { Ok(User::find_or_fail(user.id).await?.two_factor_secret.is_some()) };
    let started = app
        .post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await;
    started.assert_redirect();

    let user = User::find_or_fail(user.id).await?;
    let first = app
        .get("/settings/security")
        .acting_as(&user)
        .with_cookies_from(&started)
        .await;
    first.assert_ok();
    assert!(has_secret().await?, "the page that shows the setup keeps it");

    app.travel_to(laravel::now().plus(30.seconds()));
    app.get("/settings/security")
        .acting_as(&user)
        .with_cookies_from(&first)
        .await
        .assert_ok();
    assert!(!has_secret().await?, "coming back later drops it");

    Ok(())
}

async fn change_password(app: &Application, user: &User, current: &str, new: &str, again: &str) -> TestResponse {
    app.put("/settings/password")
        .acting_as(user)
        .from("/settings/security")
        .form([
            ("current_password", current),
            ("password", new),
            ("password_confirmation", again),
        ])
        .await
}

#[laravel::test]
async fn the_password_can_be_updated(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let token = new_token(&app, &user, "laptop").await;
    mcp_status(&app, &token.secret, 200).await;
    app::actions::password_broker::new_token(&user.email).await?;

    change_password(&app, &user, "password", "new-password", "new-password")
        .await
        .assert_redirect_to("/settings/security");

    let user = User::find_or_fail(user.id).await?;
    assert!(hash::check("new-password", &user.password).await);
    // A changed credential leaves no bearer token or reset link that outlives it (stricter than PHP).
    mcp_status(&app, &token.secret, 401).await;
    app.assert_database_count("password_reset_tokens", 0).await;

    Ok(())
}

#[laravel::test]
async fn a_refused_password_change_changes_nothing(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let token = new_token(&app, &user, "laptop").await;

    for (current, new, again, field) in [
        ("wrong-password", "new-password", "new-password", "current_password"),
        ("password", "new-password", "another-one", "password"),
        ("password", "short", "short", "password"),
    ] {
        change_password(&app, &user, current, new, again)
            .await
            .assert_redirect_back_with_errors(&[field]);
    }

    let user = User::find_or_fail(user.id).await?;
    assert!(hash::check("password", &user.password).await);
    mcp_status(&app, &token.secret, 200).await;

    Ok(())
}

#[laravel::test]
async fn password_changes_are_throttled(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    for _ in 0..6 {
        change_password(&app, &user, "wrong-password", "new-password", "new-password")
            .await
            .assert_redirect();
    }
    change_password(&app, &user, "password", "new-password", "new-password")
        .await
        .assert_too_many_requests();

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Personal tokens

struct NewToken {
    id: String,
    secret: String,
}

async fn create_token(app: &Application, user: &User, name: &str) -> TestResponse {
    app.post("/settings/developer/tokens")
        .acting_as(user)
        .with_session(json!({ "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } }))
        .json(json!({ "name": name }))
        .await
}

async fn new_token(app: &Application, user: &User, name: &str) -> NewToken {
    let response = create_token(app, user, name).await;
    response.assert_status(201);
    let body = response.json();
    NewToken {
        id: body["id"].as_str().expect("a string id").to_owned(),
        secret: body["token"].as_str().expect("the secret").to_owned(),
    }
}

async fn tokens_of(app: &Application, user: &User) -> Vec<Value> {
    let response = app.get("/settings/developer/tokens").acting_as(user).await;
    response.assert_ok();
    response.json()["tokens"].as_array().expect("a list").clone()
}

async fn mcp_status(app: &Application, bearer: &str, status: u16) {
    app.post("/mcp")
        .token(bearer)
        .header("accept", "application/json, text/event-stream")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_status(status);
}

async fn revoke_token(app: &Application, user: &User, id: &str) -> TestResponse {
    app.delete(format!("/settings/developer/tokens/{id}"))
        .acting_as(user)
        .header("accept", "application/json")
        .await
}

#[laravel::test]
async fn a_personal_token_authenticates_mcp_for_a_year(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    let response = create_token(&app, &user, "  Herdr laptop ").await;
    response.assert_status(201);
    let body = response.json();
    let keys: Vec<&String> = body.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["id", "name", "created_at", "expires_at", "token"]);
    assert_eq!(body["name"], "Herdr laptop");
    let secret = body["token"].as_str().unwrap();
    mcp_status(&app, secret, 200).await;

    let stored: Option<String> = db::query!("SELECT token_hash FROM oauth_personal_tokens")
        .scalar()
        .await?;
    assert_ne!(stored.as_deref(), Some(secret), "only its hash is stored");

    app.travel_to(laravel::now().plus((365 * 24 + 1).hours()));
    mcp_status(&app, secret, 401).await;
    assert!(
        tokens_of(&app, &user).await.is_empty(),
        "an expired token is not listed"
    );

    Ok(())
}

#[laravel::test]
async fn only_the_callers_live_tokens_are_listed_newest_first(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let other = user_in_workspace().await?;
    let first = new_token(&app, &user, "same").await;
    let second = new_token(&app, &user, "same").await;
    new_token(&app, &other, "theirs").await;

    let tokens = tokens_of(&app, &user).await;
    let ids: Vec<&str> = tokens.iter().map(|token| token["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [&second.id, &first.id]);
    let keys: Vec<&String> = tokens[0].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["id", "name", "created_at", "expires_at"]);

    Ok(())
}

#[laravel::test]
async fn a_revoked_token_is_dead_and_only_its_owner_can_revoke_it(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let intruder = user_in_workspace().await?;
    let token = new_token(&app, &user, "laptop").await;

    for unknown in ["nope", "0", "-1", "99999999999999999999999"] {
        revoke_token(&app, &user, unknown).await.assert_not_found();
    }
    revoke_token(&app, &intruder, &token.id).await.assert_not_found();
    mcp_status(&app, &token.secret, 200).await;

    revoke_token(&app, &user, &token.id).await.assert_no_content();
    assert!(tokens_of(&app, &user).await.is_empty());
    mcp_status(&app, &token.secret, 401).await;
    revoke_token(&app, &user, &token.id).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn token_names_are_validated(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    for name in [String::new(), "   ".to_owned(), "x".repeat(61)] {
        let response = create_token(&app, &user, &name).await;
        response.assert_status(422);
        assert!(response.json()["errors"]["name"].is_array(), "{name:?}");
    }
    create_token(&app, &user, &"ñ".repeat(60)).await.assert_status(201);

    Ok(())
}

/// The form calls the endpoint with `fetch()`, which gets a 423; it then sends the browser through
/// the confirmation, which comes back to the page.
#[laravel::test]
async fn creating_a_token_needs_a_recent_password_confirmation(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    app.post("/settings/developer/tokens")
        .acting_as(&user)
        .json(json!({ "name": "laptop" }))
        .await
        .assert_status(423);
    assert!(tokens_of(&app, &user).await.is_empty());

    app.get("/settings/developer/confirm-password")
        .acting_as(&user)
        .await
        .assert_redirect_to("/user/confirm-password");
    app.get("/settings/developer/confirm-password")
        .acting_as(&user)
        .with_session(json!({ "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } }))
        .await
        .assert_redirect_to("/settings/developer");

    Ok(())
}

#[laravel::test]
async fn token_generation_is_throttled(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    for n in 0..10 {
        new_token(&app, &user, &format!("token {n}")).await;
    }
    create_token(&app, &user, "one too many")
        .await
        .assert_too_many_requests();

    Ok(())
}

#[laravel::test]
async fn personal_tokens_require_a_login(app: Application) {
    app.post("/settings/developer/tokens")
        .json(json!({ "name": "x" }))
        .await
        .assert_status(401);
    app.get("/settings/developer/tokens")
        .header("accept", "application/json")
        .await
        .assert_status(401);
}

#[laravel::test]
async fn personal_tokens_are_not_connected_clients(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    new_token(&app, &user, "a").await;
    new_token(&app, &user, "b").await;

    let page = app.get("/settings/developer").acting_as(&user).await;
    assert_eq!(page.assert_inertia().page().props["mcp"]["clients"], json!([]));
    app.post("/settings/developer/clients/dedupe")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/developer");
    assert_eq!(tokens_of(&app, &user).await.len(), 2);

    Ok(())
}

/// PHP's `RequireWorkspace` lets every `/settings` page through.
#[laravel::test]
async fn a_user_without_a_workspace_reaches_the_settings_but_not_the_trash(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/settings/profile").acting_as(&user).await.assert_ok();
    app.get("/trash")
        .acting_as(&user)
        .await
        .assert_redirect_to("/onboarding");

    Ok(())
}
