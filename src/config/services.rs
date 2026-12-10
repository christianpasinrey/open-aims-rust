use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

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
