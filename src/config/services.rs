use std::fmt;

use laravel::config::Section;

/// PHP's `services.github`: the OAuth App behind "Sign in with GitHub". Unset or blank credentials
/// mean the feature is off. The callback URL is always `APP_URL/gh/callback`: PHP's
/// `GITHUB_REDIRECT` is not read.
#[derive(Debug, Clone, Section)]
pub struct Github {
    #[env("GITHUB_CLIENT_ID")]
    pub client_id: Option<String>,
    #[env("GITHUB_CLIENT_SECRET")]
    pub client_secret: Option<String>,
}

impl Github {
    /// The client id, when set (PHP's `redirect` checks only this).
    pub fn client_id(&self) -> Option<&str> {
        self.client_id.as_deref().filter(|value| !value.is_empty())
    }

    /// Both credentials, when set.
    pub fn credentials(&self) -> Option<(&str, &str)> {
        let secret = self.client_secret.as_deref().filter(|value| !value.is_empty())?;
        Some((self.client_id()?, secret))
    }
}

/// PHP's `services.github_app`: the GitHub App behind installations, the webhook and pull request
/// links (Phase 5). Blank variables are unset. PHP's `team_repo_map` (`GITHUB_APP_REPO_LAM`) is not
/// read: the team to repository map comes from the current workspace's teams only (D89).
///
/// `client_id` and `client_secret` are declared by PHP for a user-to-server flow it never built;
/// D84 uses them, when set, to check an installation through the installing user's token.
#[derive(Clone, Section)]
pub struct GithubApp {
    #[env("GITHUB_APP_ID")]
    pub app_id: Option<String>,
    #[env("GITHUB_APP_NAME")]
    pub app_name: Option<String>,
    #[env("GITHUB_APP_CLIENT_ID")]
    pub client_id: Option<String>,
    #[env("GITHUB_APP_CLIENT_SECRET")]
    pub client_secret: Option<String>,
    #[env("GITHUB_APP_WEBHOOK_SECRET")]
    pub webhook_secret: Option<String>,
    /// An inline PEM, which wins over the file (PHP normalises its `\n` and `\r\n`).
    #[env("GITHUB_APP_PRIVATE_KEY")]
    pub private_key: Option<String>,
    /// The PEM file, relative to the base path unless absolute.
    #[env("GITHUB_APP_PRIVATE_KEY_PATH", default = "storage/keys/github-app.pem")]
    pub private_key_path: String,
    #[env("GITHUB_APP_INSTALL_URL")]
    pub install_url: Option<String>,
}

/// PHP's `services.telegram`: the bot that posts each workspace's digest (Phase 5). Without a token
/// nothing is posted. PHP's global `channel` (`TELEGRAM_AIMS_CHAT_ID`) is not read: a workspace
/// posts only to its own chat (D92).
#[derive(Clone, Section)]
pub struct Telegram {
    /// The bot token, which Telegram's API puts in the request path: never log that URL.
    #[env("TELEGRAM_BOT_TOKEN")]
    pub token: Option<String>,
    /// Seconds a batch waits after its latest event.
    #[env("TELEGRAM_BATCH_WINDOW", default = 60)]
    pub batch_window: u64,
    /// The most seconds a batch waits after its first event.
    #[env("TELEGRAM_BATCH_MAX_WAIT", default = 300)]
    pub batch_max_wait: u64,
}

/// What `Debug` prints in place of a secret that is set.
const REDACTED: &str = "[redacted]";

/// `Some("[redacted]")` for a secret that is set, `None` otherwise.
fn redacted(secret: &Option<String>) -> Option<&'static str> {
    secret.as_ref().map(|_| REDACTED)
}

impl fmt::Debug for GithubApp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GithubApp")
            .field("app_id", &self.app_id)
            .field("app_name", &self.app_name)
            .field("client_id", &self.client_id)
            .field("client_secret", &redacted(&self.client_secret))
            .field("webhook_secret", &redacted(&self.webhook_secret))
            .field("private_key", &redacted(&self.private_key))
            .field("private_key_path", &self.private_key_path)
            .field("install_url", &self.install_url)
            .finish()
    }
}

impl fmt::Debug for Telegram {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Telegram")
            .field("token", &redacted(&self.token))
            .field("batch_window", &self.batch_window)
            .field("batch_max_wait", &self.batch_max_wait)
            .finish()
    }
}
