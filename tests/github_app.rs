//! The GitHub App's client (Phase 5, Task 5.4): `src/modules/github/{jwt,app}.rs`, PHP's
//! `GithubAppService`. PHP's `GithubAppServiceTest` cases keep their names. No request leaves the
//! process: every test fakes the client and forbids stray requests. The key is a throwaway made
//! for these tests (`tests/fixtures/github/test-app-key.pem`); it signs nothing real.

use app::config::services::GithubApp;
use app::modules::github::app::{self as github, InstallationMeta};
use app::modules::github::jwt;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::cache;
use laravel::http::client::{self, Request};
use laravel::testing::prelude::*;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
use serde_json::{Value, json};
use sha2::Sha256;

const KEY_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/github/test-app-key.pem");

fn configured() -> Application {
    app::testing::configure()
        .with_envs([
            ("GITHUB_APP_ID", "123456"),
            ("GITHUB_APP_NAME", "aims-test-app"),
            ("GITHUB_APP_PRIVATE_KEY_PATH", KEY_PATH),
        ])
        .create()
}

fn config(app: &Application) -> GithubApp {
    app.config().section::<GithubApp>().clone()
}

fn signature_of(body: &str, secret: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

// ---------------------------------------------------------------------------------------------
// PHP's GithubAppServiceTest.
// ---------------------------------------------------------------------------------------------

#[test]
fn returns_true_when_the_signature_matches_the_body_and_secret() {
    let body = r#"{"action":"opened"}"#;
    assert!(github::verify_webhook(
        &signature_of(body, "super"),
        body.as_bytes(),
        "super"
    ));
    // PHP's `hash_hmac('sha256', $body, 'super')`.
    assert_eq!(
        signature_of(body, "super"),
        "sha256=1d5b68e640290d25e26729c824a52764679510b574f85c3678a0eb62732bef61"
    );
}

#[test]
fn returns_false_when_the_signature_does_not_match() {
    let body = r#"{"action":"opened"}"#;
    assert!(!github::verify_webhook("sha256=zzz", body.as_bytes(), "super"));
    let good = signature_of(body, "super");
    assert!(!github::verify_webhook(&good, br#"{"action":"closed"}"#, "super"));
    assert!(!github::verify_webhook(&good, body.as_bytes(), "other"));
    assert!(!github::verify_webhook(&good.to_uppercase(), body.as_bytes(), "super"));
    assert!(!github::verify_webhook(
        &good["sha256=".len()..],
        body.as_bytes(),
        "super"
    ));
    assert!(!github::verify_webhook(&format!("{good} "), body.as_bytes(), "super"));
    assert!(!github::verify_webhook(
        &good.replace("sha256=", "sha1="),
        body.as_bytes(),
        "super"
    ));
}

#[test]
fn returns_false_when_the_secret_is_empty() {
    assert!(!github::verify_webhook("sha256=anything", b"{}", ""));
    assert!(!github::verify_webhook(&signature_of("{}", ""), b"{}", ""));
}

#[test]
fn returns_false_when_the_signature_is_empty() {
    assert!(!github::verify_webhook("", b"{}", "super"));
}

fn with_install_url() -> Application {
    app::testing::configure()
        .with_envs([(
            "GITHUB_APP_INSTALL_URL",
            "https://github.com/apps/foo/installations/new",
        )])
        .create()
}

#[laravel::test(app = with_install_url)]
async fn appends_a_state_parameter_when_given(_app: Application) -> laravel::Result<()> {
    assert_eq!(
        github::install_url(Some("my-ws")),
        "https://github.com/apps/foo/installations/new?state=my-ws"
    );
    assert_eq!(
        github::install_url(None),
        "https://github.com/apps/foo/installations/new"
    );
    assert_eq!(
        github::install_url(Some("")),
        "https://github.com/apps/foo/installations/new"
    );
    // PHP's `urlencode`.
    assert_eq!(
        github::install_url(Some("a b&c=d/é~.-_")),
        "https://github.com/apps/foo/installations/new?state=a+b%26c%3Dd%2F%C3%A9%7E.-_"
    );
    Ok(())
}

#[laravel::test]
async fn falls_back_to_https_github_com_apps_when_not_configured_and_no_app_name(
    _app: Application,
) -> laravel::Result<()> {
    assert_eq!(github::install_url(None), "https://github.com/apps");
    assert_eq!(github::install_url(Some("s")), "https://github.com/apps?state=s");
    assert_eq!(github::app_name(), "");
    assert!(!github::is_configured());
    Ok(())
}

#[laravel::test(app = configured)]
async fn the_install_url_names_the_app_when_no_url_is_configured(_app: Application) -> laravel::Result<()> {
    assert_eq!(
        github::install_url(Some("x")),
        "https://github.com/apps/aims-test-app/installations/new?state=x"
    );
    assert_eq!(github::app_name(), "aims-test-app");
    assert!(github::is_configured());
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The JWT.
// ---------------------------------------------------------------------------------------------

fn decoded(part: &str) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).expect("base64url")).expect("json")
}

/// Whether `token` is signed by the test key.
fn signed_by_the_test_key(token: &str) -> bool {
    let pem = std::fs::read_to_string(KEY_PATH).unwrap();
    let keys = jwt::key_pair(&pem).expect("the test key");
    let (signed, signature) = token.rsplit_once('.').unwrap();
    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, keys.public().as_ref())
        .verify(signed.as_bytes(), &URL_SAFE_NO_PAD.decode(signature).unwrap())
        .is_ok()
}

