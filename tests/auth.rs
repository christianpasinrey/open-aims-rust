use std::collections::BTreeSet;

use app::models::User;
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

/// The reference page captured from the PHP app: `{component, props, url}`.
fn reference_page(name: &str) -> Value {
    fixture(name)
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

const CREDENTIALS_FAILED: &str = "These credentials do not match our records.";

/// The instant the PHP reference dump froze its clock at for the first dataset object.
fn php_dump_instant() -> Timestamp {
    "2026-01-15T09:01:00Z".parse().unwrap()
}

#[laravel::test]
async fn php_bcrypt_hash_authenticates(app: Application) -> laravel::Result<()> {
    let php = fixture("password-hash.json");
    let hash = php["hash"].as_str().unwrap();
    assert!(hash.starts_with("$2y$"), "the fixture is a PHP `$2y$` hash");
    let user = create!(User::factory() { password: PasswordHash::from(hash) }).await?;

    app.post("/login")
        .from("/login")
        .form([
            ("email", user.email.as_str()),
            ("password", php["plain"].as_str().unwrap()),
            ("remember", "on"),
        ])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    let stored: String = db::query!("SELECT password FROM users WHERE id = {user.id}")
        .scalar()
        .await?
        .unwrap();
    assert_eq!(
        stored, hash,
        "Phase 0 never rewrites a PHP hash (the tests hash with 4 rounds, PHP's has 12)"
    );

    Ok(())
}

#[laravel::test]
async fn wrong_password_is_rejected(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/login")
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "wrong-password")])
        .await
        .assert_redirect_back_with_errors(&["email"])
        .assert_invalid_messages(&[("email", CREDENTIALS_FAILED)])
        .assert_session_has_input("email", user.email.as_str())
        .assert_guest();

    app.post("/login")
        .from("/login")
        .form([("email", "nobody@example.test"), ("password", "password")])
        .await
        .assert_invalid_messages(&[("email", CREDENTIALS_FAILED)])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn login_is_rate_limited(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let email = user.email.to_uppercase();

    for _ in 0..5 {
        app.post("/login")
            .from("/login")
            .form([("email", email.as_str()), ("password", "wrong-password")])
            .await
            .assert_redirect_back_with_errors(&["email"]);
    }

    // Fortify's `throttle:login` middleware counts every request, so even the right password is refused...
    app.post("/login")
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_too_many_requests()
        .assert_guest();

    app.post("/login")
        .from("/login")
        .with_ip([203, 0, 113, 7])
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn logout_ends_the_session(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    login.assert_authenticated_as(&user);

    let logout = app.post("/logout").with_cookies_from(&login).await;
    logout.assert_redirect_to("/").assert_guest();

    app.get("/dashboard")
        .with_cookies_from(&logout)
        .await
        .assert_redirect_to("/login");

    app.post("/logout").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn home_redirects_authenticated_users(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/").acting_as(&user).await.assert_redirect_to("/issues");
    app.get("/").await.assert_ok().assert_inertia().component("Welcome");

    Ok(())
}

#[laravel::test]
async fn guest_is_sent_to_login(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/dashboard").await.assert_redirect_to("/login");
    app.get("/dashboard")
        .acting_as(&user)
        .await
        .assert_redirect_to("/issues");
    app.get("/login")
        .acting_as(&user)
        .await
        .assert_redirect_to("/dashboard");

    Ok(())
}

#[laravel::test]
async fn auth_user_serialises_like_php(app: Application) -> laravel::Result<()> {
    let expected = fixture("inertia-issues-index.json")["props"]["auth"]["user"].clone();
    let at: Timestamp = expected["created_at"].as_str().unwrap().parse().unwrap();
    let user = create!(User::factory() {
        name: expected["name"].as_str().unwrap(),
        email: expected["email"].as_str().unwrap(),
        email_verified_at: at,
        created_at: at,
        updated_at: at,
    })
    .await?;

    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;

    // `/issues` is not ported yet; any Inertia response carries the shared props, the 404 page included...
    let response = app.get("/no-such-page").with_cookies_from(&login).await;
    let page = response.assert_inertia();
    let mut actual = page.page().props["auth"]["user"].clone();
    assert_eq!(actual["id"], json!(user.id));
    actual["id"] = json!("<id:user:1>");

    assert_eq!(
        actual, expected,
        "auth.user differs from tests/fixtures/php/inertia-issues-index.json"
    );

    Ok(())
}

#[laravel::test]
async fn timestamps_round_trip_in_utc(_app: Application) -> laravel::Result<()> {
    let at = php_dump_instant();
    let user = create!(User::factory() { created_at: at, updated_at: at }).await?;

    let read = User::find_or_fail(user.id).await?;
    assert_eq!(read.created_at, Some(at));

    let row = db::query!(
        "SELECT UNIX_TIMESTAMP(created_at) AS epoch, @@session.time_zone AS zone FROM users WHERE id = {user.id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(
        row.try_get::<String>("zone")?,
        "+00:00",
        "the connection stores true UTC instants"
    );
    assert_eq!(row.try_get::<i64>("epoch")?, at.as_second());

    Ok(())
}

/// Every key path of a JSON value, dot-separated. Objects are walked; arrays and scalars are leaves.
/// Values are not compared, so the fixture's placeholder rules (ids, tokens, host) do not come into play:
/// the guest login page carries none of them.
fn key_paths(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    let Value::Object(map) = value else { return };
    for (key, child) in map {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        out.insert(path.clone());
        key_paths(child, &path, out);
    }
}

#[laravel::test]
async fn login_page_renders_the_vue_login_component(app: Application) {
    let reference = reference_page("inertia-login.json");

    let response = app.get("/login").await;
    response.assert_ok();
    let page = response.assert_inertia();
    page.component(reference["component"].as_str().unwrap());

    let mut expected = BTreeSet::new();
    key_paths(&reference["props"], "", &mut expected);
    let mut actual = BTreeSet::new();
    key_paths(&Value::Object(page.page().props.clone()), "", &mut actual);
    // The framework adds `head` (the page's <head> tags, which PHP renders in Blade instead of props).
    actual.retain(|path| path != "head" && !path.starts_with("head."));

    assert_eq!(
        actual, expected,
        "prop key paths differ from tests/fixtures/php/inertia-login.json"
    );
}

#[laravel::test]
async fn inertia_404_renders_the_error_page(app: Application) {
    let version = app.get("/login").await.assert_inertia().page().version.clone();

    let response = app
        .get("/no-such-page")
        .header("x-inertia", "true")
        .header("x-inertia-version", version.as_str())
        .await;

    response.assert_not_found();
    response
        .assert_inertia()
        .component("Error")
        .equals("error.status", 404)
        .equals("error.message", "Not Found");
}

#[laravel::test]
async fn login_is_refused_for_users_with_two_factor_enabled(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { two_factor_confirmed_at: php_dump_instant() }).await?;

    app.post("/login")
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_back_with_errors(&["email"])
        .assert_invalid_messages(&[("email", "Two-factor sign-in is not available yet.")])
        .assert_guest();

    app.post("/login")
        .from("/login")
        .form([("email", user.email.as_str()), ("password", "wrong-password")])
        .await
        .assert_invalid_messages(&[("email", CREDENTIALS_FAILED)])
        .assert_guest();

    Ok(())
}

/// Expected strings follow the PHP model: `datetime` casts serialise through `serializeDate`,
/// `TelegramUsername::jsonSerialize` adds the `@`, and the `github_*` columns are plain strings.
#[laravel::test]
async fn user_serialisers_handle_set_values(_app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() {
        telegram_username: "ada_example",
        two_factor_confirmed_at: php_dump_instant(),
        github_id: "12345",
        github_login: "ada-example",
        github_avatar_url: "https://avatars.githubusercontent.com/u/12345",
    })
    .await?;

    let json = serde_json::to_value(&user).unwrap();

    assert_eq!(json["telegram_username"], "@ada_example");
    assert_eq!(json["two_factor_confirmed_at"], "2026-01-15T09:01:00.000000Z");
    assert_eq!(json["github_id"], "12345");
    assert_eq!(json["github_login"], "ada-example");
    assert_eq!(
        json["github_avatar_url"],
        "https://avatars.githubusercontent.com/u/12345"
    );
    for hidden in [
        "password",
        "remember_token",
        "two_factor_secret",
        "two_factor_recovery_codes",
    ] {
        assert!(json.get(hidden).is_none(), "{hidden} must never serialise");
    }

    Ok(())
}
