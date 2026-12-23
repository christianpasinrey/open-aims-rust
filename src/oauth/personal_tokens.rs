//! Personal tokens: bearer tokens a person generates by hand for clients that cannot run the OAuth
//! flow. They authenticate `/mcp` like an access token (`tokens::user_for`), and end with the user's
//! other grants when a credential changes (`tokens::revoke_all_for_user`).
//!
//! `user_id` is always the authenticated user, never an id taken from input.

use laravel::model::{create, update};
use laravel::prelude::*;

use super::models::PersonalToken;
use super::tokens::{generate, hash};

/// Passport's default life of a personal access token: a year.
pub const LIFETIME_DAYS: i64 = 365;

/// The new token and its secret, which exists nowhere else.
pub async fn issue(user_id: u64, name: &str) -> laravel::Result<(PersonalToken, String)> {
    let secret = generate();
    let token = create!(PersonalToken {
        token_hash: hash(&secret),
        user_id: user_id,
        name: name,
        expires_at: laravel::now().plus(LIFETIME_DAYS.days()),
    })
    .await?;

    Ok((token, secret))
}

/// The user's tokens that still work, newest first.
pub async fn live_tokens_of(user_id: u64) -> laravel::Result<Vec<PersonalToken>> {
    PersonalToken::query()
        .filter(PersonalToken::user_id.eq(user_id) & PersonalToken::revoked_at.is_null())
        .filter(PersonalToken::expires_at.gt(laravel::now().timestamp()))
        .order_by(PersonalToken::id.desc())
        .get()
        .await
}

/// Revokes one of the user's live tokens; `false` when `id` is not one.
pub async fn revoke(user_id: u64, id: u64) -> laravel::Result<bool> {
    let revoked = update!(
        PersonalToken::query().filter(
            PersonalToken::id.eq(id)
                & PersonalToken::user_id.eq(user_id)
                & PersonalToken::revoked_at.is_null()
                & PersonalToken::expires_at.gt(laravel::now().timestamp())
        ) {
            revoked_at: laravel::now(),
        }
    )
    .await?;

    Ok(revoked == 1)
}

pub(super) async fn revoke_all(user_id: u64) -> laravel::Result<()> {
    update!(
        PersonalToken::query().filter(PersonalToken::user_id.eq(user_id) & PersonalToken::revoked_at.is_null()) {
            revoked_at: laravel::now(),
        }
    )
    .await?;

    Ok(())
}

/// The id of the user a live personal token stands for.
pub(super) async fn user_id_for(bearer: &str) -> laravel::Result<Option<u64>> {
    let token = PersonalToken::first_where(
        PersonalToken::token_hash.eq(hash(bearer))
            & PersonalToken::revoked_at.is_null()
            & PersonalToken::expires_at.gt(laravel::now().timestamp()),
    )
    .await?;

    Ok(token.map(|token| token.user_id))
}
