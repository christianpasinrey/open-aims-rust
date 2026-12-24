//! PHP's `GithubAppService`: the App's REST calls, installation tokens, the install URL and the
//! webhook signature check.
//!
//! No call fails the caller: a refusal or a missing answer gives `None` or what was read so far,
//! logged by status only (PHP logs GitHub's body too). Every call has a time limit (PHP sets none)
//! and every list a page cap. The team to repository map of PHP's service is not here: it is read
//! through the door, for the current workspace only (D89).

use hmac::{Hmac, KeyInit, Mac};
use laravel::cache;
use laravel::crypt;
use laravel::http::client;
use laravel::prelude::*;
use serde_json::Value;
use sha2::Sha256;
use subtle::ConstantTimeEq;

use super::jwt::{app_id, app_jwt, key_pair, private_key_pem};
use crate::config::services::GithubApp;

const API: &str = "https://api.github.com";
const ACCEPT: &str = "application/vnd.github+json";
const VERSION: &str = "2022-11-28";
const USER_AGENT: &str = "aims-github-app";

/// Seconds one call may take.
const TIMEOUT_SECONDS: i64 = 10;

/// GitHub's installation tokens live an hour; PHP keeps one fifty minutes.
const TOKEN_MINUTES: i64 = 50;

const PER_PAGE: usize = 100;
/// PHP's page caps: installations 5, pull requests 5, branches 10. Its repository list has none
/// (it stops at a short page); 50 pages is the cap here.
pub const INSTALLATION_PAGES: usize = 5;
pub const PULL_PAGES: usize = 5;
pub const BRANCH_PAGES: usize = 10;
pub const REPO_PAGES: usize = 50;
/// GitHub lists the first 3000 files of a pull request.
const FILE_PAGES: usize = 30;

