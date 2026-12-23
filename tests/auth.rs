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

/// One IPv6 client owns a whole `/64`: moving inside it must not give five more attempts.
#[laravel::test]
async fn login_attempts_count_an_ipv6_network_as_one_client(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let attempt = async |ip: std::net::Ipv6Addr, password: &str| {
        app.post("/login")
            .from("/login")
            .with_ip(ip)
            .form([("email", user.email.as_str()), ("password", password)])
            .await
    };

    for host in 1..=5 {
        attempt(
            std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 0, 0, 0, host),
            "wrong-password",
        )
        .await
        .assert_redirect_back_with_errors(&["email"]);
    }

    attempt(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 0, 0, 0, 6), "password")
        .await
        .assert_too_many_requests();
    attempt(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 2, 0, 0, 0, 1), "password")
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
    use app::modules::workspaces::models::{Workspace, WorkspaceMember};

    let user = User::factory().create().await?;

    // `/` is not on `RequireWorkspace`'s allow-list: without a workspace the user is sent to onboarding.
    app.get("/").acting_as(&user).await.assert_redirect_to("/onboarding");
    let workspace = create!(Workspace::factory() { owner: &user }).await?;
    create!(WorkspaceMember::factory() { workspace: &workspace, user: &user, role: "owner" }).await?;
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

// ---------------------------------------------------------------------------------------------
// `TelegramUsername` (PHP `app/ValueObjects/TelegramUsername.php` and `TelegramUsernameCast`):
// `tests/Feature/UserTelegramUsernameCastTest.php` (5 cases) and `tests/Unit/TelegramUsernameTest.php`
// (2 cases), by name. PHP's cast runs on every model write; the column is written in Phase 6
// (`PATCH /settings/profile`), which stores `TelegramUsername::for_storage`'s value.

mod telegram_username {
    use app::models::{TelegramUsername, User};
    use laravel::model::create;
    use laravel::testing::prelude::*;

    async fn user_with(stored: Option<&str>) -> laravel::Result<User> {
        create!(User::factory() {
            telegram_username: stored.map(str::to_owned),
        })
        .await
    }

    fn serialized(user: &User) -> serde_json::Value {
        serde_json::to_value(user).unwrap()["telegram_username"].clone()
    }

    /// PHP: it casts telegram_username correctly.
    #[laravel::test]
    async fn casts_telegram_username_correctly(app: Application) -> laravel::Result<()> {
        let stored = TelegramUsername::for_storage(Some("alice_123")).unwrap();
        let user = user_with(stored.as_deref()).await?;

        assert_eq!(serialized(&user), "@alice_123");
        app.assert_database_has("users", json!({ "id": user.id, "telegram_username": "alice_123" }))
            .await;
        Ok(())
    }

    /// PHP: it handles null values.
    #[laravel::test]
    async fn handles_null_values(_app: Application) -> laravel::Result<()> {
        assert_eq!(TelegramUsername::for_storage(None), Ok(None));
        let user = user_with(None).await?;

        assert_eq!(serialized(&user), serde_json::Value::Null);
        Ok(())
    }

    /// PHP: it sets via cast and validates (a leading `@` is accepted and stripped for storage).
    #[laravel::test]
    async fn sets_via_cast_and_validates(app: Application) -> laravel::Result<()> {
        let stored = TelegramUsername::for_storage(Some("@bob_99")).unwrap();
        assert_eq!(stored.as_deref(), Some("bob_99"));
        let user = user_with(stored.as_deref()).await?;

        assert_eq!(serialized(&user), "@bob_99");
        app.assert_database_has("users", json!({ "id": user.id, "telegram_username": "bob_99" }))
            .await;
        Ok(())
    }

    /// PHP: it rejects a handle shorter than the minimum.
    #[laravel::test]
    fn rejects_a_handle_shorter_than_the_minimum() {
        assert!(TelegramUsername::for_storage(Some("@bob")).is_err());
    }

    /// PHP: it throws on invalid set.
    #[laravel::test]
    fn throws_on_invalid_set() {
        let error = TelegramUsername::for_storage(Some("bad!")).unwrap_err();
        assert_eq!(error.to_string(), "Invalid Telegram username: bad!");
    }

    /// PHP (unit): it normalizes username and throws for invalid.
    #[laravel::test]
    fn normalizes_username_and_throws_for_invalid() {
        let handle = TelegramUsername::parse("@alice123").unwrap();
        assert_eq!(handle.to_string(), "@alice123");
        assert_eq!(handle.to_database(), "alice123");

        let handle = TelegramUsername::parse("bob_1").unwrap();
        assert_eq!(handle.to_string(), "@bob_1");
        assert_eq!(serde_json::to_value(&handle).unwrap(), "@bob_1");
    }

    /// PHP (unit): it throws for invalid usernames.
    #[laravel::test]
    fn throws_for_invalid_usernames() {
        assert!(TelegramUsername::parse("ab").is_err());
    }

    /// The edges of PHP's rule: `trim`, then every leading `@` off, then 5 to 32 of `[A-Za-z0-9_]`
    /// (ASCII only; an empty value stores NULL).
    #[laravel::test]
    fn the_rule_is_phps_to_the_character() {
        for valid in ["abcde", &"a".repeat(32), " \t@@alice_1\n", "\0ALICE_1\x0B", "12345"] {
            assert!(TelegramUsername::parse(valid).is_ok(), "{valid:?}");
        }
        for invalid in [
            "abcd",
            &"a".repeat(33),
            "alice-1",
            "al ice",
            "ålice",
            "alice_1@",
            "@",
            "",
            "   ",
        ] {
            assert!(TelegramUsername::parse(invalid).is_err(), "{invalid:?}");
        }
        assert_eq!(TelegramUsername::for_storage(Some("")), Ok(None));
        assert_eq!(
            TelegramUsername::for_storage(Some(" @alice_1 ")),
            Ok(Some("alice_1".to_owned()))
        );
    }

    /// Reading the column is PHP's cast `get`: NULL and `''` are null, a valid value is `@handle`
    /// normalised. Deliberate deviation from quirk 23: PHP throws on an invalid stored value, so
    /// every page that serialises that user answers 500; here it serialises as PHP would a valid one
    /// (`@` and the value normalised the same way) and never fails; a value that normalises to
    /// nothing is null.
    #[laravel::test]
    async fn a_stored_value_serialises_like_phps_cast_and_an_invalid_one_never_fails(
        _app: Application,
    ) -> laravel::Result<()> {
        for (stored, json) in [
            ("", serde_json::Value::Null),
            (" @alice_123 ", json!("@alice_123")),
            ("bad!", json!("@bad!")),
            ("ab", json!("@ab")),
            ("@@", serde_json::Value::Null),
        ] {
            let user = user_with(Some(stored)).await?;
            assert_eq!(serialized(&user), json, "{stored:?}");
        }
        Ok(())
    }
}
