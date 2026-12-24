//! Issuing, rotating and revoking codes and tokens. Plaintext values exist only in the response
//! that hands them out; the database holds their SHA-256, and every lookup goes by that hash.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::db::{self, Condition};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use super::models::{AccessToken, AuthCode, OAuthClient, RefreshToken};
use super::{ErrorKind, OAuthError, SCOPE, personal_tokens, pkce};
use crate::models::User;

pub const CODE_LIFETIME_MINUTES: i64 = 10;
pub const ACCESS_TOKEN_LIFETIME_SECONDS: i64 = 3600;
pub const REFRESH_TOKEN_LIFETIME_DAYS: i64 = 30;

/// Lock order is refresh token, then access token, everywhere; a deadlock with another session
/// (an InnoDB gap lock, say) is still retried rather than surfaced as a 500.
pub(super) const DEADLOCK_ATTEMPTS: u32 = 3;

/// 32 bytes from the operating system's CSPRNG, base64url without padding.
pub fn generate() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("the operating system couldn't provide random bytes");

    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn hash(secret: &str) -> String {
    hex::encode(Sha256::digest(secret.as_bytes()))
}

/// A freshly issued pair, the only place the plaintext values exist.
pub struct Issued {
    pub access_token: String,
    pub refresh_token: String,
}

/// Who asked for the tokens, kept on each access token as PHP's `oauth_client_metadata` kept it.
pub struct Requester {
    pub user_agent: Option<String>,
    pub ip: String,
}

/// What the consent screen approved: the code is bound to all of it.
pub struct Approval<'a> {
    pub client: &'a OAuthClient,
    pub user_id: u64,
    pub redirect_uri: &'a str,
    pub code_challenge: &'a str,
}

pub async fn create_code(approval: Approval<'_>) -> laravel::Result<String> {
    let code = generate();
    let now = laravel::now();

    create!(AuthCode {
        code_hash: hash(&code),
        client_id: approval.client.id.clone(),
        user_id: approval.user_id,
        redirect_uri: approval.redirect_uri,
        scope: SCOPE,
        code_challenge: approval.code_challenge,
        expires_at: now.plus(CODE_LIFETIME_MINUTES.minutes()),
        created_at: now,
    })
    .await?;

    Ok(code)
}

pub struct CodeExchange<'a> {
    pub client_id: &'a str,
    pub code: &'a str,
    pub redirect_uri: &'a str,
    pub code_verifier: &'a str,
}

/// Redeems an authorization code once. A second redemption is treated as a stolen code: it
/// revokes every token issued from the first one (RFC 9700 section 4.2.4). A failed check spends
/// nothing, so a mistyped request cannot lock the legitimate client out.
pub async fn exchange_code(
    exchange: CodeExchange<'_>,
    requester: Requester,
) -> laravel::Result<Result<Issued, OAuthError>> {
    let invalid = ErrorKind::InvalidGrant.with("The authorization code is invalid.");
    let (exchange, requester) = (&exchange, &requester);

    db::transaction_with_attempts(DEADLOCK_ATTEMPTS, async |_| {
        let invalid = invalid.clone();
        let Some(code) = AuthCode::first_where(AuthCode::code_hash.eq(hash(exchange.code))).await? else {
            return Ok(Err(invalid));
        };
        if code.used_at.is_some() {
            revoke_family(code.id).await?;
            return Ok(Err(invalid));
        }
        let still_valid = code.client_id == exchange.client_id
            && code.redirect_uri == exchange.redirect_uri
            && code.expires_at > laravel::now().timestamp()
            && pkce::verify(exchange.code_verifier, &code.code_challenge);
        if !still_valid || !is_active_client(&code.client_id).await? {
            return Ok(Err(invalid));
        }

        let claimed = update!(
            AuthCode::query().filter(AuthCode::id.eq(code.id) & AuthCode::used_at.is_null()) {
                used_at: laravel::now(),
            }
        )
        .await?;
        if claimed != 1 {
            revoke_family(code.id).await?;
            return Ok(Err(invalid));
        }

        Ok(Ok(issue(&code, requester).await?))
    })
    .await
}

