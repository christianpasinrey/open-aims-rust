//! "Sign in with GitHub", as `GithubOAuthController` (`tests/Feature/Auth/GithubOAuthTest.php`,
//! `tests/Feature/Settings/ProfileGithubLinkTest.php`) plus the checks of Phase 1, Task 1.3: a
//! per-attempt `state`, adoption only by a verified email, and the two-factor challenge.
//!
//! GitHub is never called: every request goes through the HTTP client's fake.

use std::collections::BTreeSet;

use app::models::User;
use laravel::crypt;
use laravel::db;
use laravel::http::client::{self, HttpFake};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const STATE: &str = "state-of-this-attempt-0123456789abcdef0";
const TOKEN: &str = "gho_token_that_must_never_leak";
const NOT_CONFIGURED: &str = "GitHub OAuth is not configured. Set GITHUB_CLIENT_ID and GITHUB_CLIENT_SECRET in .env.";
const ALREADY_LINKED: &str = "This GitHub account is already linked to another user.";
const UNUSABLE: &str =
    "Two-factor authentication for this account must be set up again. Please contact an administrator.";
const SECRET: &str = "JBSWY3DPEHPK3PXP";

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}")))
        .expect("the fixture is valid JSON")
}

/// An app whose GitHub OAuth App credentials are set.
fn configured() -> Application {
    app::testing::configure()
        .with_envs([
            ("GITHUB_CLIENT_ID", "fake-client-id"),
            ("GITHUB_CLIENT_SECRET", "fake-secret"),
            ("APP_URL", "https://aims.example.test"),
        ])
        .create()
}

/// GitHub's answers for one sign-in: the profile and the account's emails.
fn github(profile: Value, emails: Value) -> HttpFake {
    client::fake()
        .with("github.com/login/oauth/access_token", json!({ "access_token": TOKEN }))
        .with("api.github.com/user/emails", emails)
        .with("api.github.com/user", profile)
}

fn octocat() -> Value {
    json!({ "id": 583231, "login": "octocat", "name": "The Octocat", "avatar_url": "https://avatars.example.test/u/583231" })
}

fn verified_primary(email: &str) -> Value {
    json!([
        { "email": "noreply@example.test", "primary": false, "verified": true },
        { "email": email, "primary": true, "verified": true },
    ])
}

async fn linked_user(github_id: &str) -> laravel::Result<User> {
    create!(User::factory() { github_id: github_id.to_owned(), github_login: "octocat".to_owned() }).await
}

/// `GET /gh/callback` of an attempt started with `intent`, with the matching state.
async fn call_back(app: &Application, intent: &str) -> TestResponse {
    app.get(format!("/gh/callback?code=the-code&state={STATE}"))
        .with_session(json!({ "gh_intent": intent, "gh_state": STATE }))
        .await
}

