//! GitHub's OAuth web flow, as Socialite's `GithubProvider` drives it: the authorize URL, the code
//! exchange, the profile and the account's verified primary email.
//!
//! Every call goes through the framework's HTTP client (faked in tests) with its own timeouts. The
//! access token lives in these functions only: it is never stored, logged or put in a response.

use laravel::http::client;
use laravel::time::ToSpan;
use serde::Deserialize;
use subtle::ConstantTimeEq;

use crate::config::services::Github;

pub const CALLBACK_PATH: &str = "/gh/callback";
const AUTHORIZE_URL: &str = "https://github.com/login/oauth/authorize";
const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const API: &str = "https://api.github.com";
/// Socialite's default scope first, then the ones the controller adds.
const SCOPES: &str = "user:email,read:user,read:org";
const STATE_LENGTH: usize = 40;

/// Why the exchange with GitHub did not give a profile. The text is shown to the visitor, so it
/// says what failed and nothing GitHub (or the HTTP client) said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    InvalidState,
    NotConfigured,
    Token,
    Profile,
}

impl Failure {
    /// PHP's message with its `Detail`, which is a fixed phrase here instead of the exception's.
    pub fn message(self) -> String {
        let detail = match self {
            Self::InvalidState => "invalid state",
            Self::NotConfigured => "no OAuth App credentials",
            Self::Token => "GitHub did not accept the authorization code",
            Self::Profile => "GitHub did not return the account",
        };
        format!(
            "GitHub authentication failed. Verify GITHUB_CLIENT_ID, GITHUB_CLIENT_SECRET and that the registered callback URL matches your APP_URL. (Detail: {detail})"
        )
    }
}

/// What the controller uses of Socialite's user.
#[derive(Debug, Clone)]
pub struct Profile {
    pub id: String,
    pub login: Option<String>,
    pub avatar: Option<String>,
    /// The primary email, only if GitHub has verified it.
    pub email: Option<String>,
}

/// A new per-attempt state: Socialite's 40 random characters.
pub fn new_state() -> String {
    laravel::str::random(STATE_LENGTH)
}

/// Whether the state the callback carries is the one this session started with. Compared in
/// constant time; a missing or empty side never matches.
pub fn state_matches(expected: Option<&str>, given: Option<&str>) -> bool {
    match (expected, given) {
        (Some(expected), Some(given)) if !expected.is_empty() && !given.is_empty() => {
            expected.as_bytes().ct_eq(given.as_bytes()).into()
        }
        _ => false,
    }
}

/// The callback URL on `APP_URL`, never on the request's host (see `password_reset_link`).
/// `None` unless `APP_URL` is an absolute http(s) URL: GitHub is never sent a relative callback.
pub fn callback_url() -> Option<String> {
    let config = laravel::config();
    let base = config.app.url.trim_end_matches('/');
    let url = url::Url::parse(base).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }

    Some(format!("{base}{CALLBACK_PATH}"))
}

/// GitHub's authorize URL, with Socialite's parameters in its order.
pub fn authorize_url(client_id: &str, state: &str) -> laravel::Result<Option<String>> {
    let Some(callback) = callback_url() else {
        return Ok(None);
    };
    let url = url::Url::parse_with_params(
        AUTHORIZE_URL,
        [
            ("client_id", client_id),
            ("redirect_uri", callback.as_str()),
            ("scope", SCOPES),
            ("response_type", "code"),
            ("state", state),
        ],
    )?;

    Ok(Some(url.into()))
}

/// Exchanges the authorization code and reads the account behind it.
pub async fn profile(github: &Github, code: &str) -> Result<Profile, Failure> {
    let (client_id, client_secret) = github.credentials().ok_or(Failure::NotConfigured)?;
    let callback = callback_url().ok_or(Failure::NotConfigured)?;
    let token = access_token(client_id, client_secret, code, &callback)
        .await
        .ok_or(Failure::Token)?;

    let user = api_get::<UserResponse>("/user", &token).await.ok_or(Failure::Profile)?;
    let id = user.id.ok_or(Failure::Profile)?.to_string();

    // Socialite swallows a failure here: the sign-in goes on without an email.
    let email = api_get::<Vec<EmailResponse>>("/user/emails", &token)
        .await
        .and_then(|emails| emails.into_iter().find(|email| email.primary && email.verified))
        .map(|email| email.email);

    Ok(Profile {
        id,
        login: user.login,
        avatar: user.avatar_url,
        email,
    })
}

async fn access_token(client_id: &str, client_secret: &str, code: &str, callback: &str) -> Option<String> {
    let response = client::post(TOKEN_URL)
        .accept_json()
        .form([
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code", code),
            ("redirect_uri", callback),
        ])
        .timeout(10.seconds())
        .ensure_successful()
        .await
        .map_err(|error| warn("token exchange", &error))
        .ok()?;

    // GitHub answers `200` with `{"error": ...}` for a bad or reused code.
    let body: TokenResponse = response.json().ok()?;
    body.access_token.filter(|token| !token.is_empty())
}

async fn api_get<T: serde::de::DeserializeOwned>(path: &str, token: &str) -> Option<T> {
    client::get(format!("{API}{path}"))
        .header("accept", "application/vnd.github.v3+json")
        .token(token)
        .timeout(10.seconds())
        .ensure_successful()
        .await
        .map_err(|error| warn(path, &error))
        .ok()?
        .json()
        .ok()
}

/// Logs which step failed and how, not what GitHub said: a response body can hold account data.
fn warn(step: &str, error: &client::Error) {
    let kind = match error {
        client::Error::Connection(_) => "connection",
        client::Error::Status(_) => "status",
        client::Error::Decode(_) => "decode",
        client::Error::Invalid(_) => "invalid",
        _ => "other",
    };
    tracing::warn!(step, kind, "GitHub OAuth call failed");
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct UserResponse {
    id: Option<u64>,
    login: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct EmailResponse {
    email: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    verified: bool,
}