/// Rotates a refresh token. Presenting one that was already rotated or revoked is treated as
/// theft and revokes its whole family.
pub async fn refresh(
    client_id: &str,
    refresh_token: &str,
    requester: Requester,
) -> laravel::Result<Result<Issued, OAuthError>> {
    let invalid = ErrorKind::InvalidGrant.with("The refresh token is invalid.");
    let requester = &requester;

    db::transaction_with_attempts(DEADLOCK_ATTEMPTS, async |_| {
        let invalid = invalid.clone();
        let Some(token) = RefreshToken::first_where(RefreshToken::token_hash.eq(hash(refresh_token))).await? else {
            return Ok(Err(invalid));
        };
        if token.client_id != client_id {
            return Ok(Err(invalid));
        }
        if token.revoked_at.is_some() {
            revoke_family(token.auth_code_id).await?;
            return Ok(Err(invalid));
        }
        if token.expires_at <= laravel::now().timestamp() || !is_active_client(&token.client_id).await? {
            return Ok(Err(invalid));
        }

        let rotated = update!(
            RefreshToken::query().filter(RefreshToken::id.eq(token.id) & RefreshToken::revoked_at.is_null()) {
                revoked_at: laravel::now(),
            }
        )
        .await?;
        if rotated != 1 {
            revoke_family(token.auth_code_id).await?;
            return Ok(Err(invalid));
        }
        update!(AccessToken::query().filter(AccessToken::id.eq(token.access_token_id) & AccessToken::revoked_at.is_null()) {
            revoked_at: laravel::now(),
        })
        .await?;

        let code = AuthCode::find_or_fail(token.auth_code_id).await?;
        Ok(Ok(issue(&code, requester).await?))
    })
    .await
}

/// RFC 7009: revokes `token` if `client_id` owns it. An access token goes alone; a refresh token
/// takes its family with it. Unknown tokens, and other clients' tokens, are silently ignored.
pub async fn revoke(client_id: &str, token: &str) -> laravel::Result<()> {
    let token_hash = hash(token);

    if let Some(access) = AccessToken::first_where(AccessToken::token_hash.eq(&token_hash)).await?
        && access.client_id == client_id
    {
        update!(AccessToken::query().filter(AccessToken::id.eq(access.id) & AccessToken::revoked_at.is_null()) {
            revoked_at: laravel::now(),
        })
        .await?;
    }

    if let Some(refresh) = RefreshToken::first_where(RefreshToken::token_hash.eq(&token_hash)).await?
        && refresh.client_id == client_id
    {
        revoke_family(refresh.auth_code_id).await?;
    }

    Ok(())
}

/// The user a bearer token stands for: an unrevoked, unexpired access token with scope `mcp`, or a
/// personal token.
pub async fn user_for(bearer: &str) -> laravel::Result<Option<User>> {
    let token = AccessToken::first_where(
        AccessToken::token_hash.eq(hash(bearer))
            & AccessToken::revoked_at.is_null()
            & AccessToken::expires_at.gt(laravel::now().timestamp())
            & AccessToken::scope.eq(SCOPE),
    )
    .await?;
    let user_id = match token {
        Some(token) if !is_active_client(&token.client_id).await? => None,
        Some(token) => Some(token.user_id),
        None => personal_tokens::user_id_for(bearer).await?,
    };

    match user_id {
        // Neither a disabled account nor a client's contact, who gets no token in the first place.
        Some(user_id) => Ok(User::find(user_id)
            .await?
            .filter(|user| user.disabled_at.is_none() && user.client_id.is_none())),
        None => Ok(None),
    }
}

async fn issue(code: &AuthCode, requester: &Requester) -> laravel::Result<Issued> {
    let access_token = generate();
    let refresh_token = generate();
    let now = laravel::now();

    let access = create!(AccessToken {
        token_hash: hash(&access_token),
        auth_code_id: code.id,
        client_id: code.client_id.clone(),
        user_id: code.user_id,
        scope: code.scope.clone(),
        user_agent: requester.user_agent.clone(),
        ip: requester.ip.clone(),
        expires_at: now.plus(ACCESS_TOKEN_LIFETIME_SECONDS.seconds()),
    })
    .await?;
    create!(RefreshToken {
        token_hash: hash(&refresh_token),
        auth_code_id: code.id,
        access_token_id: access.id,
        client_id: code.client_id.clone(),
        user_id: code.user_id,
        scope: code.scope.clone(),
        expires_at: now.plus(REFRESH_TOKEN_LIFETIME_DAYS.days()),
        created_at: now,
    })
    .await?;

    Ok(Issued {
        access_token,
        refresh_token,
    })
}