/// A session whose password was confirmed just now.
fn confirmed() -> Value {
    json!({ "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } })
}

async fn reload(user: &User) -> laravel::Result<User> {
    User::find_or_fail(user.id).await
}

async fn users() -> laravel::Result<usize> {
    Ok(User::query().get().await?.len())
}

fn error_of(response: &TestResponse) -> String {
    response
        .session("errors.default.github.0")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("no `github` error in the session: {:?}", response.session("errors")))
        .to_owned()
}

// ---------------------------------------------------------------------------------------------
// GET /gh/redirect (GithubOAuthTest.php)

#[laravel::test]
async fn redirect_aborts_when_oauth_client_id_is_not_configured(app: Application) {
    let response = app.get("/gh/redirect?intent=login").await;

    response.assert_redirect_to("/login");
    assert_eq!(error_of(&response), NOT_CONFIGURED);
}

#[laravel::test(app = configured)]
async fn redirect_for_login_intent_sends_the_visitor_to_github(app: Application) {
    let reference = fixture("github-oauth-redirect.json");

    let response = app.get("/gh/redirect?intent=login").await;
    response.assert_status(reference["status"].as_u64().unwrap() as u16);
    let location = url::Url::parse(response.header("location").unwrap()).unwrap();
    let query: std::collections::BTreeMap<_, _> = location.query_pairs().into_owned().collect();

    assert_eq!(
        format!(
            "{}://{}{}",
            location.scheme(),
            location.host_str().unwrap(),
            location.path()
        ),
        reference["location"].as_str().unwrap()
    );
    let expected = reference["query"].as_object().unwrap();
    assert_eq!(
        query.keys().collect::<BTreeSet<_>>(),
        expected.keys().collect::<BTreeSet<_>>()
    );
    for key in ["client_id", "response_type"] {
        assert_eq!(query[key], expected[key].as_str().unwrap(), "{key}");
    }
    // Socialite's scope order, comma separated.
    assert_eq!(query["scope"], "user:email,read:user,read:org");
    // The callback is on APP_URL, never on the request's host.
    assert_eq!(query["redirect_uri"], "https://aims.example.test/gh/callback");
    assert_eq!(query["state"].len(), 40);
    response
        .assert_session_has("gh_intent", "login")
        .assert_session_has("gh_state", query["state"].as_str());
}

#[laravel::test(app = configured)]
async fn every_attempt_gets_a_new_state(app: Application) {
    let first = app.get("/gh/redirect").await;
    let second = app.get("/gh/redirect").await;

    assert_ne!(first.session("gh_state"), second.session("gh_state"));
}

#[laravel::test(app = configured)]
async fn redirect_ignores_the_request_host(app: Application) {
    let response = app
        .get("/gh/redirect")
        .header("host", "evil.example")
        .header("x-forwarded-host", "evil.example")
        .await;

    let location = response.header("location").unwrap();
    assert!(
        location.contains("redirect_uri=https%3A%2F%2Faims.example.test%2Fgh%2Fcallback"),
        "{location}"
    );
    assert!(!location.contains("evil.example"));
}

#[laravel::test(app = configured)]
async fn redirect_for_connect_intent_without_auth_bounces_to_login(app: Application) {
    app.get("/gh/redirect?intent=connect")
        .await
        .assert_redirect_to("/login")
        .assert_session_missing("gh_state");
}

#[laravel::test(app = configured)]
async fn redirect_for_connect_intent_with_auth_remembers_the_intent(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/gh/redirect?intent=connect")
        .acting_as(&user)
        .with_session(confirmed())
        .await
        .assert_redirect_contains("github.com/login/oauth/authorize")
        .assert_session_has("gh_intent", "connect");
    // Anything but `connect` is a login.
    app.get("/gh/redirect?intent=whatever")
        .await
        .assert_session_has("gh_intent", "login");

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// GET /gh/callback: errors and state

#[laravel::test(app = configured)]
async fn github_errors_go_back_to_login_with_the_login_page_props_of_php(app: Application) {
    let reference = fixture("inertia-login-github-error.json");
    let http = client::fake();

    let start = app.get("/gh/redirect?intent=login").await;
    let state = start.session("gh_state").and_then(Value::as_str).unwrap().to_owned();
    let response = app
        .get(format!(
            "/gh/callback?error=access_denied&error_description=User%20canceled.&state={state}"
        ))
        .with_cookies_from(&start)
        .await;
    response.assert_redirect_to("/login");

    let login = app.get("/login").with_cookies_from(&response).await;
    let page = login.assert_inertia();
    page.component(reference["component"].as_str().unwrap());
    page.equals("errors.github", "User canceled.");
    let mut expected = BTreeSet::new();
    key_paths(&reference["props"], "", &mut expected);
    let mut actual = BTreeSet::new();
    key_paths(&Value::Object(page.page().props.clone()), "", &mut actual);
    actual.retain(|path| path != "head" && !path.starts_with("head."));
    assert_eq!(actual, expected);
    http.assert_nothing_sent();
}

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

#[laravel::test(app = configured)]
async fn github_errors_for_connect_intent_go_back_to_the_profile(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = app
        .get(format!("/gh/callback?error=access_denied&state={STATE}"))
        .acting_as(&user)
        .with_session(json!({ "gh_intent": "connect", "gh_state": STATE, "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } }))
        .await;

    response.assert_redirect_to("/settings/profile");
    assert_eq!(error_of(&response), "access_denied");

    Ok(())
}

#[laravel::test(app = configured)]
async fn an_error_without_the_attempts_state_shows_no_text_of_the_query(app: Application) {
    let http = client::fake();

    let response = app
        .get("/gh/callback?error=access_denied&error_description=Call%20+34%20600%20now")
        .with_session(json!({ "gh_intent": "login", "gh_state": STATE }))
        .await;

    response.assert_redirect_to("/login");
    assert!(!error_of(&response).contains("Call"));
    http.assert_nothing_sent();
}

#[laravel::test(app = configured)]
async fn a_missing_or_wrong_state_ends_the_flow_before_github_is_called(app: Application) -> laravel::Result<()> {
    let http = github(octocat(), verified_primary("octo@example.test"));
    let user = linked_user("583231").await?;

    for query in [
        "code=the-code",
        "code=the-code&state=",
        "code=the-code&state=another",
        "state=x&code=",
    ] {
        let response = app
            .get(format!("/gh/callback?{query}"))
            .with_session(json!({ "gh_intent": "login", "gh_state": STATE }))
            .await;
        response.assert_redirect_to("/login").assert_guest();
        assert!(error_of(&response).starts_with("GitHub authentication failed."));
    }
    // No state was stored: nothing can match.
    let response = app.get(format!("/gh/callback?code=the-code&state={STATE}")).await;
    response.assert_redirect_to("/login").assert_guest();
    http.assert_nothing_sent();
    assert!(reload(&user).await?.github_id.is_some());

    Ok(())
}

#[laravel::test(app = configured)]
async fn a_state_is_single_use(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("octo@example.test"));
    linked_user("583231").await?;

    let first = call_back(&app, "login").await;
    first.assert_redirect_to("/issues").assert_authenticated();

    // The session after the first callback has no state left, so replaying the URL fails.
    let replay = app
        .get(format!("/gh/callback?code=the-code&state={STATE}"))
        .with_cookies_from(&first)
        .await;
    replay.assert_redirect_to("/login");
    assert!(error_of(&replay).starts_with("GitHub authentication failed."));

    Ok(())
}

#[laravel::test(app = configured)]
async fn the_state_of_one_session_is_useless_in_another(app: Application) -> laravel::Result<()> {
    let http = github(octocat(), verified_primary("octo@example.test"));
    linked_user("583231").await?;

    let victim = app.get("/gh/redirect").await;
    let attackers_state = "attackers-state-0123456789abcdefghijklm";
    app.get(format!("/gh/callback?code=the-code&state={attackers_state}"))
        .with_cookies_from(&victim)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test(app = configured)]
async fn github_failures_are_a_login_error_not_a_server_error(app: Application) -> laravel::Result<()> {
    linked_user("583231").await?;

    let _http = client::fake().with(
        "github.com/login/oauth/access_token",
        json!({ "error": "bad_verification_code" }),
    );
    let response = call_back(&app, "login").await;
    response.assert_redirect_to("/login").assert_guest();
    assert!(error_of(&response).starts_with("GitHub authentication failed."));
    drop(_http);

    let _http = client::fake().with("github.com/*", client::failed_connection());
    call_back(&app, "login")
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    drop(_http);

    let _http = client::fake()
        .with("github.com/login/oauth/access_token", json!({ "access_token": TOKEN }))
        .with("api.github.com/user", 500);
    // A failed connect goes back to the profile, as PHP's `redirectAfterFailure`.
    let user = User::factory().create().await?;
    app.get(format!("/gh/callback?code=the-code&state={STATE}"))
        .acting_as(&user)
        .with_session(json!({ "gh_intent": "connect", "gh_state": STATE, "auth": confirmed()["auth"].clone() }))
        .await
        .assert_redirect_to("/settings/profile")
        .assert_guest();

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Sign-in

#[laravel::test(app = configured)]
async fn a_linked_user_signs_in_and_goes_to_issues(app: Application) -> laravel::Result<()> {
    let http = github(octocat(), verified_primary("someone-else@example.test"));
    let user = linked_user("583231").await?;

    let response = call_back(&app, "login").await;

    response
        .assert_redirect_to("/issues")
        .assert_authenticated_as(&user)
        .assert_session_missing("gh_state")
        .assert_session_missing("gh_intent");
    // "Remember me" is always on, as PHP's `Auth::login($user, remember: true)`.
    response.assert_cookie_present("remember_web");
    response.assert_dont_see(TOKEN);
    http.assert_sent(|request| {
        request.url().contains("api.github.com/user") && request.has_header("authorization", &format!("Bearer {TOKEN}"))
    });
    http.assert_sent(|request| {
        request.url().ends_with("login/oauth/access_token") && request.data()["code"] == "the-code"
    });

    Ok(())
}

#[laravel::test(app = configured)]
async fn sign_in_honours_a_same_origin_intended_url_only(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("o@example.test"));
    linked_user("583231").await?;

    let response = app
        .get(format!("/gh/callback?code=c&state={STATE}"))
        .with_session(json!({
            "gh_intent": "login",
            "gh_state": STATE,
            "url": { "intended": "/issues/ENG-1" },
        }))
        .await;
    response.assert_redirect_to("/issues/ENG-1");

    let response = app
        .get(format!("/gh/callback?code=c&state={STATE}"))
        .with_session(json!({
            "gh_intent": "login",
            "gh_state": STATE,
            "url": { "intended": "https://evil.example/phish" },
        }))
        .await;
    response.assert_redirect_to("/issues");

    Ok(())
}

#[laravel::test(app = configured)]
async fn an_unknown_github_account_is_refused_and_no_user_is_created(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("nobody@example.test"));
    User::factory().create().await?;
    let before = users().await?;

    let response = call_back(&app, "login").await;

    response.assert_redirect_to("/login").assert_guest();
    assert_eq!(
        error_of(&response),
        "No account in this workspace matches GitHub user @octocat. Ask an admin to invite you first."
    );
    assert_eq!(users().await?, before);

    Ok(())
}

#[laravel::test(app = configured)]
async fn a_verified_primary_email_adopts_the_account_whatever_its_case(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("Ada.Example@Example.test"));
    let user = create!(User::factory() { email: "ada.example@example.test" }).await?;

    let response = call_back(&app, "login").await;

    response.assert_redirect_to("/issues").assert_authenticated_as(&user);
    let user = reload(&user).await?;
    assert_eq!(user.github_id.as_deref(), Some("583231"));
    assert_eq!(user.github_login.as_deref(), Some("octocat"));
    assert_eq!(
        user.github_avatar_url.as_deref(),
        Some("https://avatars.example.test/u/583231")
    );

    Ok(())
}

/// Anyone can put another person's address in their own profile, where it stays unverified.
#[laravel::test(app = configured)]
async fn an_account_with_an_unverified_email_is_not_adopted(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("ada.example@example.test"));
    let user = create!(User::factory() {
        email: "ada.example@example.test",
        email_verified_at: None,
    })
    .await?;

    let response = call_back(&app, "login").await;

    response.assert_redirect_to("/login").assert_guest();
    assert!(reload(&user).await?.github_id.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn an_email_github_has_not_verified_adopts_nothing(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "ada@example.test" }).await?;

    for emails in [
        json!([{ "email": "ada@example.test", "primary": true, "verified": false }]),
        json!([{ "email": "ada@example.test", "primary": false, "verified": true }]),
        json!([]),
    ] {
        let _http = github(octocat(), emails);
        let response = call_back(&app, "login").await;
        response.assert_redirect_to("/login").assert_guest();
        assert!(error_of(&response).starts_with("No account in this workspace matches GitHub user @octocat."));
    }
    // The profile's own (public, unverifiable) email is never used either.
    let _http = github(
        json!({ "id": 583231, "login": "octocat", "email": "ada@example.test", "avatar_url": null }),
        json!([]),
    );
    call_back(&app, "login")
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert!(reload(&user).await?.github_id.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn an_account_linked_to_another_github_user_is_not_taken_over_by_email(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("ada@example.test"));
    let user = create!(User::factory() {
        email: "ada@example.test",
        github_id: "111".to_owned(),
        github_login: "the-real-ada".to_owned(),
    })
    .await?;

    let response = call_back(&app, "login").await;

    response.assert_redirect_to("/login").assert_guest();
    let user = reload(&user).await?;
    assert_eq!(user.github_id.as_deref(), Some("111"));
    assert_eq!(user.github_login.as_deref(), Some("the-real-ada"));

    Ok(())
}

#[laravel::test(app = configured)]
async fn two_users_with_one_github_id_sign_nobody_in(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("o@example.test"));
    linked_user("583231").await?;
    linked_user("583231").await?;

    call_back(&app, "login")
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Two-factor

async fn two_factor_user(github_id: &str) -> laravel::Result<User> {
    let secret = crypt::encrypt_string(SECRET)?;
    let codes = crypt::encrypt_string(&serde_json::to_string(&["recovery01-abcdefghij"])?)?;
    let mut user = create!(User::factory() {
        github_id: github_id.to_owned(),
        two_factor_secret: secret,
        two_factor_recovery_codes: codes,
    })
    .await?;
    update!(user {
        two_factor_confirmed_at: laravel::now()
    })
    .await?;

    Ok(user)
}

#[laravel::test(app = configured)]
async fn github_sign_in_of_a_two_factor_account_waits_for_the_challenge(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("o@example.test"));
    let user = two_factor_user("583231").await?;

    let response = call_back(&app, "login").await;

    response
        .assert_redirect_to("/two-factor-challenge")
        .assert_guest()
        .assert_session_has("login.id", user.id)
        .assert_session_has("login.remember", true);

    // The challenge page is reachable with that pending login, and a code ends it.
    let page = app.get("/two-factor-challenge").with_cookies_from(&response).await;
    page.assert_ok();
    let code = app::actions::two_factor::code_at(SECRET, laravel::now().timestamp().as_second()).unwrap();
    app.post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .with_cookies_from(&response)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test(app = configured)]
async fn adoption_by_email_does_not_skip_the_challenge_either(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("two@example.test"));
    let user = two_factor_user("").await?;
    let mut user = user;
    update!(user {
        email: "two@example.test",
        github_id: None::<String>,
    })
    .await?;

    let pending = call_back(&app, "login").await;
    pending.assert_redirect_to("/two-factor-challenge").assert_guest();

    // Nothing is written before the second factor: an abandoned challenge leaves no link.
    assert!(reload(&user).await?.github_id.is_none());
    pending.assert_session_present("login.github");

    // Passing the challenge applies it.
    let code = app::actions::two_factor::code_at(SECRET, laravel::now().timestamp().as_second()).unwrap();
    app.post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .with_cookies_from(&pending)
        .form([("code", code.as_str())])
        .await
        .assert_authenticated_as(&user)
        .assert_session_missing("login.github");
    let user = reload(&user).await?;
    assert_eq!(user.github_id.as_deref(), Some("583231"));
    assert_eq!(user.github_login.as_deref(), Some("octocat"));

    Ok(())
}

