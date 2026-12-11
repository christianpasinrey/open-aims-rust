use laravel::config::Section;

/// PHP's `auth.password_timeout`: how long, in seconds, a password confirmation lasts.
#[derive(Debug, Clone, Section)]
pub struct PasswordConfirmation {
    #[env("AUTH_PASSWORD_TIMEOUT", default = 10800)]
    pub timeout_seconds: i64,
}
