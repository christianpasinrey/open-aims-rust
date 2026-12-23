use std::collections::{BTreeSet, HashMap};

mod support;

use app::models::User;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::db::{self, AssertSqlSafe};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

const REDIRECT: &str = "https://claude.ai/callback";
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

fn base_url() -> String {
    laravel::config().app.url.trim_end_matches('/').to_owned()
}

/// The document whose `resource` is the URL the client called, `/mcp`.
fn resource_metadata_url() -> String {
    format!("{}/.well-known/oauth-protected-resource/mcp", base_url())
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
    // PHP took any https host; the port only a supported assistant's.
    let php = fixture("oauth-metadata.json")
        .to_string()
        .replace("https://client.example.test/callback", REDIRECT);
    let php: Value = serde_json::from_str(&php)?;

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
        "https://claude.ai/api/mcp/auth_callback",
        "https://claude.com/api/mcp/auth_callback",
        "https://chatgpt.com/connector_platform_oauth_redirect",
        "https://chat.openai.com/aip/callback",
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

    // Each from another address, so the registration rate limit stays out of the way.
    for (n, rejected) in (1..).zip([
        "http://claude.ai/callback",
        "https://client.example.test/callback",
        "https://claude.ai.evil.test/callback",
        "https://chatgpt.com.evil.test/cb",
        "https://claude.ai@evil.test/callback",
        "https://claude.ai:8443/callback",
        "https://user@claude.ai/callback",
        "http://localhost.evil.test/callback",
        "http://127.0.0.2/callback",
        "https://claude.ai/callback#fragment",
        "javascript:alert(1)",
        "data:text/html,hi",
        "not a url",
        "",
    ]) {
        let response = app
            .post("/oauth/register")
            .with_ip([198, 51, 101, n])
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
    let user = support::user_in_workspace().await?;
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
    let user = support::user_in_workspace().await?;

    let origin = base_url();
    // Each login from its own address, so the login throttle (5 a minute) stays out of the way.
    let log_in_with = async |n: u8, intended: &str| {
        app.post("/login")
            .with_ip([10, 0, 0, n])
            .with_session(json!({ "url": { "intended": intended } }))
            .form([("email", user.email.as_str()), ("password", "password")])
            .await
    };

    for (n, hostile) in [
        "https://evil.example.test/steal".to_owned(),
        "//evil.example.test/steal".to_owned(),
        "/\\evil.example.test/steal".to_owned(),
        "javascript:alert(1)".to_owned(),
        format!("{origin}.evil.test/steal"),
        format!("{origin}@evil.test/steal"),
    ]
    .iter()
    .enumerate()
    {
        log_in_with(n as u8, hostile).await.assert_redirect_to("/dashboard");
    }

    log_in_with(100, "/oauth/authorize?client_id=x&state=y")
        .await
        .assert_redirect_to("/oauth/authorize?client_id=x&state=y");
    log_in_with(101, &format!("{origin}/oauth/authorize?state=z"))
        .await
        .assert_redirect_to("/oauth/authorize?state=z");

    Ok(())
}

#[laravel::test]
async fn two_factor_account_reaches_the_intended_redirect_after_the_challenge(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let secret = laravel::crypt::encrypt_string("JBSWY3DPEHPK3PXP")?;
    let codes = laravel::crypt::encrypt_string(r#"["recovery01-abcdefghij"]"#)?;
    db::query!(
        "UPDATE users SET two_factor_secret = {secret}, two_factor_recovery_codes = {codes}, two_factor_confirmed_at = UTC_TIMESTAMP() WHERE id = {user.id}"
    )
    .update()
    .await?;

    let pending = app
        .post("/login")
        .from("/login")
        .with_session(json!({ "url": { "intended": "/oauth/authorize?state=z" } }))
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    pending.assert_redirect_to("/two-factor-challenge").assert_guest();

    app.post("/two-factor-challenge")
        .with_cookies_from(&pending)
        .form([("recovery_code", "recovery01-abcdefghij")])
        .await
        .assert_redirect_to("/oauth/authorize?state=z")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn authorize_rejects_unknown_client_and_mismatched_redirect(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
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
    let user = support::user_in_workspace().await?;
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
        // Shown, not redirected: the user hasn't seen a page naming the client yet.
        let response = consent_page(&app, &session, &bad).await;
        assert_no_redirect(&response);
        response
            .assert_inertia()
            .component("Error")
            .equals("error.status", 400)
            .equals("oauth_error.error", error)
            .equals("oauth_error.client", "Test Client")
            .equals("oauth_error.redirect_origin", "https://claude.ai");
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
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let session = log_in(&app, &user).await;
    let page = consent_page(&app, &session, &authorize_query(&client_id, REDIRECT)).await;

    page.assert_ok()
        .assert_header("x-frame-options", "DENY")
        .assert_header_contains("content-security-policy", "frame-ancestors 'none'")
        .assert_inertia()
        .component("oauth/Authorize")
        .equals("client.name", "Test Client")
        .equals("redirect_uri", REDIRECT)
        .equals("redirect_origin", "https://claude.ai")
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
    let user = support::user_in_workspace().await?;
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
        .assert_json_path("expires_in", 3600)
        .assert_json_path("scope", "mcp");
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
    let user = support::user_in_workspace().await?;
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
    let user = support::user_in_workspace().await?;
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
        &exchange(&app, &client_id, &code, "https://claude.ai/other", VERIFIER).await,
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
    let user = support::user_in_workspace().await?;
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
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let other_client = register(&app, &[REDIRECT]).await;
    let first = issue(&app, &user, &client_id).await;

    assert_oauth_error(
        &refresh(&app, &other_client, &first.refresh).await,
        400,
        "invalid_grant",
    );
    // A scope beyond the grant is refused, and does not spend the refresh token.
    assert_oauth_error(
        &app.post("/oauth/token")
            .form([
                ("grant_type", "refresh_token"),
                ("refresh_token", first.refresh.as_str()),
                ("client_id", client_id.as_str()),
                ("scope", "admin"),
            ])
            .await,
        400,
        "invalid_scope",
    );

    let response = refresh(&app, &client_id, &first.refresh).await;
    response
        .assert_header_contains("cache-control", "no-store")
        .assert_json_path("expires_in", 3600)
        .assert_json_path("scope", "mcp");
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
    let user = support::user_in_workspace().await?;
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
    let user = support::user_in_workspace().await?;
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
    let user = support::user_in_workspace().await?;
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

/// RFC 7009 section 2.2: once a valid client is identified, any token value it presents gets a
/// `200`, whether the token is unknown, malformed, already revoked or another client's.
#[laravel::test]
async fn revoke_always_answers_200(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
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

    Ok(())
}

#[laravel::test]
async fn revoke_requires_a_valid_client(app: Application) {
    assert_oauth_error(
        &app.post("/oauth/revoke").form([("token", "x")]).await,
        400,
        "invalid_request",
    );
    assert_oauth_error(
        &app.post("/oauth/revoke")
            .form([("token", "x"), ("client_id", "00000000-0000-4000-8000-000000000000")])
            .await,
        401,
        "invalid_client",
    );
    assert_oauth_error(
        &app.post("/oauth/revoke")
            .header("content-type", "application/json")
            .body(r#"{"token":"x","client_id":"y"}"#)
            .await,
        400,
        "invalid_request",
    );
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
    let user = support::user_in_workspace().await?;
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
    let user = support::user_in_workspace().await?;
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

    // Authority-only URIs (no path), registered with or without a port, as PHP accepts them.
    let bare = register(&app, &["http://127.0.0.1", "http://[::1]:33418"]).await;
    let session = log_in(&app, &user).await;
    for (presented, issued_to) in [
        ("http://127.0.0.1:51234", "http://127.0.0.1:51234/"),
        ("http://127.0.0.1:51234/", "http://127.0.0.1:51234/"),
        ("http://[::1]:40000", "http://[::1]:40000/"),
    ] {
        let page = consent_page(&app, &session, &authorize_query(&bare, presented)).await;
        page.assert_ok();
        let (target, params) = redirect_params(&decide(&app, &page, "approve").await);
        assert_eq!(target, issued_to, "the redirect goes to the presented URI");
        let code = params.get("code").expect("a code");
        tokens(&exchange(&app, &bare, code, presented, VERIFIER).await);
    }

    Ok(())
}

#[laravel::test]
async fn redirect_uri_host_or_path_mismatch_is_rejected(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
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
        "https://claude.ai/callback/extra",
        "https://claude.ai/callback?x=1",
        "https://claude.ai/Callback",
        "https://claude.ai:8443/callback",
        "http://claude.ai/callback",
        "https://evil.example.test/callback",
        "https://claude.ai.evil.test/callback",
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
    let user = support::user_in_workspace().await?;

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
    let user = support::user_in_workspace().await?;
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
    assert_eq!(tables.len(), 5, "{tables:?}");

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

#[laravel::test]
async fn nested_protected_resource_metadata_names_the_mcp_resource(app: Application) {
    let root = app.get("/.well-known/oauth-protected-resource").await.json();

    for (path, resource) in [("mcp", "/mcp"), ("deep/er/path", "/deep/er/path")] {
        let response = app.get(format!("/.well-known/oauth-protected-resource/{path}")).await;
        response.assert_ok();
        let nested = response.json();

        assert_eq!(keys(&nested), keys(&root));
        assert_eq!(nested["resource"], format!("{}{resource}", base_url()));
        assert_eq!(nested["authorization_servers"], root["authorization_servers"]);
        assert_eq!(nested["scopes_supported"], root["scopes_supported"]);
    }
}

#[laravel::test]
async fn nested_authorization_server_metadata_matches_root(app: Application) {
    let root = app.get("/.well-known/oauth-authorization-server").await.json();

    for path in ["mcp", "deep/er/path"] {
        let response = app.get(format!("/.well-known/oauth-authorization-server/{path}")).await;
        response.assert_ok();
        assert_eq!(response.json(), root);
    }
}

#[laravel::test]
async fn register_caps_redirect_uris(app: Application) {
    let uris: Vec<String> = (0..11).map(|n| format!("https://claude.ai/cb{n}")).collect();

    app.post("/oauth/register")
        .json(json!({ "client_name": "Ten", "redirect_uris": &uris[..10] }))
        .await
        .assert_ok();
    app.post("/oauth/register")
        .json(json!({ "client_name": "Eleven", "redirect_uris": uris }))
        .await
        .assert_status(400)
        .assert_json_path("error", "invalid_redirect_uri");
}

#[laravel::test]
async fn loopback_redirect_must_be_canonical(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &["http://127.0.0.1:33418/callback"]).await;
    let session = log_in(&app, &user).await;
    let query = authorize_query(&client_id, "http://127.0.0.1:33418/callback");

    for presented in [
        "http://127.0.0.1:9/x/../callback",
        "http://0x7f.0.0.1:9/callback",
        "http://127.0.0.1:9\\callback",
        "HTTP://127.0.0.1:9/callback",
    ] {
        assert_no_redirect(&consent_page(&app, &session, &with(&query, "redirect_uri", presented)).await);
    }

    Ok(())
}

#[laravel::test]
async fn deny_redirect_keeps_the_registered_query(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let registered = "https://claude.ai/callback?tenant=7";
    let client_id = register(&app, &[registered]).await;
    let session = log_in(&app, &user).await;
    let page = consent_page(&app, &session, &authorize_query(&client_id, registered)).await;

    let (target, params) = redirect_params(&decide(&app, &page, "deny").await);

    assert_eq!(target, REDIRECT);
    assert_eq!(params.get("tenant").map(String::as_str), Some("7"));
    assert_eq!(params.get("error").map(String::as_str), Some("access_denied"));
    assert_eq!(params.get("state").map(String::as_str), Some(STATE));

    Ok(())
}

/// RFC 9700 section 4.11: clients register themselves, so a redirect to one before the user has
/// seen the consent page would make this origin an open redirector.
#[laravel::test]
async fn authorize_never_redirects_before_consent(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let landing = "https://claude.ai/landing";
    let client_id = register(&app, &[landing]).await;
    let query = authorize_query(&client_id, landing);
    let mut duplicated = query.clone();
    duplicated.push(("scope", "mcp".to_owned()));

    let failures = [
        without(&query, "code_challenge"),
        with(&query, "code_challenge", "too-short"),
        with(&query, "code_challenge_method", "plain"),
        without(&query, "code_challenge_method"),
        with(&query, "response_type", "token"),
        without(&query, "response_type"),
        with(&query, "scope", "admin"),
        duplicated,
    ];

    let session = log_in(&app, &user).await;
    for bad in &failures {
        let response = consent_page(&app, &session, bad).await;
        assert_no_redirect(&response);
        response.assert_dont_see("http-equiv");
    }

    // A guest goes to the login page, and after logging in lands on the same error page.
    // Each login from its own address, so the login throttle (5 a minute) stays out of the way.
    for (n, bad) in failures.iter().enumerate() {
        let guest = app.get(authorize_url(bad)).await;
        guest.assert_redirect_to("/login");
        let login = app
            .post("/login")
            .with_cookies_from(&guest)
            .with_ip([10, 1, 0, n as u8])
            .form([("email", user.email.as_str()), ("password", "password")])
            .await;
        login.assert_redirect_to(authorize_url(bad));
        assert_no_redirect(&app.get(authorize_url(bad)).with_cookies_from(&login).await);
    }

    Ok(())
}

#[laravel::test]
async fn code_redeemed_at_nine_minutes_still_works(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let code = authorization_code(&app, &user, &client_id, REDIRECT).await;

    app.travel(9.minutes());

    exchange(&app, &client_id, &code, REDIRECT, VERIFIER).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn consent_expires_after_ten_minutes(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let session = log_in(&app, &user).await;

    let page = consent_page(&app, &session, &authorize_query(&client_id, REDIRECT)).await;
    app.travel(9.minutes());
    redirect_params(&decide(&app, &page, "approve").await);

    let page = consent_page(&app, &session, &authorize_query(&client_id, REDIRECT)).await;
    app.travel(11.minutes());
    assert_no_redirect(&decide(&app, &page, "approve").await);

    Ok(())
}

fn auth_token_of(page: &TestResponse) -> String {
    page.assert_inertia()
        .prop("auth_token")
        .and_then(Value::as_str)
        .expect("the consent page carries an auth_token")
        .to_owned()
}

#[laravel::test]
async fn consent_of_one_user_cannot_be_approved_by_another(app: Application) -> laravel::Result<()> {
    let ada = support::user_in_workspace().await?;
    let ben = User::factory().create().await?;
    // Ben belongs to Ada's workspace, so the workspace resolver lets his request through to the
    // consent code: what refuses him is the binding of the pending request to Ada.
    let workspace = app::core::workspace::memberships_of(ada.id).await?.remove(0).workspace;
    support::join(&workspace, &ben, "member").await?;
    let client_id = register(&app, &[REDIRECT]).await;

    // Ben acting in the browser session that holds Ada's pending request.
    let page = consent_page(&app, &log_in(&app, &ada).await, &authorize_query(&client_id, REDIRECT)).await;
    let as_ben = app
        .post("/oauth/authorize")
        .with_cookies_from(&page)
        .acting_as(&ben)
        .form([("decision", "approve"), ("auth_token", auth_token_of(&page).as_str())])
        .await;
    assert_no_redirect(&as_ben);
    app.assert_database_count("oauth_auth_codes", 0).await;

    // Ada logs out and Ben logs in on the same browser.
    let page = consent_page(&app, &log_in(&app, &ada).await, &authorize_query(&client_id, REDIRECT)).await;
    let auth_token = auth_token_of(&page);
    let logged_out = app.post("/logout").with_cookies_from(&page).await;
    let ben_session = app
        .post("/login")
        .with_cookies_from(&logged_out)
        .form([("email", ben.email.as_str()), ("password", "password")])
        .await;
    ben_session.assert_authenticated_as(&ben);
    let after_switch = app
        .post("/oauth/authorize")
        .with_cookies_from(&ben_session)
        .form([("decision", "approve"), ("auth_token", auth_token.as_str())])
        .await;
    assert_no_redirect(&after_switch);
    app.assert_database_count("oauth_auth_codes", 0).await;

    Ok(())
}

#[laravel::test]
async fn tokens_of_a_revoked_client_get_401(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let issued = issue(&app, &user, &client_id).await;
    mcp_ping(&app, &issued.access).await.assert_ok();

    db::query!("UPDATE oauth_clients SET revoked_at = UTC_TIMESTAMP() WHERE id = {client_id}")
        .update()
        .await?;

    mcp_ping(&app, &issued.access).await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn form_media_type_is_case_insensitive(app: Application) {
    let client_id = register(&app, &[REDIRECT]).await;

    let response = app
        .post("/oauth/token")
        .header("content-type", "Application/X-WWW-Form-Urlencoded; charset=UTF-8")
        .body(format!(
            "grant_type=refresh_token&refresh_token=unknown&client_id={client_id}"
        ))
        .await;

    assert_oauth_error(&response, 400, "invalid_grant");
}

#[laravel::test]
async fn token_limit_is_per_client_and_ip(app: Application) {
    let client_id = register(&app, &[REDIRECT]).await;
    let other_client = register(&app, &[REDIRECT]).await;

    for _ in 0..60 {
        assert_oauth_error(&refresh(&app, &client_id, "unknown").await, 400, "invalid_grant");
    }

    refresh(&app, &client_id, "unknown").await.assert_too_many_requests();
    assert_oauth_error(&refresh(&app, &other_client, "unknown").await, 400, "invalid_grant");
    app.post("/oauth/token")
        .with_ip([203, 0, 113, 77])
        .form([
            ("grant_type", "refresh_token"),
            ("refresh_token", "unknown"),
            ("client_id", client_id.as_str()),
        ])
        .await
        .assert_status(400);
}

fn behind_a_trusted_proxy() -> Application {
    app::testing::configure()
        .with_env("TRUSTED_PROXIES", "127.0.0.1")
        .create()
}

async fn register_from(app: &Application, forwarded_for: &str) -> TestResponse {
    app.post("/oauth/register")
        .header("x-forwarded-for", forwarded_for)
        .json(json!({ "client_name": "Proxied", "redirect_uris": [REDIRECT] }))
        .await
}

async fn stored_ip_after_exchange(app: &Application) -> laravel::Result<String> {
    let user = support::user_in_workspace().await?;
    let client_id = register(app, &[REDIRECT]).await;
    let code = authorization_code(app, &user, &client_id, REDIRECT).await;
    app.post("/oauth/token")
        .header("x-forwarded-for", "203.0.113.50")
        .form([
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", REDIRECT),
            ("client_id", client_id.as_str()),
            ("code_verifier", VERIFIER),
        ])
        .await
        .assert_ok();

    let ip: Option<String> = db::query!("SELECT ip FROM oauth_access_tokens").scalar().await?;
    Ok(ip.unwrap_or_default())
}

#[laravel::test(app = behind_a_trusted_proxy)]
async fn forwarded_ip_is_used_behind_a_trusted_proxy(app: Application) -> laravel::Result<()> {
    assert_eq!(stored_ip_after_exchange(&app).await?, "203.0.113.50");

    for _ in 0..10 {
        register_from(&app, "198.51.100.1").await.assert_ok();
    }
    register_from(&app, "198.51.100.1").await.assert_too_many_requests();
    register_from(&app, "198.51.100.2").await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn forwarded_ip_is_ignored_without_a_trusted_proxy(app: Application) -> laravel::Result<()> {
    assert_eq!(stored_ip_after_exchange(&app).await?, "127.0.0.1");

    // stored_ip_after_exchange registered once already from this address.
    for n in 0..9 {
        register_from(&app, &format!("198.51.100.{n}")).await.assert_ok();
    }
    register_from(&app, "198.51.100.99").await.assert_too_many_requests();

    Ok(())
}

async fn live_tokens(auth_code_id: u64) -> laravel::Result<i64> {
    let access: i64 = db::query!(
        "SELECT COUNT(*) FROM oauth_access_tokens WHERE auth_code_id = {auth_code_id} AND revoked_at IS NULL"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    let refresh: i64 = db::query!(
        "SELECT COUNT(*) FROM oauth_refresh_tokens WHERE auth_code_id = {auth_code_id} AND revoked_at IS NULL"
    )
    .scalar()
    .await?
    .unwrap_or(0);

    Ok(access + refresh)
}

async fn only_auth_code_id() -> laravel::Result<u64> {
    let id: Option<u64> = db::query!("SELECT id FROM oauth_auth_codes").scalar().await?;
    Ok(id.expect("one authorization code"))
}

/// Invariant: a code presented twice, in any interleaving, yields at most one `200`, and once
/// both requests have finished no unrevoked token descends from it. The loser either sees
/// `used_at` already set or loses the conditional `UPDATE … WHERE used_at IS NULL`; both paths
/// revoke the family the winner was issued.
///
/// Limitation: the harness pins every query of a test to one connection inside the test's
/// transaction, so the two requests can interleave on that connection but never hold row locks
/// against each other as two MySQL sessions would. That half of the argument (the loser's
/// `UPDATE` waits for the winner's commit, then reads the committed row) rests on InnoDB, not on
/// this test.
#[laravel::test]
async fn concurrent_code_exchange_issues_at_most_one_live_pair(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let code = authorization_code(&app, &user, &client_id, REDIRECT).await;

    let (first, second) = tokio::join!(
        exchange(&app, &client_id, &code, REDIRECT, VERIFIER),
        exchange(&app, &client_id, &code, REDIRECT, VERIFIER),
    );

    let successes = [&first, &second]
        .iter()
        .filter(|response| response.status() == 200)
        .count();
    assert!(successes <= 1, "{successes} exchanges of one code succeeded");
    assert_eq!(live_tokens(only_auth_code_id().await?).await?, 0);

    Ok(())
}

/// Invariant: one refresh token presented twice, in any interleaving, yields at most one `200`,
/// and afterwards the family holds at most one live pair. With strict rotation it holds none: the
/// second presentation is reuse and revokes the family. Same harness limitation as
/// `concurrent_code_exchange_issues_at_most_one_live_pair`.
#[laravel::test]
async fn concurrent_refresh_leaves_at_most_one_live_pair(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let issued = issue(&app, &user, &client_id).await;

    let (first, second) = tokio::join!(
        refresh(&app, &client_id, &issued.refresh),
        refresh(&app, &client_id, &issued.refresh),
    );

    let successes = [&first, &second]
        .iter()
        .filter(|response| response.status() == 200)
        .count();
    assert!(successes <= 1, "{successes} refreshes of one token succeeded");
    assert_eq!(live_tokens(only_auth_code_id().await?).await?, 0);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Credential changes end OAuth grants (stricter than PHP/Passport, which never revokes).

async fn assert_grants_dead(app: &Application, client_id: &str, tokens: &Tokens) {
    mcp_ping(app, &tokens.access).await.assert_status(401);
    assert_oauth_error(&refresh(app, client_id, &tokens.refresh).await, 400, "invalid_grant");
}

fn confirmed_session() -> Value {
    json!({ "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } })
}

#[laravel::test]
async fn resetting_the_password_revokes_the_users_grants(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let other = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let theirs = issue(&app, &user, &client_id).await;
    let unrelated = issue(&app, &other, &client_id).await;
    mcp_ping(&app, &theirs.access).await.assert_ok();

    let mut token = String::new();
    app::actions::password_broker::send_reset_link(&user.email, async |_, plain| {
        token = plain.to_owned();
        Ok(())
    })
    .await?;
    app.post("/reset-password")
        .from("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", user.email.as_str()),
            ("password", "a-new-password"),
            ("password_confirmation", "a-new-password"),
        ])
        .await
        .assert_redirect();

    assert_grants_dead(&app, &client_id, &theirs).await;
    mcp_ping(&app, &unrelated.access).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn confirming_two_factor_revokes_the_users_grants(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let granted = issue(&app, &user, &client_id).await;
    mcp_ping(&app, &granted.access).await.assert_ok();

    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_redirect();
    mcp_ping(&app, &granted.access).await.assert_ok();

    let user = User::find_or_fail(user.id).await?;
    let secret = app::actions::two_factor::secret(&user)?.unwrap();
    let code = app::actions::two_factor::code_at(&secret, laravel::now().timestamp().as_second()).unwrap();
    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .form([("code", code.as_str())])
        .await
        .assert_redirect();

    assert_grants_dead(&app, &client_id, &granted).await;

    Ok(())
}

#[laravel::test]
async fn a_forced_two_factor_re_enable_revokes_the_users_grants(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .await
        .assert_redirect();
    let granted = issue(&app, &user, &client_id).await;
    mcp_ping(&app, &granted.access).await.assert_ok();

    let user = User::find_or_fail(user.id).await?;
    app.post("/user/two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .form([("force", "1")])
        .await
        .assert_redirect();

    assert_grants_dead(&app, &client_id, &granted).await;

    Ok(())
}

async fn reset_password_of(app: &Application, user: &User) -> laravel::Result<()> {
    let mut token = String::new();
    app::actions::password_broker::send_reset_link(&user.email, async |_, plain| {
        token = plain.to_owned();
        Ok(())
    })
    .await?;
    app.post("/reset-password")
        .from("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", user.email.as_str()),
            ("password", "a-new-password"),
            ("password_confirmation", "a-new-password"),
        ])
        .await
        .assert_redirect();

    Ok(())
}

async fn confirm_two_factor_of(app: &Application, user: &User) -> laravel::Result<()> {
    app.post("/user/two-factor-authentication")
        .acting_as(user)
        .with_session(confirmed_session())
        .await
        .assert_redirect();
    let user = User::find_or_fail(user.id).await?;
    let secret = app::actions::two_factor::secret(&user)?.unwrap();
    let code = app::actions::two_factor::code_at(&secret, laravel::now().timestamp().as_second()).unwrap();
    app.post("/user/confirmed-two-factor-authentication")
        .acting_as(&user)
        .with_session(confirmed_session())
        .form([("code", code.as_str())])
        .await
        .assert_redirect();

    Ok(())
}

async fn access_token_rows_of(user: &User) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM oauth_access_tokens WHERE user_id = {user.id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

/// An authorization code approved before the credential changed is dead after it: exchanging it
/// is refused and issues nothing.
#[laravel::test]
async fn an_unused_code_does_not_survive_a_password_reset(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let code = authorization_code(&app, &user, &client_id, REDIRECT).await;

    reset_password_of(&app, &user).await?;

    assert_oauth_error(
        &exchange(&app, &client_id, &code, REDIRECT, VERIFIER).await,
        400,
        "invalid_grant",
    );
    assert_eq!(access_token_rows_of(&user).await?, 0, "nothing was issued");

    Ok(())
}

#[laravel::test]
async fn an_unused_code_does_not_survive_confirming_two_factor(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let code = authorization_code(&app, &user, &client_id, REDIRECT).await;

    confirm_two_factor_of(&app, &user).await?;

    assert_oauth_error(
        &exchange(&app, &client_id, &code, REDIRECT, VERIFIER).await,
        400,
        "invalid_grant",
    );
    assert_eq!(access_token_rows_of(&user).await?, 0, "nothing was issued");

    Ok(())
}

/// The consent page carries the one-time `auth_token`, and the decision redirects carry the code in
/// their URL: none of them may sit in a shared or browser cache.
#[laravel::test]
async fn consent_page_and_authorize_redirects_are_not_cacheable(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let session = log_in(&app, &user).await;
    let query = authorize_query(&client_id, REDIRECT);

    let page = consent_page(&app, &session, &query).await;
    page.assert_ok().assert_header_contains("cache-control", "no-store");
    decide(&app, &page, "approve")
        .await
        .assert_header_contains("cache-control", "no-store");

    let page = consent_page(&app, &session, &query).await;
    decide(&app, &page, "deny")
        .await
        .assert_header_contains("cache-control", "no-store");

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Settings → Developer: the connected clients.

async fn connected(app: &Application, user: &User) -> Value {
    let page = app.get("/settings/developer").acting_as(user).await;
    page.assert_ok();
    page.assert_inertia().page().props["mcp"].clone()
}

#[laravel::test]
async fn changing_the_password_in_settings_revokes_the_users_grants(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let granted = issue(&app, &user, &client_id).await;

    app.put("/settings/password")
        .acting_as(&user)
        .form([
            ("current_password", "password"),
            ("password", "a-new-password"),
            ("password_confirmation", "a-new-password"),
        ])
        .await
        .assert_redirect();

    assert_grants_dead(&app, &client_id, &granted).await;

    Ok(())
}

#[laravel::test]
async fn connected_clients_are_listed_with_their_grants(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let other = support::user_in_workspace().await?;
    let first = register(&app, &[REDIRECT]).await;
    let second = register(&app, &["http://localhost:4000/cb"]).await;
    issue(&app, &user, &first).await;
    let refreshed = issue(&app, &user, &first).await;
    refresh(&app, &first, &refreshed.refresh).await.assert_ok();
    issue(&app, &other, &first).await;
    let code = authorization_code(&app, &user, &second, "http://localhost:4000/cb").await;
    exchange(&app, &second, &code, "http://localhost:4000/cb", VERIFIER)
        .await
        .assert_ok();

    let mcp = connected(&app, &user).await;
    assert_eq!((&mcp["connected"], &mcp["status"]), (&json!(true), &json!("connected")));
    let clients = mcp["clients"].as_array().unwrap();
    let keys: Vec<&String> = clients[0].as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        [
            "client_id",
            "name",
            "kind",
            "redirect_uri",
            "platform",
            "browser",
            "ip",
            "token_count",
            "scopes",
            "last_authorised_at"
        ]
    );
    let summary: Vec<_> = clients
        .iter()
        .map(|client| (&client["client_id"], &client["kind"], &client["token_count"]))
        .collect();
    assert_eq!(
        summary,
        [
            (&json!(second), &json!("Claude Code (local)"), &json!(1)),
            (&json!(first), &json!("Claude (web)"), &json!(2)),
        ]
    );
    // An access token lasts an hour; the connection lasts as long as its refresh token.
    app.travel_to(laravel::now().plus(2.hours()));
    assert_eq!(connected(&app, &user).await["clients"].as_array().unwrap().len(), 2);

    Ok(())
}

#[laravel::test]
async fn disconnecting_a_client_ends_the_users_grants_to_it_only(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let other = support::user_in_workspace().await?;
    let client_id = register(&app, &[REDIRECT]).await;
    let kept_client = register(&app, &[REDIRECT]).await;
    let ended = issue(&app, &user, &client_id).await;
    let pending = authorization_code(&app, &user, &client_id, REDIRECT).await;
    let theirs = issue(&app, &other, &client_id).await;
    let kept = issue(&app, &user, &kept_client).await;

    app.delete(format!("/settings/developer/clients/{client_id}"))
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/developer");

    assert_grants_dead(&app, &client_id, &ended).await;
    assert_oauth_error(
        &exchange(&app, &client_id, &pending, REDIRECT, VERIFIER).await,
        400,
        "invalid_grant",
    );
    mcp_ping(&app, &theirs.access).await.assert_ok();
    mcp_ping(&app, &kept.access).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn keep_latest_and_dedupe_end_the_older_grants(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let other = support::user_in_workspace().await?;
    let one = register(&app, &[REDIRECT]).await;
    let two = register(&app, &[REDIRECT]).await;
    let theirs = issue(&app, &other, &one).await;
    let one_old = issue(&app, &user, &one).await;
    let one_new = issue(&app, &user, &one).await;
    let two_old = issue(&app, &user, &two).await;
    let two_new = issue(&app, &user, &two).await;

    app.post(format!("/settings/developer/clients/{one}/keep-latest"))
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/developer");
    mcp_ping(&app, &one_old.access).await.assert_status(401);
    mcp_ping(&app, &one_new.access).await.assert_ok();
    mcp_ping(&app, &two_old.access).await.assert_ok();

    app.post("/settings/developer/clients/dedupe")
        .acting_as(&user)
        .await
        .assert_redirect_to("/settings/developer");
    assert_grants_dead(&app, &two, &two_old).await;
    for live in [&one_new, &two_new, &theirs] {
        mcp_ping(&app, &live.access).await.assert_ok();
    }

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// `oauth:prune`

async fn rows(table: &'static str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// Pruning deletes only what can no longer authenticate, refresh, or reveal a reused token.
#[laravel::test]
async fn pruning_keeps_whatever_can_still_be_used_or_reused(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let unused = register(&app, &[REDIRECT]).await;
    let client_id = register(&app, &[REDIRECT]).await;
    let granted = issue(&app, &user, &client_id).await;

    // Two hours on: the access token expired, its refresh token still renews the grant.
    app.travel_to(laravel::now().plus(2.hours()));
    app.command("oauth:prune").await.assert_successful();
    assert_eq!(rows("oauth_access_tokens").await?, 1);
    let renewed = tokens(&refresh(&app, &client_id, &granted.refresh).await);

    // The rotated refresh token is kept, so its reuse still ends the whole grant.
    app.command("oauth:prune").await.assert_successful();
    assert_oauth_error(&refresh(&app, &client_id, &granted.refresh).await, 400, "invalid_grant");
    assert_grants_dead(&app, &client_id, &renewed).await;
    assert_eq!(rows("oauth_clients").await?, 2);

    // A client nobody authorized goes after a month; the one in use stays.
    app.travel_to(laravel::now().plus((31 * 24).hours()));
    app.command("oauth:prune").await.assert_successful();
    let left: Option<String> = db::query!("SELECT id FROM oauth_clients").scalar().await?;
    assert_eq!(left.as_deref(), Some(client_id.as_str()));
    assert_ne!(left.as_deref(), Some(unused.as_str()));

    // Long after everything expired, nothing is left.
    app.travel_to(laravel::now().plus((400 * 24).hours()));
    app.command("oauth:prune").await.assert_successful();
    for table in [
        "oauth_refresh_tokens",
        "oauth_access_tokens",
        "oauth_auth_codes",
        "oauth_clients",
    ] {
        assert_eq!(rows(table).await?, 0, "{table}");
    }

    Ok(())
}

#[laravel::test]
async fn pruning_is_scheduled(app: Application) {
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("oauth:prune");
}

#[laravel::test]
async fn pruning_deletes_dead_personal_tokens_only(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let (_, live) = app::oauth::personal_tokens::issue(user.id, "live").await?;
    let (revoked, _) = app::oauth::personal_tokens::issue(user.id, "revoked").await?;
    assert!(app::oauth::personal_tokens::revoke(user.id, revoked.id).await?);

    app.command("oauth:prune").await.assert_successful();

    assert_eq!(rows("oauth_personal_tokens").await?, 1);
    mcp_ping(&app, &live).await.assert_ok();

    Ok(())
}
