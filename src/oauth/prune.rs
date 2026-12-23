//! Deleting the OAuth rows nothing can use any more. PHP never scheduled Passport's purge.

use laravel::db;
use laravel::prelude::*;

/// How long a redeemed authorization code outlives its last token. Until then it shows that its
/// client was in use, so the client is not taken for an abandoned registration.
const REDEEMED_CODE_DAYS: i64 = 180;
/// How long a client that nobody has authorized may wait for its first authorization.
const UNUSED_CLIENT_DAYS: i64 = 30;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pruned {
    pub tokens: u64,
    pub codes: u64,
    pub clients: u64,
}

/// Deletes, children first: expired refresh tokens; expired access tokens no refresh token points at
/// (the foreign key would take a live refresh token with them); dead personal tokens; codes with no
/// token left; clients with no code left.
///
/// A rotated refresh token stays until it expires, so presenting it again is still caught as reuse.
pub async fn prune() -> laravel::Result<Pruned> {
    let now = laravel::now();
    let redeemed_before = now.minus(REDEEMED_CODE_DAYS.days());
    let registered_before = now.minus(UNUSED_CLIENT_DAYS.days());

    let refresh_tokens = db::query!("DELETE FROM oauth_refresh_tokens WHERE expires_at <= {now}")
        .delete()
        .await?;
    let access_tokens = db::query!(
        "DELETE FROM oauth_access_tokens WHERE expires_at <= {now}
         AND NOT EXISTS (SELECT 1 FROM oauth_refresh_tokens r WHERE r.access_token_id = oauth_access_tokens.id)"
    )
    .delete()
    .await?;
    let personal_tokens =
        db::query!("DELETE FROM oauth_personal_tokens WHERE expires_at <= {now} OR revoked_at IS NOT NULL")
            .delete()
            .await?;
    let codes = db::query!(
        "DELETE FROM oauth_auth_codes WHERE expires_at <= {now}
         AND (used_at IS NULL OR used_at <= {redeemed_before})
         AND NOT EXISTS (SELECT 1 FROM oauth_refresh_tokens r WHERE r.auth_code_id = oauth_auth_codes.id)
         AND NOT EXISTS (SELECT 1 FROM oauth_access_tokens a WHERE a.auth_code_id = oauth_auth_codes.id)"
    )
    .delete()
    .await?;
    let clients = db::query!(
        "DELETE FROM oauth_clients WHERE created_at <= {registered_before}
         AND NOT EXISTS (SELECT 1 FROM oauth_auth_codes c WHERE c.client_id = oauth_clients.id)"
    )
    .delete()
    .await?;

    Ok(Pruned {
        tokens: refresh_tokens + access_tokens + personal_tokens,
        codes,
        clients,
    })
}
