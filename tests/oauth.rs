use std::collections::{BTreeSet, HashMap};

use app::models::User;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::db::{self, AssertSqlSafe};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

const REDIRECT: &str = "https://client.example.test/callback";
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const STATE: &str = "af0ifjsldkj";
const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn keys(value: &Value) -> BTreeSet<String> {
    value.as_object().expect("an object").keys().cloned().collect()
}

async fn register(app: &Application, redirect_uris: &[&str]) -> String {
    let response = app
        .post("/oauth/register")
        .json(json!({ "client_name": "Test Client", "redirect_uris": redirect_uris }))
        .await;
    response.assert_ok();

    response.json()["client_id"].as_str().expect("a client_id").to_owned()
}

async fn log_in(app: &Application, user: &User) -> TestResponse {
    let response = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    response.assert_redirect();

    response
}

fn authorize_query(client_id: &str, redirect_uri: &str) -> Vec<(&'static str, String)> {
    vec![
        ("response_type", "code".to_owned()),
        ("client_id", client_id.to_owned()),
        ("redirect_uri", redirect_uri.to_owned()),
        ("code_challenge", challenge(VERIFIER)),
        ("code_challenge_method", "S256".to_owned()),
        ("scope", "mcp:use".to_owned()),
        ("state", STATE.to_owned()),
    ]
}

fn authorize_url(query: &[(&str, String)]) -> String {
    format!(
        "/oauth/authorize?{}",
        serde_urlencoded::to_string(query).expect("an encodable query")
    )
}