fn config() -> GithubApp {
    laravel::config().section::<GithubApp>().clone()
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

/// PHP's `isConfigured`: an App id and a private key that can sign.
pub fn is_configured() -> bool {
    let config = config();
    app_id(&config).is_some() && private_key_pem(&config).as_deref().and_then(key_pair).is_some()
}

/// PHP's `appName`.
pub fn app_name() -> String {
    config().app_name.unwrap_or_default()
}

/// PHP's `installUrl`: the configured URL, or the App's installation page, or GitHub's App
/// directory; `state` is appended as PHP's `urlencode` writes it.
pub fn install_url(state: Option<&str>) -> String {
    let config = config();
    let mut url = match config.install_url.filter(|url| !url.is_empty()) {
        Some(url) => url,
        None => match config.app_name.as_deref().filter(|name| !name.is_empty()) {
            Some(name) => format!("https://github.com/apps/{name}/installations/new"),
            None => "https://github.com/apps".to_owned(),
        },
    };
    if let Some(state) = state.filter(|state| !state.is_empty()) {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str("state=");
        url.push_str(&urlencode(state));
    }
    url
}

/// PHP's `urlencode`: letters, digits and `-_.` stay, a space is `+`, the rest is `%XX`.
fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(char::from(byte)),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// `/repos/{owner}/{repo}` with both names percent-encoded: a name from a payload or a stored row
/// never adds a segment, a query or a fragment to the URL (PHP interpolates it raw). `None` for a
/// name that is empty or dots only: no encoding keeps `..` from walking the path (a client
/// normalises `%2E%2E` too), and GitHub has no such owner or repository.
fn repo_url(owner: &str, repo: &str) -> Option<String> {
    let named = |name: &str| !name.is_empty() && !name.bytes().all(|byte| byte == b'.');
    (named(owner) && named(repo)).then(|| format!("{API}/repos/{}/{}", segment(owner), segment(repo)))
}

fn segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(char::from(byte)),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// PHP's `verifyWebhook`: `signature` is `sha256=` and the hex HMAC-SHA256 of `body` under
/// `secret`, compared in constant time. An empty secret or signature never verifies.
pub fn verify_webhook(signature: &str, body: &[u8], secret: &str) -> bool {
    if secret.is_empty() || signature.is_empty() {
        return false;
    }
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    let expected = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
    expected.as_bytes().ct_eq(signature.as_bytes()).into()
}

fn request(url: String, bearer: &str) -> client::PendingRequest {
    client::get(url)
        .header("accept", ACCEPT)
        .header("x-github-api-version", VERSION)
        .header("user-agent", USER_AGENT)
        .token(bearer)
        .timeout(TIMEOUT_SECONDS.seconds())
}

/// The JSON of a successful answer, or `None` (logged by status, never by body).
async fn answer(call: &'static str, request: client::PendingRequest) -> Option<Value> {
    match request.await {
        Ok(response) if response.status().is_success() => response.json().ok(),
        Ok(response) => {
            tracing::warn!(call, status = response.status().as_u16(), "github-app call refused");
            None
        }
        Err(_) => {
            tracing::warn!(call, "github-app call got no answer");
            None
        }
    }
}

fn token_key(installation_id: u64) -> String {
    format!("gh:install:{installation_id}")
}

/// PHP's `installationToken`: the installation's access token, minted with the App's JWT and kept
/// fifty minutes. D94: the cache holds it encrypted (PHP keeps it in the clear); a value that
/// cannot be decrypted is a miss.
pub async fn installation_token(installation_id: u64) -> Option<String> {
    let key = token_key(installation_id);
    if let Ok(Some(stored)) = cache::get::<String>(&key).await
        && let Ok(token) = crypt::decrypt_string(&stored)
        && !token.is_empty()
    {
        return Some(token);
    }
    let jwt = app_jwt(&config(), now())?;
    let minted = answer(
        "installation token",
        client::post(format!("{API}/app/installations/{installation_id}/access_tokens"))
            .header("accept", ACCEPT)
            .header("x-github-api-version", VERSION)
            .header("user-agent", USER_AGENT)
            .token(&jwt)
            .timeout(TIMEOUT_SECONDS.seconds()),
    )
    .await?;
    let token = minted
        .get("token")?
        .as_str()
        .filter(|token| !token.is_empty())?
        .to_owned();
    if let Ok(sealed) = crypt::encrypt_string(&token) {
        let _ = cache::put(&key, sealed, TOKEN_MINUTES.minutes()).await;
    }
    Some(token)
}

/// The objects of the pages of a list, until a short page, a refusal or `pages` pages. `items`
/// picks the array out of one answer.
async fn pages(
    call: &'static str,
    url: &str,
    bearer: &str,
    query: &[(&str, &str)],
    pages: usize,
    items: fn(Value) -> Vec<Value>,
) -> Vec<Value> {
    let mut all = Vec::new();
    for page in 1..=pages {
        // The query is written into the URL: every name and value here is a fixed ASCII word or a
        // number (and the arch test reads a `.query(..)` with a built argument as SQL).
        let mut paged = format!("{url}?per_page={PER_PAGE}&page={page}");
        for (name, value) in query {
            paged.push_str(&format!("&{name}={value}"));
        }
        let Some(body) = answer(call, request(paged, bearer)).await else {
            break;
        };
        let batch = items(body);
        let full = batch.len() == PER_PAGE;
        all.extend(batch.into_iter().filter(Value::is_object));
        if !full {
            break;
        }
    }
    all
}

fn array(body: Value) -> Vec<Value> {
    match body {
        Value::Array(items) => items,
        _ => Vec::new(),
    }
}

fn repositories(mut body: Value) -> Vec<Value> {
    array(body.get_mut("repositories").map(Value::take).unwrap_or_default())
}

/// PHP's `listRepos`: the repositories the installation can see.
pub async fn list_repos(installation_id: u64) -> Vec<Value> {
    let Some(token) = installation_token(installation_id).await else {
        return Vec::new();
    };
    let url = format!("{API}/installation/repositories");
    pages("list repositories", &url, &token, &[], REPO_PAGES, repositories).await
}

/// PHP's `listOpenPulls`: despite the name, pull requests in every state, latest update first.
pub async fn list_pulls(installation_id: u64, owner: &str, repo: &str) -> Vec<Value> {
    let Some(repo_url) = repo_url(owner, repo) else {
        return Vec::new();
    };
    let Some(token) = installation_token(installation_id).await else {
        return Vec::new();
    };
    let url = format!("{repo_url}/pulls");
    let query = [("state", "all"), ("sort", "updated"), ("direction", "desc")];
    pages("list pull requests", &url, &token, &query, PULL_PAGES, array).await
}

/// PHP's `listBranches`.
pub async fn list_branches(installation_id: u64, owner: &str, repo: &str) -> Vec<Value> {
    let Some(repo_url) = repo_url(owner, repo) else {
        return Vec::new();
    };
    let Some(token) = installation_token(installation_id).await else {
        return Vec::new();
    };
    let url = format!("{repo_url}/branches");
    pages("list branches", &url, &token, &[], BRANCH_PAGES, array).await
}

/// PHP's `listInstallations`: every installation of the App, or `None` when the App cannot sign.
pub async fn list_installations() -> Option<Vec<Value>> {
    let jwt = app_jwt(&config(), now())?;
    let url = format!("{API}/app/installations");
    Some(pages("list installations", &url, &jwt, &[], INSTALLATION_PAGES, array).await)
}

/// PHP's `getPull`.
pub async fn get_pull(installation_id: u64, owner: &str, repo: &str, number: u64) -> Option<Value> {
    let url = format!("{}/pulls/{number}", repo_url(owner, repo)?);
    let token = installation_token(installation_id).await?;
    answer("get pull request", request(url, &token))
        .await
        .filter(|pull| pull.is_object() || pull.is_array())
}

pub struct PullFiles {
    pub files: Vec<Value>,
    /// Some are missing: there are more than GitHub lists, or a later page failed.
    pub truncated: bool,
}

/// The files a pull request touches; `None` when GitHub answers nothing.
pub async fn list_pull_files(installation_id: u64, owner: &str, repo: &str, number: u32) -> Option<PullFiles> {
    let url = format!("{}/pulls/{number}/files", repo_url(owner, repo)?);
    let token = installation_token(installation_id).await?;
    let mut files = Vec::new();
    for page in 1..=FILE_PAGES {
        let paged = format!("{url}?per_page={PER_PAGE}&page={page}");
        let Some(body) = answer("list pull request files", request(paged, &token)).await else {
            return (page > 1).then_some(PullFiles { files, truncated: true });
        };
        let batch = array(body);
        let last = batch.len() < PER_PAGE;
        files.extend(batch);
        if last {
            return Some(PullFiles {
                files,
                truncated: false,
            });
        }
    }
    Some(PullFiles { files, truncated: true })
}

/// What GitHub says of an installation (PHP's `fetchInstallationMeta`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstallationMeta {
    pub account_login: Option<String>,
    pub account_type: Option<String>,
    pub repository_selection: Option<String>,
}

