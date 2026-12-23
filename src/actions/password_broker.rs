//! Laravel's password broker (`PasswordBroker` over `DatabaseTokenRepository`) on the PHP app's
//! `password_reset_tokens` table: one row per email, the token bcrypt-hashed, expiry and resend
//! throttle from `config/auth.php` (`passwords.users`).
//!
//! The framework's `Passwords<User>` keeps its tokens in the cache instead, so it cannot share the
//! table, or a link, with the PHP app.

use std::time::{Duration, Instant};

use laravel::db;
use laravel::hash::{self, PasswordHash};
use laravel::model::update;
use laravel::time::{Timestamp, ToSpan};

use crate::models::User;
use crate::oauth::tokens;

/// `passwords.users.expire`.
pub const TOKEN_LIFETIME_MINUTES: i64 = 60;

/// `passwords.users.throttle`: a new link only once the last one is this old.
const RESEND_AFTER_SECONDS: i64 = 60;

/// `auth.timebox_duration`: broker calls take at least this long, as in PHP.
const TIMEBOX: Duration = Duration::from_millis(200);

pub const LINK_SENT: &str = "We have emailed your password reset link.";
pub const INVALID_TOKEN: &str = "This password reset token is invalid.";
pub const PASSWORD_RESET: &str = "Your password has been reset.";

/// A new token for the user with `email`, or `None` when there is no such user or their last link
/// is under a minute old.
pub async fn new_token(email: &str) -> laravel::Result<Option<(User, String)>> {
    let Some(user) = User::first_where(User::email.eq(email)).await? else {
        return Ok(None);
    };
    if recently_created(&user).await? {
        return Ok(None);
    }
    let token = create_token(&user).await?;

    Ok(Some((user, token)))
}

/// A token [`validate_reset`] accepted: the user, and the stored row it matched.
pub struct CheckedToken {
    pub user: User,
    hash: String,
}

/// The token a reset may proceed with, or the message of the `email` error. An unknown address gets
/// the answer of a wrong token, after the same bcrypt work (PHP says there is no such user).
pub async fn validate_reset(email: &str, token: &str) -> laravel::Result<Result<CheckedToken, &'static str>> {
    let Some(user) = User::first_where(User::email.eq(email)).await? else {
        hash::make(token).await?;
        return Ok(Err(INVALID_TOKEN));
    };
    match token_row(&user).await? {
        Some((hash, created_at)) if !is_expired(created_at) => {
            if hash::check(token, &hash).await {
                return Ok(Ok(CheckedToken { user, hash }));
            }
        }
        _ => {
            hash::make(token).await?;
        }
    }
    Ok(Err(INVALID_TOKEN))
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

/// Ends what outlives a password: the user's OAuth and personal tokens and any reset link already
/// mailed. Run it in the transaction that changes the password, before the change: a code exchange
/// locks its code before it reads the user row.
pub async fn revoke_access(user: &User) -> laravel::Result<()> {
    tokens::revoke_all_for_user(user.id).await?;
    db::query!("DELETE FROM password_reset_tokens WHERE email = {user.email}")
        .delete()
        .await?;
    Ok(())
}

/// Gives `user` the password `hash` was made from and ends every access they had: their sessions
/// (each is tied to the password), their remember cookies and what [`revoke_access`] ends.
/// Run it in a transaction.
pub async fn set_password(user: &User, hash: &PasswordHash) -> laravel::Result<()> {
    revoke_access(user).await?;
    let mut user = user.clone();
    update!(user {
        password: hash.clone(),
        remember_token: laravel::str::random(60)
    })
    .await?;
    Ok(())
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