fn without(query: &[(&'static str, String)], name: &str) -> Vec<(&'static str, String)> {
    query.iter().filter(|(key, _)| *key != name).cloned().collect()
}

fn with(query: &[(&'static str, String)], name: &'static str, value: &str) -> Vec<(&'static str, String)> {
    let mut query = without(query, name);
    query.push((name, value.to_owned()));
    query
}

async fn consent_page(app: &Application, session: &TestResponse, query: &[(&str, String)]) -> TestResponse {
    app.get(authorize_url(query)).with_cookies_from(session).await
}

async fn decide(app: &Application, page: &TestResponse, decision: &str) -> TestResponse {
    let auth_token = page
        .assert_inertia()
        .prop("auth_token")
        .and_then(Value::as_str)
        .expect("the consent page carries an auth_token")
        .to_owned();

    app.post("/oauth/authorize")
        .with_cookies_from(page)
        .form([("decision", decision), ("auth_token", auth_token.as_str())])
        .await
}

/// The redirect's target and its query parameters.
fn redirect_params(response: &TestResponse) -> (String, HashMap<String, String>) {
    response.assert_redirect();
    let location = response.header("location").expect("a location header");
    let url = Url::parse(location).unwrap_or_else(|error| panic!("{location}: {error}"));
    let params = url.query_pairs().into_owned().collect();
    let mut target = url.clone();
    target.set_query(None);

    (target.to_string(), params)
}

/// Logs `user` in, approves `client_id`'s request and returns the authorization code.
async fn authorization_code(app: &Application, user: &User, client_id: &str, redirect_uri: &str) -> String {
    let session = log_in(app, user).await;
    let page = consent_page(app, &session, &authorize_query(client_id, redirect_uri)).await;
    page.assert_ok();
    let (_, params) = redirect_params(&decide(app, &page, "approve").await);

    params.get("code").expect("a code").clone()
}

async fn exchange(app: &Application, client_id: &str, code: &str, redirect_uri: &str, verifier: &str) -> TestResponse {
    app.post("/oauth/token")
        .header("user-agent", "OAuthTest/1.0")
        .form([
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", client_id),
            ("code_verifier", verifier),
        ])
        .await
}

async fn refresh(app: &Application, client_id: &str, refresh_token: &str) -> TestResponse {
    app.post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
        ])
        .await
}

struct Tokens {
    access: String,
    refresh: String,
}

fn tokens(response: &TestResponse) -> Tokens {
    response.assert_ok();
    let body = response.json();

    Tokens {
        access: body["access_token"].as_str().expect("an access_token").to_owned(),
        refresh: body["refresh_token"].as_str().expect("a refresh_token").to_owned(),
    }
}

async fn issue(app: &Application, user: &User, client_id: &str) -> Tokens {
    let code = authorization_code(app, user, client_id, REDIRECT).await;
    tokens(&exchange(app, client_id, &code, REDIRECT, VERIFIER).await)
}

async fn mcp_ping(app: &Application, access_token: &str) -> TestResponse {
    app.post("/mcp")
        .token(access_token)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(PING)
        .await
}

async fn mcp_ping_without_token(app: &Application) -> TestResponse {
    app.post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(PING)
        .await
}

fn resource_metadata_url() -> String {
    format!(
        "{}/.well-known/oauth-protected-resource",
        laravel::config().app.url.trim_end_matches('/')
    )
}

fn assert_oauth_error(response: &TestResponse, status: u16, error: &str) {
    response
        .assert_status(status)
        .assert_header_contains("cache-control", "no-store")
        .assert_json_path("error", error);
}

fn assert_no_redirect(response: &TestResponse) {
    response.assert_status(400).assert_header_missing("location");
}

#[laravel::test]
async fn metadata_matches_the_php_fixture_fields(app: Application) {
    let php = fixture("oauth-metadata.json");
    let base = laravel::config().app.url.trim_end_matches('/').to_owned();
    let php_url = |value: &Value| value.as_str().unwrap().replace("http://<host>", &base);

    let resource = app.get("/.well-known/oauth-protected-resource").await;
    resource.assert_ok();
    let resource = resource.json();
    let expected = &php["protected_resource"];
    assert_eq!(keys(&resource), keys(expected));
    assert_eq!(resource["resource"], php_url(&expected["resource"]));
    assert_eq!(
        resource["authorization_servers"],
        json!([php_url(&expected["authorization_servers"][0])])
    );
    assert_eq!(resource["scopes_supported"], expected["scopes_supported"]);

    let server = app.get("/.well-known/oauth-authorization-server").await;
    server.assert_ok();
    let server = server.json();
    let expected = &php["authorization_server"];
    let mut expected_keys = keys(expected);
    expected_keys.insert("revocation_endpoint".to_owned());
    expected_keys.insert("authorization_response_iss_parameter_supported".to_owned());
    assert_eq!(keys(&server), expected_keys);
    for url in [
        "issuer",
        "authorization_endpoint",
        "token_endpoint",
        "registration_endpoint",
    ] {
        assert_eq!(server[url], php_url(&expected[url]), "{url}");
    }
    for invariant in [
        "response_types_supported",
        "code_challenge_methods_supported",
        "scopes_supported",
        "grant_types_supported",
    ] {
        assert_eq!(server[invariant], expected[invariant], "{invariant}");
    }
    assert_eq!(server["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(server["revocation_endpoint"], format!("{base}/oauth/revoke"));
    assert_eq!(server["authorization_response_iss_parameter_supported"], json!(true));
}

#[laravel::test]
async fn register_creates_a_public_client(app: Application) -> laravel::Result<()> {
    let php = fixture("oauth-metadata.json");

    let response = app.post("/oauth/register").json(&php["register_request"]).await;

    response.assert_ok();
    let body = response.json();
    let expected = &php["register_response"];
    assert_eq!(keys(&body), keys(expected));
    for (key, value) in expected.as_object().unwrap() {
        if key != "client_id" {
            assert_eq!(&body[key], value, "{key}");
        }
    }
    let client_id = body["client_id"].as_str().unwrap();
    app.assert_database_has("oauth_clients", json!({ "id": client_id, "name": "Fixture Client" }))
        .await;

    // PHP ignores a requested confidential method and registers a public client; so does this.
    let confidential = app
        .post("/oauth/register")
        .json(json!({
            "client_name": "Wants a secret",
            "redirect_uris": [REDIRECT],
            "token_endpoint_auth_method": "client_secret_basic",
        }))
        .await;
    confidential.assert_ok().assert_json_missing_path("client_secret");
    assert_eq!(confidential.json()["token_endpoint_auth_method"], "none");

    // PHP accepts `name` when `client_name` is absent.
    app.post("/oauth/register")
        .json(json!({ "name": "Named", "redirect_uris": [REDIRECT] }))
        .await
        .assert_ok();
    app.post("/oauth/register")
        .json(json!({ "redirect_uris": [REDIRECT] }))
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_client_metadata");

    Ok(())
}

#[laravel::test]
async fn register_rejects_non_https_non_loopback_redirect(app: Application) {
    for accepted in [
        "https://client.example.test/callback",
        "http://localhost/callback",
        "http://localhost:3000/callback",
        "http://127.0.0.1:33418/callback",
        "http://[::1]:8080/callback",
    ] {
        app.post("/oauth/register")
            .json(json!({ "client_name": "Loopback", "redirect_uris": [accepted] }))
            .await
            .assert_ok();
    }

    // From another address, so the registration rate limit stays out of the way.
    for rejected in [
        "http://client.example.test/callback",
        "http://localhost.evil.test/callback",
        "http://127.0.0.2/callback",
        "https://client.example.test/callback#fragment",
        "javascript:alert(1)",
        "data:text/html,hi",
        "not a url",
        "",
    ] {
        let response = app
            .post("/oauth/register")
            .with_ip([198, 51, 100, 7])
            .json(json!({ "client_name": "Bad", "redirect_uris": [REDIRECT, rejected] }))
            .await;
        response
            .assert_status(400)
            .assert_json_path("error", "invalid_redirect_uri");
    }

    app.post("/oauth/register")
        .with_ip([198, 51, 100, 8])
        .json(json!({ "client_name": "None", "redirect_uris": [] }))
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_redirect_uri");
}

#[laravel::test]
async fn register_accepts_custom_schemes_and_rejects_unknown_ones(app: Application) {
    for accepted in [
        "claude://claude.ai/oauth/callback",
        "cursor://anysphere.cursor-mcp/oauth/callback",
        "vscode://vscode.github-authentication/did-authenticate",
        "mcp://client/callback",
    ] {
        app.post("/oauth/register")
            .json(json!({ "client_name": "Native", "redirect_uris": [accepted] }))
            .await
            .assert_ok();
    }

    for rejected in [
        "myapp://client/callback",
        "file:///etc/passwd",
        "cursor:no-host",
        "cursor:///no-host",
    ] {
        app.post("/oauth/register")
            .json(json!({ "client_name": "Native", "redirect_uris": [rejected] }))
            .await
            .assert_status(400)
            .assert_json_path("error", "invalid_redirect_uri");
    }
}

#[laravel::test]
async fn register_is_rate_limited(app: Application) {
    for _ in 0..10 {
        app.post("/oauth/register")
            .with_ip([203, 0, 113, 9])
            .json(json!({ "client_name": "Burst", "redirect_uris": [REDIRECT] }))
            .await
            .assert_ok();
    }

    app.post("/oauth/register")
        .with_ip([203, 0, 113, 9])
        .json(json!({ "client_name": "Burst", "redirect_uris": [REDIRECT] }))
        .await
        .assert_too_many_requests();
    app.post("/oauth/register")
        .with_ip([203, 0, 113, 10])
        .json(json!({ "client_name": "Other", "redirect_uris": [REDIRECT] }))
        .await
        .assert_ok();
}

#[laravel::test]
async fn authorize_without_session_redirects_to_login_and_back(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let url = authorize_url(&authorize_query(&client_id, REDIRECT));

    let guest = app.get(&url).await;
    guest.assert_redirect_to("/login");

    let login = app
        .post("/login")
        .with_cookies_from(&guest)
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    login.assert_redirect_to(&url);

    app.get(&url)
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_inertia()
        .component("oauth/Authorize");

    Ok(())
}

#[laravel::test]
async fn authorize_ignores_absolute_intended_url(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for hostile in [
        "https://evil.example.test/steal",
        "//evil.example.test/steal",
        "/\\evil.example.test/steal",
        "javascript:alert(1)",
    ] {
        app.post("/login")
            .with_session(json!({ "url": { "intended": hostile } }))
            .form([("email", user.email.as_str()), ("password", "password")])
            .await
            .assert_redirect_to("/dashboard");
    }

    app.post("/login")
        .with_session(json!({ "url": { "intended": "/oauth/authorize?client_id=x&state=y" } }))
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_to("/oauth/authorize?client_id=x&state=y");

    Ok(())
}

#[laravel::test]
async fn authorize_rejects_unknown_client_and_mismatched_redirect(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let session = log_in(&app, &user).await;
    let query = authorize_query(&client_id, REDIRECT);

    for bad in [
        with(&query, "client_id", "00000000-0000-4000-8000-000000000000"),
        with(&query, "redirect_uri", "https://attacker.example.test/callback"),
        without(&query, "client_id"),
        without(&query, "redirect_uri"),
        // An invalid request on top of a bad redirect_uri still never goes to that URI.
        with(
            &with(&query, "redirect_uri", "https://attacker.example.test/callback"),
            "response_type",
            "token",
        ),
    ] {
        assert_no_redirect(&consent_page(&app, &session, &bad).await);
    }

    Ok(())
}

#[laravel::test]
async fn authorize_requires_code_challenge_s256(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let session = log_in(&app, &user).await;
    let query = authorize_query(&client_id, REDIRECT);

    for (bad, error) in [
        (without(&query, "code_challenge"), "invalid_request"),
        (with(&query, "code_challenge_method", "plain"), "invalid_request"),
        (without(&query, "code_challenge_method"), "invalid_request"),
        (with(&query, "response_type", "token"), "unsupported_response_type"),
        (with(&query, "scope", "admin"), "invalid_scope"),
    ] {
        let (target, params) = redirect_params(&consent_page(&app, &session, &bad).await);
        assert_eq!(target, REDIRECT);
        assert_eq!(params.get("error").map(String::as_str), Some(error));
        assert_eq!(params.get("state").map(String::as_str), Some(STATE));
        assert!(!params.contains_key("code"));
    }

    // Without a scope the default `mcp` applies, and `mcp` itself is accepted.
    consent_page(&app, &session, &without(&query, "scope"))
        .await
        .assert_ok()
        .assert_inertia()
        .equals("scope", "mcp");
    consent_page(&app, &session, &with(&query, "scope", "mcp"))
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn denying_consent_redirects_with_access_denied(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let session = log_in(&app, &user).await;
    let page = consent_page(&app, &session, &authorize_query(&client_id, REDIRECT)).await;

    page.assert_ok()
        .assert_header("x-frame-options", "SAMEORIGIN")
        .assert_inertia()
        .component("oauth/Authorize")
        .equals("client.name", "Test Client")
        .equals("redirect_uri", REDIRECT)
        .equals("scope", "mcp")
        .missing("code_challenge")
        .missing("state");

    let (target, params) = redirect_params(&decide(&app, &page, "deny").await);
    assert_eq!(target, REDIRECT);
    assert_eq!(params.get("error").map(String::as_str), Some("access_denied"));
    assert_eq!(params.get("state").map(String::as_str), Some(STATE));
    assert!(!params.contains_key("code"));
    app.assert_database_count("oauth_auth_codes", 0).await;

    // The pending request is spent: approving it afterwards goes nowhere.
    let replay = decide(&app, &page, "approve").await;
    assert_no_redirect(&replay);

    // A forged auth_token is refused without redirecting.
    let page = consent_page(&app, &session, &authorize_query(&client_id, REDIRECT)).await;
    let forged = app
        .post("/oauth/authorize")
        .with_cookies_from(&page)
        .form([("decision", "approve"), ("auth_token", "forged")])
        .await;
    assert_no_redirect(&forged);
    app.assert_database_count("oauth_auth_codes", 0).await;

    Ok(())
}

#[laravel::test]
async fn full_code_flow_issues_tokens(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let session = log_in(&app, &user).await;
    let page = consent_page(&app, &session, &authorize_query(&client_id, REDIRECT)).await;
    page.assert_ok();

    let (target, params) = redirect_params(&decide(&app, &page, "approve").await);
    assert_eq!(target, REDIRECT);
    assert_eq!(params.get("state").map(String::as_str), Some(STATE));
    assert_eq!(
        params.get("iss").map(String::as_str),
        Some(laravel::config().app.url.trim_end_matches('/'))
    );
    let code = params.get("code").expect("a code");

    let response = exchange(&app, &client_id, code, REDIRECT, VERIFIER).await;
    response
        .assert_ok()
        .assert_header_contains("cache-control", "no-store")
        .assert_header("pragma", "no-cache")
        .assert_json_path("token_type", "Bearer")
        .assert_json_path("expires_in", 3600);
    let issued = tokens(&response);
    assert_ne!(issued.access, issued.refresh);
    assert_eq!(
        URL_SAFE_NO_PAD.decode(&issued.access).map(|bytes| bytes.len()).ok(),
        Some(32)
    );

    mcp_ping(&app, &issued.access)
        .await
        .assert_ok()
        .assert_json(json!({ "jsonrpc": "2.0", "id": 1, "result": {} }));

    app.assert_database_has(
        "oauth_access_tokens",
        json!({
            "client_id": client_id,
            "user_id": user.id,
            "scope": "mcp",
            "user_agent": "OAuthTest/1.0",
            "ip": "127.0.0.1",
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn code_cannot_be_used_twice(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let code = authorization_code(&app, &user, &client_id, REDIRECT).await;

    let first = tokens(&exchange(&app, &client_id, &code, REDIRECT, VERIFIER).await);
    mcp_ping(&app, &first.access).await.assert_ok();

    let second = exchange(&app, &client_id, &code, REDIRECT, VERIFIER).await;
    assert_oauth_error(&second, 400, "invalid_grant");

    mcp_ping(&app, &first.access).await.assert_status(401);
    assert_oauth_error(&refresh(&app, &client_id, &first.refresh).await, 400, "invalid_grant");

    Ok(())
}

#[laravel::test]
async fn wrong_code_verifier_is_rejected(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let other_client = register(&app, &[REDIRECT]).await;
    let code = authorization_code(&app, &user, &client_id, REDIRECT).await;

    let wrong = "a-different-verifier-that-is-long-enough-to-be-valid-0123456789";
    assert_oauth_error(
        &exchange(&app, &client_id, &code, REDIRECT, wrong).await,
        400,
        "invalid_grant",
    );
    assert_oauth_error(
        &exchange(&app, &client_id, &code, REDIRECT, "").await,
        400,
        "invalid_grant",
    );
    assert_oauth_error(
        &exchange(&app, &other_client, &code, REDIRECT, VERIFIER).await,
        400,
        "invalid_grant",
    );
    assert_oauth_error(
        &exchange(&app, &client_id, &code, "https://client.example.test/other", VERIFIER).await,
        400,
        "invalid_grant",
    );
    app.assert_database_count("oauth_access_tokens", 0).await;

    // A failed check does not spend the code: the legitimate client can still redeem it.
    exchange(&app, &client_id, &code, REDIRECT, VERIFIER).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn expired_code_is_rejected(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let code = authorization_code(&app, &user, &client_id, REDIRECT).await;

    app.travel(11.minutes());

    assert_oauth_error(
        &exchange(&app, &client_id, &code, REDIRECT, VERIFIER).await,
        400,
        "invalid_grant",
    );

    Ok(())
}

#[laravel::test]
async fn refresh_rotates_and_old_refresh_is_dead(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let other_client = register(&app, &[REDIRECT]).await;
    let first = issue(&app, &user, &client_id).await;

    assert_oauth_error(
        &refresh(&app, &other_client, &first.refresh).await,
        400,
        "invalid_grant",
    );

    let response = refresh(&app, &client_id, &first.refresh).await;
    response
        .assert_header_contains("cache-control", "no-store")
        .assert_json_path("expires_in", 3600);
    let second = tokens(&response);
    assert_ne!(second.access, first.access);
    assert_ne!(second.refresh, first.refresh);
    mcp_ping(&app, &first.access).await.assert_status(401);
    mcp_ping(&app, &second.access).await.assert_ok();

    // Reusing the rotated refresh token is treated as theft: the whole family dies.
    assert_oauth_error(&refresh(&app, &client_id, &first.refresh).await, 400, "invalid_grant");
    mcp_ping(&app, &second.access).await.assert_status(401);
    assert_oauth_error(&refresh(&app, &client_id, &second.refresh).await, 400, "invalid_grant");

    // Refresh tokens last 30 days.
    let third = issue(&app, &user, &client_id).await;
    app.travel(29.days());
    let fourth = tokens(&refresh(&app, &client_id, &third.refresh).await);
    app.travel(31.days());
    assert_oauth_error(&refresh(&app, &client_id, &fourth.refresh).await, 400, "invalid_grant");

    Ok(())
}

#[laravel::test]
async fn refresh_reuse_revokes_the_family(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let family = issue(&app, &user, &client_id).await;
    let unrelated = issue(&app, &user, &client_id).await;

    let second = tokens(&refresh(&app, &client_id, &family.refresh).await);
    let third = tokens(&refresh(&app, &client_id, &second.refresh).await);
    mcp_ping(&app, &third.access).await.assert_ok();

    assert_oauth_error(&refresh(&app, &client_id, &family.refresh).await, 400, "invalid_grant");

    mcp_ping(&app, &third.access).await.assert_status(401);
    assert_oauth_error(&refresh(&app, &client_id, &third.refresh).await, 400, "invalid_grant");
    mcp_ping(&app, &unrelated.access).await.assert_ok();
    tokens(&refresh(&app, &client_id, &unrelated.refresh).await);

    Ok(())
}

#[laravel::test]
async fn expired_access_token_gets_401_with_www_authenticate(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let issued = issue(&app, &user, &client_id).await;

    app.travel(61.minutes());

    let response = mcp_ping(&app, &issued.access).await;
    response
        .assert_status(401)
        .assert_header("content-type", "application/json")
        .assert_header(
            "www-authenticate",
            &format!(
                r#"Bearer resource_metadata="{}", error="invalid_token""#,
                resource_metadata_url()
            ),
        );
    assert_eq!(response.json(), json!({ "message": "Unauthenticated." }));

    let renewed = tokens(&refresh(&app, &client_id, &issued.refresh).await);
    mcp_ping(&app, &renewed.access).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn revoked_token_gets_401(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let first = issue(&app, &user, &client_id).await;

    app.post("/oauth/revoke")
        .form([
            ("token", first.access.as_str()),
            ("token_type_hint", "access_token"),
            ("client_id", client_id.as_str()),
        ])
        .await
        .assert_ok();
    mcp_ping(&app, &first.access)
        .await
        .assert_status(401)
        .assert_header_contains("www-authenticate", r#"error="invalid_token""#);

    // Revoking a refresh token takes its family with it, whatever the hint says.
    let second = issue(&app, &user, &client_id).await;
    app.post("/oauth/revoke")
        .form([
            ("token", second.refresh.as_str()),
            ("token_type_hint", "access_token"),
            ("client_id", client_id.as_str()),
        ])
        .await
        .assert_ok();
    mcp_ping(&app, &second.access).await.assert_status(401);
    assert_oauth_error(&refresh(&app, &client_id, &second.refresh).await, 400, "invalid_grant");

    Ok(())
}

#[laravel::test]
async fn revoke_always_answers_200(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let other_client = register(&app, &[REDIRECT]).await;
    let issued = issue(&app, &user, &client_id).await;

    for token in ["", "not-a-token", issued.refresh.as_str()] {
        app.post("/oauth/revoke")
            .form([("token", token), ("client_id", other_client.as_str())])
            .await
            .assert_ok();
    }
    app.post("/oauth/revoke")
        .form([("client_id", client_id.as_str())])
        .await
        .assert_ok();

    // Another client's token is left alone, without telling the caller it exists.
    mcp_ping(&app, &issued.access).await.assert_ok();
    tokens(&refresh(&app, &client_id, &issued.refresh).await);

    // The client must still identify itself.
    assert_oauth_error(
        &app.post("/oauth/revoke").form([("token", "x")]).await,
        400,
        "invalid_request",
    );

    Ok(())
}

#[laravel::test]
async fn missing_token_gets_401_with_www_authenticate(app: Application) {
    let response = mcp_ping_without_token(&app).await;

    response
        .assert_status(401)
        .assert_header("content-type", "application/json")
        .assert_header(
            "www-authenticate",
            &format!(r#"Bearer resource_metadata="{}""#, resource_metadata_url()),
        );
    assert_eq!(response.json(), json!({ "message": "Unauthenticated." }));

    mcp_ping(&app, "not-a-valid-token")
        .await
        .assert_status(401)
        .assert_header_contains("www-authenticate", r#"error="invalid_token""#);

    // A client that doesn't ask for JSON still gets the challenge, not the login page.
    app.post("/mcp")
        .token("not-a-valid-token")
        .header("content-type", "application/json")
        .body(PING)
        .await
        .assert_status(401)
        .assert_header_contains("www-authenticate", "resource_metadata=");
}

#[laravel::test]
async fn mcp_requires_scope_mcp(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let issued = issue(&app, &user, &client_id).await;
    mcp_ping(&app, &issued.access).await.assert_ok();

    db::query!("UPDATE oauth_access_tokens SET scope = 'other'")
        .update()
        .await?;

    mcp_ping(&app, &issued.access).await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn loopback_redirect_port_may_differ(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(
        &app,
        &["http://127.0.0.1:33418/callback", "http://[::1]:33418/callback"],
    )
    .await;

    for presented in [
        "http://127.0.0.1:51234/callback",
        "http://[::1]:40000/callback",
        "http://127.0.0.1/callback",
    ] {
        let code = authorization_code(&app, &user, &client_id, presented).await;
        tokens(&exchange(&app, &client_id, &code, presented, VERIFIER).await);
    }

    // The port is free, but the code stays bound to the exact URI it was issued for.
    let code = authorization_code(&app, &user, &client_id, "http://127.0.0.1:51234/callback").await;
    assert_oauth_error(
        &exchange(&app, &client_id, &code, "http://127.0.0.1:51235/callback", VERIFIER).await,
        400,
        "invalid_grant",
    );

    Ok(())
}

#[laravel::test]
async fn redirect_uri_host_or_path_mismatch_is_rejected(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(
        &app,
        &[
            REDIRECT,
            "http://127.0.0.1:33418/callback",
            "http://localhost:3000/callback",
        ],
    )
    .await;
    let session = log_in(&app, &user).await;
    let query = authorize_query(&client_id, REDIRECT);

    for presented in [
        "https://client.example.test/callback/extra",
        "https://client.example.test/callback?x=1",
        "https://client.example.test/Callback",
        "https://client.example.test:8443/callback",
        "http://client.example.test/callback",
        "https://evil.example.test/callback",
        "https://client.example.test.evil.test/callback",
        "http://127.0.0.1:33418/other",
        "http://127.0.0.2:33418/callback",
        "https://127.0.0.1:33418/callback",
        "http://localhost:3001/callback",
    ] {
        let response = consent_page(&app, &session, &with(&query, "redirect_uri", presented)).await;
        assert_no_redirect(&response);
    }

    Ok(())
}

#[laravel::test]
async fn oauth_endpoints_are_csrf_exempt_but_authorize_is_not(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/oauth/register")
        .header("sec-fetch-site", "cross-site")
        .json(json!({ "client_name": "Cross", "redirect_uris": [REDIRECT] }))
        .await
        .assert_ok();
    app.post("/oauth/token")
        .header("sec-fetch-site", "cross-site")
        .form([("grant_type", "authorization_code"), ("client_id", "x"), ("code", "y")])
        .await
        .assert_status(401);
    app.post("/oauth/revoke")
        .header("sec-fetch-site", "cross-site")
        .form([("client_id", "x"), ("token", "y")])
        .await
        .assert_status(401);

    app.post("/oauth/authorize")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .form([("decision", "approve"), ("auth_token", "x")])
        .await
        .assert_status(403)
        .assert_header("x-csrf-error", "token-mismatch");

    Ok(())
}

#[laravel::test]
async fn tokens_are_stored_hashed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let code = authorization_code(&app, &user, &client_id, REDIRECT).await;
    let first = tokens(&exchange(&app, &client_id, &code, REDIRECT, VERIFIER).await);
    let second = tokens(&refresh(&app, &client_id, &first.refresh).await);

    let secrets = [
        code.as_str(),
        first.access.as_str(),
        first.refresh.as_str(),
        second.access.as_str(),
        second.refresh.as_str(),
        VERIFIER,
    ];

    let tables = db::query!(
        "SELECT CAST(TABLE_NAME AS CHAR) FROM information_schema.TABLES
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME LIKE 'oauth\\_%'"
    )
    .select_as::<String>()
    .await?;
    assert_eq!(tables.len(), 4, "{tables:?}");

    for table in &tables {
        let columns = db::query!(
            "SELECT CAST(COLUMN_NAME AS CHAR) FROM information_schema.COLUMNS
             WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = {table}"
        )
        .select_as::<String>()
        .await?;
        let every_column = columns
            .iter()
            .map(|column| format!("COALESCE(CAST(`{column}` AS CHAR), '')"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!("SELECT COUNT(*) FROM `{table}` WHERE LOCATE(?, CONCAT_WS('|', {every_column})) > 0");

        for secret in secrets {
            let found: i64 = db::default_connection()?
                .query(AssertSqlSafe(sql.clone()))
                .bind(secret)
                .scalar()
                .await?
                .unwrap_or(0);
            assert_eq!(found, 0, "{table} holds a plaintext secret");
        }
    }

    for (table, column, secret) in [
        ("oauth_auth_codes", "code_hash", &code),
        ("oauth_access_tokens", "token_hash", &second.access),
        ("oauth_refresh_tokens", "token_hash", &second.refresh),
    ] {
        let hash = hex::encode(Sha256::digest(secret.as_bytes()));
        app.assert_database_has(table, json!({ column: hash })).await;
    }

    Ok(())
}