#[laravel::test(app = configured)]
async fn the_app_jwt_is_rs256_over_the_apps_key_with_githubs_claims(app: Application) -> laravel::Result<()> {
    let token = jwt::app_jwt(&config(&app), 1_800_000_000).expect("a token");
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(decoded(parts[0]), json!({ "typ": "JWT", "alg": "RS256" }));
    assert_eq!(
        decoded(parts[1]),
        json!({ "iat": 1_800_000_000 - 30, "exp": 1_800_000_000 + 600, "iss": "123456" })
    );
    assert!(signed_by_the_test_key(&token));
    // A changed claim no longer verifies.
    let forged = format!(
        "{}.{}.{}",
        parts[0],
        URL_SAFE_NO_PAD.encode(r#"{"iat":1,"exp":9999999999,"iss":"1"}"#),
        parts[2]
    );
    assert!(!signed_by_the_test_key(&forged));
    Ok(())
}

#[laravel::test(app = configured)]
async fn the_key_is_read_inline_before_the_file_and_a_bad_one_signs_nothing(app: Application) -> laravel::Result<()> {
    let pem = std::fs::read_to_string(KEY_PATH)?;
    let mut inline = config(&app);
    // As an `.env` line holds it: one line, literal `\n`.
    inline.private_key = Some(pem.trim_end().replace('\n', "\\n"));
    inline.private_key_path = "no/such/file.pem".to_owned();
    assert!(signed_by_the_test_key(&jwt::app_jwt(&inline, 1_800_000_000).unwrap()));
    inline.private_key = Some(pem.replace('\n', "\r\n"));
    assert!(signed_by_the_test_key(&jwt::app_jwt(&inline, 1_800_000_000).unwrap()));

    let mut broken = config(&app);
    for key in [
        "not a key",
        "-----BEGIN RSA PRIVATE KEY-----\nAAAA\n-----END RSA PRIVATE KEY-----",
        "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
        "-----BEGIN RSA PRIVATE KEY-----\nAAAA",
    ] {
        broken.private_key = Some(key.to_owned());
        assert_eq!(jwt::app_jwt(&broken, 1_800_000_000), None, "{key}");
    }
    // A blank inline key falls back to the file.
    broken.private_key = Some("   ".to_owned());
    assert!(jwt::app_jwt(&broken, 1_800_000_000).is_some());

    let mut missing = config(&app);
    missing.private_key_path = "no/such/file.pem".to_owned();
    assert_eq!(jwt::app_jwt(&missing, 1_800_000_000), None);
    missing.private_key_path = String::new();
    assert_eq!(jwt::app_jwt(&missing, 1_800_000_000), None);

    for app_id in [None, Some(""), Some("0")] {
        let mut unset = config(&app);
        unset.app_id = app_id.map(str::to_owned);
        assert_eq!(jwt::app_jwt(&unset, 1_800_000_000), None, "{app_id:?}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Installation tokens (D94).
// ---------------------------------------------------------------------------------------------

fn bearer(request: &Request) -> String {
    request
        .header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_owned()
}

#[laravel::test(app = configured)]
async fn an_installation_token_is_minted_with_the_app_jwt_and_kept_encrypted(app: Application) -> laravel::Result<()> {
    app.travel_to("2027-01-15T12:00:00Z".parse::<laravel::time::Timestamp>().unwrap());
    let http = client::fake()
        .with(
            "api.github.com/app/installations/77/access_tokens",
            json!({ "token": "ghs_fake_installation_token", "expires_at": "2027-01-15T13:00:00Z" }),
        )
        .prevent_stray_requests();

    assert_eq!(
        github::installation_token(77).await.as_deref(),
        Some("ghs_fake_installation_token")
    );
    assert_eq!(
        github::installation_token(77).await.as_deref(),
        Some("ghs_fake_installation_token")
    );
    http.assert_sent_count(1);
    http.assert_sent(|request| {
        request.method() == laravel::http::Method::POST
            && request.url() == "https://api.github.com/app/installations/77/access_tokens"
            && request.has_header("accept", "application/vnd.github+json")
            && request.has_header("x-github-api-version", "2022-11-28")
            && request.has_header("user-agent", "aims-github-app")
            && signed_by_the_test_key(&bearer(request))
    });

    let stored: String = cache::get("gh:install:77").await?.expect("the cached token");
    assert!(!stored.contains("ghs_fake_installation_token"), "kept encrypted");
    assert_eq!(laravel::crypt::decrypt_string(&stored)?, "ghs_fake_installation_token");

    // Fifty minutes later it is minted again.
    app.travel(49.minutes());
    github::installation_token(77).await;
    http.assert_sent_count(1);
    app.travel(2.minutes());
    github::installation_token(77).await;
    http.assert_sent_count(2);
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_refused_or_empty_token_is_none_and_is_not_kept(app: Application) -> laravel::Result<()> {
    let _ = app;
    for answer in [
        client::response()
            .status(401)
            .json(json!({ "message": "Bad credentials" })),
        client::response().status(200).json(json!({ "token": "" })),
        client::response().status(200).json(json!({ "no_token": true })),
        client::response().status(200).json(json!({ "token": 7 })),
        client::response().status(500),
    ] {
        let http = client::fake().with("api.github.com/*", answer).prevent_stray_requests();
        assert_eq!(github::installation_token(78).await, None);
        http.assert_sent_count(1);
        assert_eq!(cache::get::<String>("gh:install:78").await?, None);
    }
    let _http = client::fake().with("api.github.com/*", client::failed_connection());
    assert_eq!(github::installation_token(78).await, None);

    // A cached value this application cannot decrypt is a miss.
    cache::put("gh:install:79", "ghs_plain_from_php", 50.minutes()).await?;
    let http = client::fake()
        .with("api.github.com/*", json!({ "token": "ghs_fresh" }))
        .prevent_stray_requests();
    assert_eq!(github::installation_token(79).await.as_deref(), Some("ghs_fresh"));
    http.assert_sent_count(1);
    Ok(())
}

#[laravel::test]
async fn without_an_app_nothing_is_asked(_app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();
    assert_eq!(github::installation_token(1).await, None);
    assert!(github::list_repos(1).await.is_empty());
    assert!(github::list_pulls(1, "o", "r").await.is_empty());
    assert!(github::list_branches(1, "o", "r").await.is_empty());
    assert_eq!(github::list_installations().await, None);
    assert_eq!(github::get_pull(1, "o", "r", 1).await, None);
    assert_eq!(github::installation_meta(1).await, InstallationMeta::default());
    http.assert_nothing_sent();
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Lists and their caps.
// ---------------------------------------------------------------------------------------------

fn page_of(request: &Request) -> usize {
    url::Url::parse(request.url())
        .unwrap()
        .query_pairs()
        .find(|(name, _)| name == "page")
        .and_then(|(_, page)| page.parse().ok())
        .expect("a page")
}

fn rows(count: usize, page: usize) -> Vec<Value> {
    (0..count).map(|n| json!({ "id": page * 1000 + n })).collect()
}

/// A fake where the token is minted and `pattern` answers full pages for ever.
fn endless(pattern: &str, wrap: fn(Vec<Value>) -> Value) -> client::HttpFake {
    client::fake()
        .with(
            "api.github.com/app/installations/5/access_tokens",
            json!({ "token": "ghs_t" }),
        )
        .with(pattern, move |request: &Request| wrap(rows(100, page_of(request))))
        .prevent_stray_requests()
}

fn listed(http: &client::HttpFake, path: &str) -> usize {
    http.sent()
        .iter()
        .filter(|request| request.url().contains(path))
        .count()
}

#[laravel::test(app = configured)]
async fn every_list_stops_at_its_page_cap(_app: Application) -> laravel::Result<()> {
    let http = endless("api.github.com/repos/acme/web/pulls*", Value::Array);
    let pulls = github::list_pulls(5, "acme", "web").await;
    assert_eq!((pulls.len(), listed(&http, "/pulls")), (500, github::PULL_PAGES));
    http.assert_sent(|request| {
        request.url().contains("/repos/acme/web/pulls?")
            && ["state=all", "sort=updated", "direction=desc", "per_page=100", "page=1"]
                .iter()
                .all(|pair| request.url().contains(pair))
            && bearer(request) == "ghs_t"
    });
    drop(http);

    let http = endless("api.github.com/repos/acme/web/branches*", Value::Array);
    let branches = github::list_branches(5, "acme", "web").await;
    assert_eq!(
        (branches.len(), listed(&http, "/branches")),
        (1000, github::BRANCH_PAGES)
    );
    drop(http);

    let http = endless(
        "api.github.com/installation/repositories*",
        |rows| json!({ "total_count": 99999, "repositories": rows }),
    );
    let repos = github::list_repos(5).await;
    assert_eq!(
        (repos.len(), listed(&http, "/installation/repositories")),
        (100 * github::REPO_PAGES, github::REPO_PAGES)
    );
    drop(http);

    let http = client::fake()
        .with("api.github.com/app/installations*", |request: &Request| {
            Value::Array(rows(100, page_of(request)))
        })
        .prevent_stray_requests();
    let installations = github::list_installations().await.expect("the app signs");
    assert_eq!(
        (installations.len(), http.sent().len()),
        (500, github::INSTALLATION_PAGES)
    );
    http.assert_sent(|request| signed_by_the_test_key(&bearer(request)));
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_list_stops_at_a_short_page_or_a_refusal_and_keeps_only_objects(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            "api.github.com/app/installations/5/access_tokens",
            json!({ "token": "ghs_t" }),
        )
        .with(
            "api.github.com/repos/acme/web/pulls*",
            |request: &Request| match page_of(request) {
                1 => Value::Array(rows(100, 1)),
                _ => json!([{ "id": 1 }, "text", 7, null, [1], { "id": 2 }]),
            },
        )
        .with(
            "api.github.com/repos/acme/web/branches*",
            client::sequence()
                .push(Value::Array(rows(100, 1)))
                .push(client::response().status(502).json(json!({ "message": "secret body" }))),
        )
        .with(
            "api.github.com/installation/repositories*",
            json!({ "repositories": "none" }),
        )
        .prevent_stray_requests();

    assert_eq!(github::list_pulls(5, "acme", "web").await.len(), 102);
    assert_eq!(listed(&http, "/pulls"), 2);
    assert_eq!(
        github::list_branches(5, "acme", "web").await.len(),
        100,
        "what was read before the refusal"
    );
    assert_eq!(listed(&http, "/branches"), 2);
    assert!(github::list_repos(5).await.is_empty());
    assert_eq!(listed(&http, "/installation/repositories"), 1);
    Ok(())
}

/// PHP puts the owner and the repository name into the path as they are.
#[laravel::test(app = configured)]
async fn an_owner_or_a_repository_name_never_changes_the_path(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            "api.github.com/app/installations/5/access_tokens",
            json!({ "token": "ghs_t" }),
        )
        .with("*", json!([]));
    github::list_pulls(5, "acme/../../app", "web?state=x#frag").await;
    github::list_branches(5, "a.b", "a b").await;
    github::get_pull(5, "acme", "web/../../../user", 9).await;
    let urls: Vec<String> = http
        .sent()
        .iter()
        .map(|request| request.url().to_owned())
        .filter(|url| url.contains("/repos/"))
        .collect();
    assert_eq!(urls.len(), 3);
    assert!(
        urls[0].starts_with("https://api.github.com/repos/acme%2F..%2F..%2Fapp/web%3Fstate%3Dx%23frag/pulls?"),
        "{}",
        urls[0]
    );
    assert!(
        urls[1].starts_with("https://api.github.com/repos/a.b/a%20b/branches?"),
        "{}",
        urls[1]
    );
    assert_eq!(
        urls[2],
        "https://api.github.com/repos/acme/web%2F..%2F..%2F..%2Fuser/pulls/9"
    );

    // A name of dots only cannot be made safe (a client normalises `%2E%2E` as it does `..`), and
    // GitHub has none: nothing is asked.
    let before = http.sent().len();
    for (owner, repo) in [
        ("..", "web"),
        ("acme", ".."),
        (".", "web"),
        ("", "web"),
        ("acme", ""),
        ("...", "x"),
    ] {
        assert!(github::list_pulls(5, owner, repo).await.is_empty());
        assert!(github::list_branches(5, owner, repo).await.is_empty());
        assert_eq!(github::get_pull(5, owner, repo, 1).await, None);
    }
    assert_eq!(http.sent().len(), before);
    Ok(())
}

#[laravel::test(app = configured)]
async fn the_installation_meta_has_phps_defaults(_app: Application) -> laravel::Result<()> {
    let meta = |login: &str, kind: &str, selection: &str| InstallationMeta {
        account_login: Some(login.to_owned()),
        account_type: Some(kind.to_owned()),
        repository_selection: Some(selection.to_owned()),
    };
    let http = client::fake()
        .with(
            "api.github.com/app/installations/5",
            json!({ "account": { "login": "acme", "type": "User" }, "repository_selection": "selected" }),
        )
        .with("api.github.com/app/installations/6", json!({ "id": 6 }))
        .with("api.github.com/app/installations/7", 404)
        .prevent_stray_requests();
    assert_eq!(github::installation_meta(5).await, meta("acme", "User", "selected"));
    assert_eq!(
        github::installation_meta(6).await,
        meta("unknown", "Organization", "all")
    );
    assert_eq!(github::installation_meta(7).await, InstallationMeta::default());
    http.assert_sent(|request| {
        request.url() == "https://api.github.com/app/installations/5" && signed_by_the_test_key(&bearer(request))
    });
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_pull_request_is_read_with_the_installations_token(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with(
            "api.github.com/app/installations/5/access_tokens",
            json!({ "token": "ghs_t" }),
        )
        .with(
            "api.github.com/repos/acme/web/pulls/9",
            json!({ "number": 9, "state": "open" }),
        )
        .with("api.github.com/repos/acme/web/pulls/10", 404)
        .prevent_stray_requests();
    assert_eq!(
        github::get_pull(5, "acme", "web", 9).await,
        Some(json!({ "number": 9, "state": "open" }))
    );
    assert_eq!(github::get_pull(5, "acme", "web", 10).await, None);
    http.assert_sent(|request| request.url().ends_with("/pulls/9") && bearer(request) == "ghs_t");
    Ok(())
}
