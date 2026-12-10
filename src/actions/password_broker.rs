//! Laravel's password broker (`PasswordBroker` over `DatabaseTokenRepository`) on the PHP app's
//! `password_reset_tokens` table: one row per email, the token bcrypt-hashed, expiry and resend
//! throttle from `config/auth.php` (`passwords.users`).
//!
//! The framework's `Passwords<User>` keeps its tokens in the cache instead, so it cannot share the
//! table, or a link, with the PHP app.

use std::time::{Duration, Instant};

use laravel::db;
use laravel::hash;
use laravel::time::{Timestamp, ToSpan};

use crate::models::User;

/// `passwords.users.expire`.
pub const TOKEN_LIFETIME_MINUTES: i64 = 60;

/// `passwords.users.throttle`: a new link only once the last one is this old.
const RESEND_AFTER_SECONDS: i64 = 60;

/// `auth.timebox_duration`: broker calls take at least this long, as in PHP.
const TIMEBOX: Duration = Duration::from_millis(200);

/// What became of a request for a reset link, with Laravel's `passwords.*` message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStatus {
    Sent,
    InvalidUser,
    Throttled,
}

impl LinkStatus {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Sent => "We have emailed your password reset link.",
            Self::InvalidUser => INVALID_USER,
            Self::Throttled => "Please wait before retrying.",
        }
    }
}

pub const INVALID_USER: &str = "We can't find a user with that email address.";
pub const INVALID_TOKEN: &str = "This password reset token is invalid.";
pub const PASSWORD_RESET: &str = "Your password has been reset.";

/// Creates a token for the user with `email` and hands it to `send`, unless there is no such user
/// or their last link is under a minute old.
pub async fn send_reset_link<F>(email: &str, send: F) -> laravel::Result<LinkStatus>
where
    F: AsyncFnOnce(&User, &str) -> laravel::Result<()>,
{
    let timebox = Timebox::start();
    let status = async {
        let Some(user) = User::first_where(User::email.eq(email)).await? else {
            return Ok(LinkStatus::InvalidUser);
        };
        if recently_created(&user).await? {
            return Ok(LinkStatus::Throttled);
        }
        let token = create_token(&user).await?;
        send(&user, &token).await?;
        Ok(LinkStatus::Sent)
    }
    .await;
    timebox.finish().await;
    status
}

/// A token [`validate_reset`] accepted: the user, and the stored row it matched.
pub struct CheckedToken {
    pub user: User,
    hash: String,
}

/// The token a reset may proceed with, or the message of the `email` error PHP answers with.
pub async fn validate_reset(email: &str, token: &str) -> laravel::Result<Result<CheckedToken, &'static str>> {
    let Some(user) = User::first_where(User::email.eq(email)).await? else {
        return Ok(Err(INVALID_USER));
    };
    match token_row(&user).await? {
        Some((hash, created_at)) if !is_expired(created_at) && hash::check(token, &hash).await => {
            Ok(Ok(CheckedToken { user, hash }))
        }
        _ => Ok(Err(INVALID_TOKEN)),
    }
}

/// Deletes the row `checked` matched; `false` when it is gone or was replaced since (a concurrent
/// reset used it, or a new link was requested), so only one reset can follow one check.
pub async fn claim_token(checked: &CheckedToken) -> laravel::Result<bool> {
    let deleted =
        db::query!("DELETE FROM password_reset_tokens WHERE email = {checked.user.email} AND token = {checked.hash}")
            .delete()
            .await?;
    Ok(deleted > 0)
}

/// PHP's `Timebox`: the call takes at least [`TIMEBOX`] unless it returns early.
pub struct Timebox(Instant);

impl Timebox {
    pub fn start() -> Self {
        Self(Instant::now())
    }

    pub async fn finish(self) {
        if let Some(remaining) = TIMEBOX.checked_sub(self.0.elapsed()) {
            tokio::time::sleep(remaining).await;
        }
    }
}

/// Replaces the user's token with a new one: 64 hex characters, stored as a bcrypt hash.
///
/// One upsert on the `email` primary key, where PHP deletes then inserts: two first requests at
/// once can't deadlock or collide on the key, and the last one's token wins...
async fn create_token(user: &User) -> laravel::Result<String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)?;
    let token = hex::encode(bytes);
    let hashed = hash::make(&token).await?;
    let hashed = hashed.as_str();
    let now = laravel::now().timestamp();

    db::query!(
        "INSERT INTO password_reset_tokens (email, token, created_at) VALUES ({user.email}, {hashed}, {now}) \
         AS new ON DUPLICATE KEY UPDATE token = new.token, created_at = new.created_at"
    )
    .statement()
    .await?;

    Ok(token)
}

async fn recently_created(user: &User) -> laravel::Result<bool> {
    Ok(token_row(user)
        .await?
        .is_some_and(|(_, created_at)| created_at + RESEND_AFTER_SECONDS.seconds() > laravel::now().timestamp()))
}

async fn token_row(user: &User) -> laravel::Result<Option<(String, Timestamp)>> {
    let row = db::query!("SELECT token, created_at FROM password_reset_tokens WHERE email = {user.email}")
        .select_one()
        .await?;
    let Some(row) = row else { return Ok(None) };
    let Some(created_at) = row.try_get::<Option<Timestamp>>("created_at")? else {
        return Ok(None);
    };

    Ok(Some((row.try_get("token")?, created_at)))
}

fn is_expired(created_at: Timestamp) -> bool {
    created_at + TOKEN_LIFETIME_MINUTES.minutes() < laravel::now().timestamp()
}