/// The installation's account and repository selection, with PHP's defaults for a field GitHub
/// leaves out (`unknown`, `Organization`, `all`); all `None` when the App cannot sign or GitHub
/// refuses.
pub async fn installation_meta(installation_id: u64) -> InstallationMeta {
    let Some(jwt) = app_jwt(&config(), now()) else {
        return InstallationMeta::default();
    };
    let url = format!("{API}/app/installations/{installation_id}");
    let Some(body) = answer("installation", request(url, &jwt)).await else {
        return InstallationMeta::default();
    };
    let text = |value: Option<&Value>, default: &str| {
        Some(match value {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(number)) => number.to_string(),
            Some(Value::Bool(true)) => "1".to_owned(),
            Some(Value::Bool(false)) => String::new(),
            _ => default.to_owned(),
        })
    };
    let account = body.get("account");
    InstallationMeta {
        account_login: text(account.and_then(|account| account.get("login")), "unknown"),
        account_type: text(account.and_then(|account| account.get("type")), "Organization"),
        repository_selection: text(body.get("repository_selection"), "all"),
    }
}

/// D84/D109/D110: whether the GitHub user who came back from the install page with `code` may
/// attach the installation: GitHub, asked with that user's own token, must list the installation
/// among those the user sees (`GET /user/installations`) AND say the user administers the account
/// it is installed on: the user is that account (`GET /user`) or an active admin of that
/// organization (`GET /user/memberships/orgs/{org}`). Seeing an installation is not enough: every
/// member of an organization with access to one repository sees it.
///
/// `None` when the App has no OAuth client configured, so the questions cannot be asked;
/// `Some(false)` for a code GitHub refuses, or when any answer is missing or says no.
pub async fn installer_administers(
    code: &str,
    installation_id: u64,
    account_login: &str,
    account_type: &str,
) -> Option<bool> {
    let config = config();
    let client_id = config.client_id.filter(|id| !id.is_empty())?;
    let client_secret = config.client_secret.filter(|secret| !secret.is_empty())?;
    if code.is_empty() || account_login.is_empty() {
        return Some(false);
    }
    let exchanged = answer(
        "installer token",
        client::post("https://github.com/login/oauth/access_token")
            .accept_json()
            .form([
                ("client_id", client_id.as_str()),
                ("client_secret", client_secret.as_str()),
                ("code", code),
            ])
            .timeout(TIMEOUT_SECONDS.seconds()),
    )
    .await;
    let Some(token) = exchanged
        .as_ref()
        .and_then(|body| body.get("access_token"))
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
    else {
        return Some(false);
    };
    let url = format!("{API}/user/installations");
    let seen = pages(
        "installer installations",
        &url,
        token,
        &[],
        INSTALLATION_PAGES,
        |mut body| array(body.get_mut("installations").map(Value::take).unwrap_or_default()),
    )
    .await;
    if !seen
        .iter()
        .any(|installation| installation.get("id").and_then(Value::as_u64) == Some(installation_id))
    {
        return Some(false);
    }
    let text_of = |body: &Option<Value>, key: &str| {
        body.as_ref()
            .and_then(|body| body.get(key))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    if account_type == "User" {
        let user = answer("installer", request(format!("{API}/user"), token)).await;
        return Some(text_of(&user, "login").is_some_and(|login| login.eq_ignore_ascii_case(account_login)));
    }
    let membership = answer(
        "installer membership",
        request(format!("{API}/user/memberships/orgs/{}", segment(account_login)), token),
    )
    .await;
    Some(
        text_of(&membership, "state").as_deref() == Some("active")
            && text_of(&membership, "role").as_deref() == Some("admin"),
    )
}