/// Refresh tokens first, then access tokens: the order `refresh` takes its locks in, so the two
/// paths can't wait on each other.
async fn revoke_family(auth_code_id: u64) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().timestamp();

    update!(RefreshToken::query().filter(RefreshToken::auth_code_id.eq(auth_code_id) & RefreshToken::revoked_at.is_null()) {
        revoked_at: now,
    })
    .await?;
    update!(AccessToken::query().filter(AccessToken::auth_code_id.eq(auth_code_id) & AccessToken::revoked_at.is_null()) {
        revoked_at: now,
    })
    .await?;

    Ok(())
}

/// Ends every OAuth grant of `user_id`: all their unrevoked refresh tokens, then all their
/// unrevoked access tokens (the lock order of [`refresh`]), and their personal tokens. Run it
/// inside the transaction that changes the credential, so the change and the revocation stand or
/// fall together.
///
/// A changed credential must not leave a bearer token that outlives it (PHP/Passport leaves it;
/// see "Deliberate deviations"). Call sites, so a new credential path does not forget it:
/// - the password reset (`new_password::store`),
/// - confirming two-factor and a forced re-enable (`actions::two_factor::confirm` and `enable`),
/// - the settings page's password change (`settings::security::update`).
///
/// Deleting the account needs no call: the foreign keys delete every row of the user.
pub async fn revoke_all_for_user(user_id: u64) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().timestamp();

    // Codes first: `exchange_code` claims its code row before it inserts tokens, so taking the
    // code rows first keeps one lock order (code, refresh, access) across all three paths. An unused
    // code is marked used, which is how `exchange_code` already refuses a spent one.
    update!(AuthCode::query().filter(AuthCode::user_id.eq(user_id) & AuthCode::used_at.is_null()) {
        used_at: now,
    })
    .await?;

    revoke_grants(RefreshToken::user_id.eq(user_id), AccessToken::user_id.eq(user_id)).await?;

    personal_tokens::revoke_all(user_id).await
}

/// Ends every grant `user_id` gave to `client_id`, as [`revoke_all_for_user`] does for all clients.
pub(super) async fn revoke_client_for_user(user_id: u64, client_id: &str) -> laravel::Result<()> {
    update!(
        AuthCode::query().filter(
            AuthCode::user_id.eq(user_id) & AuthCode::client_id.eq(client_id) & AuthCode::used_at.is_null()
        ) {
            used_at: laravel::now(),
        }
    )
    .await?;

    revoke_grants(
        RefreshToken::user_id.eq(user_id) & RefreshToken::client_id.eq(client_id),
        AccessToken::user_id.eq(user_id) & AccessToken::client_id.eq(client_id),
    )
    .await
}

/// Ends the grants rooted at these authorization codes.
pub(super) async fn revoke_families(auth_code_ids: &[u64]) -> laravel::Result<()> {
    if auth_code_ids.is_empty() {
        return Ok(());
    }

    revoke_grants(
        RefreshToken::auth_code_id.is_in(auth_code_ids.to_vec()),
        AccessToken::auth_code_id.is_in(auth_code_ids.to_vec()),
    )
    .await
}

/// Revokes the unrevoked refresh tokens matching `refresh`, then the unrevoked access tokens
/// matching `access` (the lock order of [`refresh`]).
///
/// Twice: every write here is a conditional `UPDATE`, so an exchange or a refresh that claimed its
/// row first makes the statement wait for it, and the tokens it then inserted may sit where the
/// waiting statement had already scanned. The second pass starts after that transaction has
/// committed and sees them. One that claims its row after our statement finds it revoked or used,
/// and is refused, so no token is issued after this transaction commits.
async fn revoke_grants(refresh: Condition, access: Condition) -> laravel::Result<()> {
    let now: Timestamp = laravel::now().timestamp();

    for _ in 0..2 {
        update!(RefreshToken::query().filter(refresh.clone() & RefreshToken::revoked_at.is_null()) {
            revoked_at: now,
        })
        .await?;
        update!(AccessToken::query().filter(access.clone() & AccessToken::revoked_at.is_null()) {
            revoked_at: now,
        })
        .await?;
    }

    Ok(())
}

async fn is_active_client(client_id: &str) -> laravel::Result<bool> {
    Ok(OAuthClient::find(client_id.to_owned())
        .await?
        .is_some_and(|client| client.is_active()))
}