#[laravel::test(app = configured)]
async fn an_unconfirmed_two_factor_setup_does_not_challenge(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("o@example.test"));
    let secret = crypt::encrypt_string(SECRET)?;
    create!(User::factory() { github_id: "583231".to_owned(), two_factor_secret: secret }).await?;

    call_back(&app, "login")
        .await
        .assert_redirect_to("/issues")
        .assert_authenticated();

    Ok(())
}

#[laravel::test(app = configured)]
async fn an_undecryptable_two_factor_secret_fails_closed(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("o@example.test"));
    let mut user = two_factor_user("583231").await?;
    update!(user {
        two_factor_secret: "eyJpdiI6IlBIUC13cml0dGVuIiwidmFsdWUiOiJ4IiwibWFjIjoieCJ9".to_owned()
    })
    .await?;

    let response = call_back(&app, "login").await;

    response
        .assert_redirect_to("/login")
        .assert_guest()
        .assert_session_missing("login.id");
    assert_eq!(error_of(&response), UNUSABLE);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Connect

#[laravel::test(app = configured)]
async fn connect_links_the_session_user(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), json!([]));
    let user = User::factory().create().await?;

    let response = app
        .get(format!("/gh/callback?code=the-code&state={STATE}"))
        .acting_as(&user)
        .with_session(json!({ "gh_intent": "connect", "gh_state": STATE, "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } }))
        .await;

    response
        .assert_redirect_to("/settings/profile")
        .assert_session_has("status", "github-linked");
    let user = reload(&user).await?;
    assert_eq!(user.github_id.as_deref(), Some("583231"));
    assert_eq!(user.github_login.as_deref(), Some("octocat"));
    assert_eq!(
        user.github_avatar_url.as_deref(),
        Some("https://avatars.example.test/u/583231")
    );

    Ok(())
}

#[laravel::test(app = configured)]
async fn connect_refuses_a_github_account_linked_to_another_user(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), json!([]));
    let owner = linked_user("583231").await?;
    let user = User::factory().create().await?;

    let response = app
        .get(format!("/gh/callback?code=the-code&state={STATE}"))
        .acting_as(&user)
        .with_session(json!({ "gh_intent": "connect", "gh_state": STATE, "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } }))
        .await;

    response.assert_redirect_to("/settings/profile");
    assert_eq!(error_of(&response), ALREADY_LINKED);
    assert!(reload(&user).await?.github_id.is_none());
    assert_eq!(reload(&owner).await?.github_id.as_deref(), Some("583231"));

    Ok(())
}

#[laravel::test(app = configured)]
async fn connect_again_to_the_same_account_is_fine(app: Application) -> laravel::Result<()> {
    let _http = github(
        json!({ "id": 583231, "login": "renamed", "avatar_url": null }),
        json!([]),
    );
    let user = linked_user("583231").await?;

    app.get(format!("/gh/callback?code=the-code&state={STATE}"))
        .acting_as(&user)
        .with_session(json!({ "gh_intent": "connect", "gh_state": STATE, "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } }))
        .await
        .assert_session_has("status", "github-linked");

    let user = reload(&user).await?;
    assert_eq!(user.github_login.as_deref(), Some("renamed"));
    assert!(user.github_avatar_url.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn a_connect_callback_without_a_session_goes_to_login(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), json!([]));
    let owner = User::factory().create().await?;

    call_back(&app, "connect")
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert!(reload(&owner).await?.github_id.is_none());

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// DELETE /gh/disconnect (ProfileGithubLinkTest.php)

#[laravel::test]
async fn disconnect_requires_authentication(app: Application) {
    app.delete("/gh/disconnect").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn disconnect_clears_the_github_columns_of_the_current_user(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() {
        github_id: "12345".to_owned(),
        github_login: "octocat".to_owned(),
        github_avatar_url: "https://example.com/x.png".to_owned(),
    })
    .await?;
    let other = linked_user("999").await?;

    app.delete("/gh/disconnect")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/profile")
        .assert_session_has("status", "github-unlinked");

    let user = reload(&user).await?;
    assert!(user.github_id.is_none() && user.github_login.is_none() && user.github_avatar_url.is_none());
    assert_eq!(reload(&other).await?.github_id.as_deref(), Some("999"));

    Ok(())
}

#[laravel::test]
async fn the_access_token_is_not_stored_anywhere(_app: Application) -> laravel::Result<()> {
    let columns = db::query!(
        "SELECT COLUMN_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'users' AND COLUMN_NAME LIKE '%token%'"
    )
    .select()
    .await?;
    let names: Vec<String> = columns
        .iter()
        .map(|row| row.try_get::<String>("COLUMN_NAME").unwrap())
        .collect();
    assert_eq!(names, ["remember_token"]);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Connecting adds a way to sign in: it needs a recent password confirmation (stricter than PHP)

#[laravel::test(app = configured)]
async fn starting_a_connect_asks_for_the_password_first_and_comes_back(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = app.get("/gh/redirect?intent=connect").acting_as(&user).await;
    response
        .assert_redirect_to("/user/confirm-password")
        .assert_session_missing("gh_state")
        .assert_session_missing("gh_intent");

    let confirm = app
        .post("/user/confirm-password")
        .acting_as(&user)
        .with_cookies_from(&response)
        .from("/user/confirm-password")
        .form([("password", "password")])
        .await;
    confirm.assert_redirect_contains("/gh/redirect?intent=connect");

    // The login intent never asks.
    app.get("/gh/redirect?intent=login")
        .await
        .assert_redirect_contains("github.com/login/oauth/authorize");

    Ok(())
}

#[laravel::test(app = configured)]
async fn a_connect_callback_without_a_recent_confirmation_links_nothing(app: Application) -> laravel::Result<()> {
    let http = github(octocat(), json!([]));
    let user = User::factory().create().await?;
    let stale = laravel::now().timestamp().as_second() - 4 * 3600;

    for session in [json!({}), json!({ "auth": { "password_confirmed_at": stale } })] {
        let mut values = json!({ "gh_intent": "connect", "gh_state": STATE });
        values
            .as_object_mut()
            .unwrap()
            .extend(session.as_object().unwrap().clone());
        let response = app
            .get(format!("/gh/callback?code=the-code&state={STATE}"))
            .acting_as(&user)
            .with_session(values)
            .await;

        response.assert_redirect_to("/settings/profile");
        assert_eq!(
            error_of(&response),
            "Confirm your password before connecting a GitHub account."
        );
        assert!(reload(&user).await?.github_id.is_none());
    }
    http.assert_nothing_sent();

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Fix round 1

async fn linkless_two_factor_user(email: &str, secret: &str) -> laravel::Result<User> {
    let mut user = two_factor_user("").await?;
    update!(user {
        email: email.to_owned(),
        github_id: None::<String>,
        two_factor_secret: secret.to_owned(),
    })
    .await?;

    Ok(user)
}

#[laravel::test(app = configured)]
async fn a_failed_challenge_after_adoption_links_nothing_and_the_pending_link_is_not_reusable(
    app: Application,
) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("two@example.test"));
    let user = linkless_two_factor_user("two@example.test", &crypt::encrypt_string(SECRET)?).await?;

    let pending = call_back(&app, "login").await;
    app.post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .with_cookies_from(&pending)
        .form([("code", "000000")])
        .await
        .assert_guest();
    assert!(reload(&user).await?.github_id.is_none());

    // Another user's password sign-in in that session never picks the pending link up.
    let other = User::factory().create().await?;
    app.post("/login")
        .from("/login")
        .with_cookies_from(&pending)
        .form([("email", other.email.as_str()), ("password", "password")])
        .await
        .assert_session_missing("login.github");
    assert!(reload(&other).await?.github_id.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn adoption_of_an_account_with_an_unusable_secret_links_nothing(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("two@example.test"));
    let user = linkless_two_factor_user("two@example.test", "eyJpdiI6IngiLCJ2YWx1ZSI6IngiLCJtYWMiOiJ4In0=").await?;

    let response = call_back(&app, "login").await;

    response.assert_redirect_to("/login").assert_guest();
    assert_eq!(error_of(&response), UNUSABLE);
    assert!(reload(&user).await?.github_id.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn a_collation_match_with_an_accent_does_not_adopt_an_account(app: Application) -> laravel::Result<()> {
    // `utf8mb4_unicode_ci` equates the two; only an email equal up to ASCII case adopts.
    let user = create!(User::factory() { email: "josé@x.test" }).await?;
    let _http = github(octocat(), verified_primary("jose@x.test"));

    let response = call_back(&app, "login").await;

    response.assert_redirect_to("/login").assert_guest();
    assert!(error_of(&response).starts_with("No account in this workspace"));
    assert!(reload(&user).await?.github_id.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn a_collation_match_with_a_sharp_s_does_not_adopt_an_account(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { email: "strasse@x.test" }).await?;
    let _http = github(octocat(), verified_primary("straße@x.test"));

    call_back(&app, "login")
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert!(reload(&user).await?.github_id.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn the_linked_account_wins_over_an_email_match(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("v@example.test"));
    let linked = linked_user("583231").await?;
    let by_email = create!(User::factory() { email: "v@example.test" }).await?;

    call_back(&app, "login")
        .await
        .assert_redirect_to("/issues")
        .assert_authenticated_as(&linked);

    let by_email = reload(&by_email).await?;
    assert!(by_email.github_id.is_none() && by_email.github_login.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn the_callback_ignores_an_intent_in_its_query(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), json!([]));
    let linked = linked_user("583231").await?;
    let victim = User::factory().create().await?;

    // The intent is the session's, never the query's: this is a login, not a connect for `victim`.
    app.get(format!("/gh/callback?code=c&state={STATE}&intent=connect"))
        .acting_as(&victim)
        .with_session(json!({ "gh_intent": "login", "gh_state": STATE }))
        .await
        .assert_redirect_to("/issues")
        .assert_authenticated_as(&linked);
    assert!(reload(&victim).await?.github_id.is_none());

    Ok(())
}

#[laravel::test(app = configured)]
async fn the_state_is_spent_on_every_path(app: Application) -> laravel::Result<()> {
    let session = json!({ "gh_intent": "login", "gh_state": STATE });

    let _http = github(octocat(), json!([]));
    for query in [
        format!("error=access_denied&state={STATE}"),
        format!("code=c&state={STATE}"),
        "code=c&state=wrong".to_owned(),
    ] {
        app.get(format!("/gh/callback?{query}"))
            .with_session(session.clone())
            .await
            .assert_session_missing("gh_state")
            .assert_session_missing("gh_intent");
    }
    drop(_http);

    let _http = client::fake().with("github.com/*", client::failed_connection());
    app.get(format!("/gh/callback?code=c&state={STATE}"))
        .with_session(session)
        .await
        .assert_session_missing("gh_state");

    Ok(())
}

#[laravel::test(app = configured)]
async fn connect_overwrites_a_different_link_of_the_same_user_behind_the_confirmation(
    app: Application,
) -> laravel::Result<()> {
    let _http = github(octocat(), json!([]));
    let user = linked_user("111").await?;

    app.get(format!("/gh/callback?code=c&state={STATE}"))
        .acting_as(&user)
        .with_session(json!({ "gh_intent": "connect", "gh_state": STATE, "auth": confirmed()["auth"].clone() }))
        .await
        .assert_session_has("status", "github-linked");
    assert_eq!(reload(&user).await?.github_id.as_deref(), Some("583231"));

    Ok(())
}

#[laravel::test(app = configured)]
async fn the_code_exchange_carries_the_credentials_and_asks_for_json(app: Application) -> laravel::Result<()> {
    let http = github(octocat(), json!([]));
    linked_user("583231").await?;

    call_back(&app, "login").await.assert_authenticated();

    http.assert_sent(|request| {
        request.url().ends_with("login/oauth/access_token")
            && request.data()["client_id"] == "fake-client-id"
            && request.data()["client_secret"] == "fake-secret"
            && request.data()["redirect_uri"] == "https://aims.example.test/gh/callback"
            && request.has_header("accept", "application/json")
    });

    Ok(())
}

fn with_relative_app_url() -> Application {
    app::testing::configure()
        .with_envs([
            ("GITHUB_CLIENT_ID", "fake-client-id"),
            ("GITHUB_CLIENT_SECRET", "fake-secret"),
            ("APP_URL", "/relative"),
        ])
        .create()
}

#[laravel::test(app = with_relative_app_url)]
async fn a_relative_app_url_is_not_sent_to_github(app: Application) {
    let http = client::fake();

    let response = app.get("/gh/redirect").await;
    response.assert_redirect_to("/login").assert_session_missing("gh_state");
    assert_eq!(error_of(&response), NOT_CONFIGURED);
    http.assert_nothing_sent();
}

#[laravel::test]
async fn the_link_writes_refuse_an_id_another_user_holds(_app: Application) -> laravel::Result<()> {
    use app::actions::github_link::{self, Link};

    let link = Link {
        id: "583231".to_owned(),
        login: Some("octocat".to_owned()),
        avatar: None,
    };
    let holder = linked_user("583231").await?;
    let free = User::factory().create().await?;
    let linked_elsewhere = linked_user("111").await?;

    assert!(!github_link::adopt(free.id, &link).await?);
    assert!(!github_link::connect(free.id, &link).await?);
    assert!(reload(&free).await?.github_id.is_none());
    // Adoption never replaces a link; connect does, but only for a free id.
    let other = Link {
        id: "222".to_owned(),
        ..link
    };
    assert!(!github_link::adopt(linked_elsewhere.id, &other).await?);
    assert_eq!(reload(&linked_elsewhere).await?.github_id.as_deref(), Some("111"));
    assert!(github_link::connect(linked_elsewhere.id, &other).await?);
    assert_eq!(reload(&linked_elsewhere).await?.github_id.as_deref(), Some("222"));
    assert_eq!(reload(&holder).await?.github_id.as_deref(), Some("583231"));

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// A new way to sign in ends the user's OAuth grants (`oauth::tokens::revoke_all_for_user`)

const GRANT_REDIRECT: &str = "https://client.example.test/callback";
const GRANT_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

struct Grant {
    client_id: String,
    access: String,
    refresh: String,
}

/// An OAuth client and an access + refresh token pair issued to `user`.
async fn issue_grant(app: &Application, user: &User) -> laravel::Result<Grant> {
    use app::oauth::models::Client;
    use app::oauth::tokens::{self, Approval};
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use sha2::{Digest, Sha256};

    let registered = app
        .post("/oauth/register")
        .json(json!({ "client_name": "Test Client", "redirect_uris": [GRANT_REDIRECT] }))
        .await;
    registered.assert_ok();
    let client_id = registered.json()["client_id"].as_str().unwrap().to_owned();
    let client = Client::find(client_id.clone()).await?.expect("the client");
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(GRANT_VERIFIER.as_bytes()));
    let code = tokens::create_code(Approval {
        client: &client,
        user_id: user.id,
        redirect_uri: GRANT_REDIRECT,
        code_challenge: &challenge,
    })
    .await?;

    let response = app
        .post("/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", GRANT_REDIRECT),
            ("client_id", client_id.as_str()),
            ("code_verifier", GRANT_VERIFIER),
        ])
        .await;
    response.assert_ok();
    let body = response.json();

    Ok(Grant {
        client_id,
        access: body["access_token"].as_str().unwrap().to_owned(),
        refresh: body["refresh_token"].as_str().unwrap().to_owned(),
    })
}

async fn mcp_status(app: &Application, access: &str) -> u16 {
    app.post("/mcp")
        .token(access)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(PING)
        .await
        .status()
        .as_u16()
}

async fn refresh_status(app: &Application, grant: &Grant) -> u16 {
    app.post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("refresh_token", grant.refresh.as_str()),
            ("client_id", grant.client_id.as_str()),
        ])
        .await
        .status()
        .as_u16()
}

async fn assert_alive(app: &Application, grant: &Grant) {
    assert_eq!(mcp_status(app, &grant.access).await, 200, "the access token works");
}

async fn assert_ended(app: &Application, grant: &Grant) {
    assert_eq!(mcp_status(app, &grant.access).await, 401, "the access token is refused");
    assert_eq!(refresh_status(app, grant).await, 400, "the refresh token is refused");
}

#[laravel::test(app = configured)]
async fn connecting_github_ends_the_users_oauth_grants(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), json!([]));
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let grant = issue_grant(&app, &user).await?;
    let others = issue_grant(&app, &other).await?;
    assert_alive(&app, &grant).await;

    app.get(format!("/gh/callback?code=c&state={STATE}"))
        .acting_as(&user)
        .with_session(json!({ "gh_intent": "connect", "gh_state": STATE, "auth": confirmed()["auth"].clone() }))
        .await
        .assert_session_has("status", "github-linked");

    assert_ended(&app, &grant).await;
    assert_alive(&app, &others).await;

    Ok(())
}

#[laravel::test(app = configured)]
async fn a_refused_connect_leaves_the_grants_alone(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), json!([]));
    linked_user("583231").await?;
    let user = User::factory().create().await?;
    let grant = issue_grant(&app, &user).await?;

    app.get(format!("/gh/callback?code=c&state={STATE}"))
        .acting_as(&user)
        .with_session(json!({ "gh_intent": "connect", "gh_state": STATE, "auth": confirmed()["auth"].clone() }))
        .await
        .assert_redirect_to("/settings/profile");

    assert_alive(&app, &grant).await;

    Ok(())
}

#[laravel::test(app = configured)]
async fn disconnecting_github_ends_the_users_oauth_grants(app: Application) -> laravel::Result<()> {
    let user = linked_user("583231").await?;
    let grant = issue_grant(&app, &user).await?;
    assert_alive(&app, &grant).await;

    app.delete("/gh/disconnect")
        .acting_as(&user)
        .await
        .assert_session_has("status", "github-unlinked");

    assert_ended(&app, &grant).await;

    Ok(())
}

#[laravel::test(app = configured)]
async fn adopting_an_account_by_email_ends_its_oauth_grants(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("ada@example.test"));
    let user = create!(User::factory() { email: "ada@example.test" }).await?;
    let grant = issue_grant(&app, &user).await?;

    call_back(&app, "login").await.assert_authenticated_as(&user);

    assert_ended(&app, &grant).await;

    Ok(())
}

#[laravel::test(app = configured)]
async fn the_adoption_applied_after_the_challenge_ends_the_grants_then(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), verified_primary("two@example.test"));
    let user = linkless_two_factor_user("two@example.test", &crypt::encrypt_string(SECRET)?).await?;
    let grant = issue_grant(&app, &user).await?;

    let pending = call_back(&app, "login").await;
    pending.assert_redirect_to("/two-factor-challenge");
    // Nothing changed yet: the grants stand until the link is written.
    assert_alive(&app, &grant).await;

    let code = app::actions::two_factor::code_at(SECRET, laravel::now().timestamp().as_second()).unwrap();
    app.post("/two-factor-challenge")
        .from("/two-factor-challenge")
        .with_cookies_from(&pending)
        .form([("code", code.as_str())])
        .await
        .assert_authenticated_as(&user);

    assert_ended(&app, &grant).await;

    Ok(())
}

#[laravel::test(app = configured)]
async fn signing_in_with_a_linked_account_keeps_the_grants(app: Application) -> laravel::Result<()> {
    let _http = github(octocat(), json!([]));
    let user = linked_user("583231").await?;
    let grant = issue_grant(&app, &user).await?;

    call_back(&app, "login").await.assert_authenticated_as(&user);

    assert_alive(&app, &grant).await;

    Ok(())
}

#[laravel::test(app = configured)]
async fn the_github_routes_are_not_behind_the_per_address_limit(app: Application) {
    let _http = client::fake();
    for _ in 0..30 {
        app.get("/gh/redirect")
            .with_ip([203, 0, 113, 77])
            .await
            .assert_redirect();
        app.get("/gh/callback?code=c&state=x")
            .with_ip([203, 0, 113, 77])
            .await
            .assert_redirect_to("/login");
    }
}

// ---------------------------------------------------------------------------------------------
// Phase 5, Task 5.0: the GitHub App and Telegram sections of `config/services`.

/// An app with every GitHub App and Telegram variable set to a recognisable fake.
fn github_app_and_telegram_configured() -> Application {
    app::testing::configure()
        .with_envs([
            ("GITHUB_APP_ID", "123456"),
            ("GITHUB_APP_NAME", "aims-test-app"),
            ("GITHUB_APP_CLIENT_ID", "Iv1.fakeclientid"),
            ("GITHUB_APP_CLIENT_SECRET", "fake-app-client-secret-value"),
            ("GITHUB_APP_WEBHOOK_SECRET", "fake-webhook-secret-value"),
            (
                "GITHUB_APP_PRIVATE_KEY",
                "-----BEGIN RSA PRIVATE KEY-----\\nfake-key-body\\n-----END RSA PRIVATE KEY-----",
            ),
            ("GITHUB_APP_PRIVATE_KEY_PATH", "storage/keys/other.pem"),
            (
                "GITHUB_APP_INSTALL_URL",
                "https://github.com/apps/aims-test-app/installations/new",
            ),
            ("TELEGRAM_BOT_TOKEN", "123456:fake-telegram-token-value"),
            ("TELEGRAM_BATCH_WINDOW", "30"),
            ("TELEGRAM_BATCH_MAX_WAIT", "120"),
        ])
        .create()
}

/// PHP's `config/services.php` defaults: the key path under `storage/keys`, a 60 s window and a
/// 300 s maximum wait. The variables PHP leaves blank by default are blank here.
#[laravel::test(app = configured)]
async fn the_github_app_and_telegram_sections_default_like_php(app: Application) {
    use app::config::services::{GithubApp, Telegram};

    let github = app.config().section::<GithubApp>();
    assert_eq!(github.private_key_path, "storage/keys/github-app.pem");
    assert_eq!(github.app_id, None);
    assert_eq!(github.webhook_secret, None);
    assert_eq!(github.install_url, None);

    let telegram = app.config().section::<Telegram>();
    assert_eq!(telegram.token, None);
    assert_eq!(telegram.batch_window, 60);
    assert_eq!(telegram.batch_max_wait, 300);
}

#[laravel::test(app = github_app_and_telegram_configured)]
async fn the_github_app_and_telegram_sections_read_their_variables(app: Application) {
    use app::config::services::{GithubApp, Telegram};

    let github = app.config().section::<GithubApp>();
    assert_eq!(github.app_id.as_deref(), Some("123456"));
    assert_eq!(github.app_name.as_deref(), Some("aims-test-app"));
    assert_eq!(github.client_id.as_deref(), Some("Iv1.fakeclientid"));
    assert_eq!(github.private_key_path, "storage/keys/other.pem");
    assert_eq!(
        github.install_url.as_deref(),
        Some("https://github.com/apps/aims-test-app/installations/new")
    );
    let telegram = app.config().section::<Telegram>();
    assert_eq!(telegram.batch_window, 30);
    assert_eq!(telegram.batch_max_wait, 120);
}

/// No secret reaches `Debug` output (a log line, a panic message): the webhook secret, the private
/// key, the App's client secret and the bot token (which Telegram puts in the URL) print as
/// redacted, while the names that are not secret stay readable.
#[laravel::test(app = github_app_and_telegram_configured)]
async fn the_github_app_and_telegram_secrets_never_print(app: Application) {
    use app::config::services::{GithubApp, Telegram};

    let github = format!("{:?}", app.config().section::<GithubApp>());
    let telegram = format!("{:?}", app.config().section::<Telegram>());
    for secret in [
        "fake-app-client-secret-value",
        "fake-webhook-secret-value",
        "fake-key-body",
        "fake-telegram-token-value",
        "123456:",
    ] {
        assert!(!github.contains(secret), "{github}");
        assert!(!telegram.contains(secret), "{telegram}");
    }
    assert!(github.contains("aims-test-app"), "{github}");
    assert!(github.contains("[redacted]"), "{github}");
    assert!(telegram.contains("[redacted]"), "{telegram}");
    assert!(telegram.contains("batch_window: 30"), "{telegram}");
}
