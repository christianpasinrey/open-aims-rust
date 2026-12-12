//! Writing the link between a user and a GitHub account (`users.github_id`, `github_login`,
//! `github_avatar_url`).
//!
//! `users.github_id` has only a plain index, so nothing in the database stops two rows from
//! holding one GitHub id. Every write here runs in a transaction that locks the rows holding the
//! id, and ends by checking that exactly one row holds it; otherwise it rolls back and refuses.
//!
//! Linking or unlinking changes how the account can be reached, so every write also ends the
//! user's OAuth grants (`tokens::revoke_all_for_user`) in the same transaction.
//!
//! Two links of one new id lock the same empty range of the index and then write, so they can
//! deadlock: adopt and connect retry the transaction, and the second run finds the winner's row and
//! refuses (`false`), which is what a later sequential call answers.

use laravel::db;
use laravel::model::update;
use laravel::session::Session;
use serde::{Deserialize, Serialize};

use crate::actions::github_oauth::Profile;
use crate::models::User;
use crate::oauth::tokens;

/// The session key of a link waiting for the two-factor challenge, next to Fortify's `login.id`.
pub const PENDING: &str = "login.github";

/// Runs of a link transaction the database cancelled for a deadlock or a lock it could not get.
const DEADLOCK_ATTEMPTS: u32 = 3;

/// What is written to the user's columns.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Link {
    pub id: String,
    pub login: Option<String>,
    pub avatar: Option<String>,
}

impl From<&Profile> for Link {
    fn from(profile: &Profile) -> Self {
        Self {
            id: profile.id.clone(),
            login: profile.login.clone(),
            avatar: profile.avatar.clone(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the GitHub account cannot be linked to this user")]
struct Refused;

/// Links an account that has no GitHub link yet, only if nobody holds the id. `false` when refused.
pub async fn adopt(user_id: u64, link: &Link) -> laravel::Result<bool> {
    let written = db::transaction_with_attempts(DEADLOCK_ATTEMPTS, async |_| {
        let holders = User::query()
            .filter(User::github_id.eq(&link.id))
            .lock_for_update()
            .get()
            .await?;
        if !holders.is_empty() {
            return Err(Refused.into());
        }

        let changed = update!(
            User::query().filter(User::id.eq(user_id) & User::github_id.is_null()) {
                github_id: Some(link.id.clone()),
                github_login: link.login.clone(),
                github_avatar_url: link.avatar.clone(),
                updated_at: laravel::now(),
            }
        )
        .await?;
        if changed != 1 {
            return Err(Refused.into());
        }

        only_holder(&link.id).await?;
        tokens::revoke_all_for_user(user_id).await
    })
    .await;

    refused_is_false(written)
}

/// Links the signed-in user (PHP's connect: an existing different link of theirs is replaced),
/// unless another user holds the id. `false` when refused.
pub async fn connect(user_id: u64, link: &Link) -> laravel::Result<bool> {
    let written = db::transaction_with_attempts(DEADLOCK_ATTEMPTS, async |_| {
        let Some(mut user): Option<User> = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(Refused.into());
        };
        let others = User::query()
            .filter(User::github_id.eq(&link.id) & User::id.ne(user_id))
            .lock_for_update()
            .get()
            .await?;
        if !others.is_empty() {
            return Err(Refused.into());
        }

        update!(user {
            github_id: Some(link.id.clone()),
            github_login: link.login.clone(),
            github_avatar_url: link.avatar.clone(),
        })
        .await?;

        only_holder(&link.id).await?;
        tokens::revoke_all_for_user(user_id).await
    })
    .await;

    refused_is_false(written)
}

/// Removes the user's link, as PHP's disconnect, and ends their OAuth grants.
pub async fn disconnect(user_id: u64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let Some(mut user): Option<User> = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(());
        };
        update!(user {
            github_id: None::<String>,
            github_login: None::<String>,
            github_avatar_url: None::<String>,
        })
        .await?;

        tokens::revoke_all_for_user(user_id).await
    })
    .await
}

/// Exactly one row holds `github_id`, or the write is rolled back.
async fn only_holder(github_id: &str) -> laravel::Result<()> {
    let holders = User::query().filter(User::github_id.eq(github_id)).get().await?;
    if holders.len() == 1 {
        return Ok(());
    }

    Err(Refused.into())
}

fn refused_is_false(written: laravel::Result<()>) -> laravel::Result<bool> {
    match written {
        Ok(()) => Ok(true),
        Err(error) if error.downcast_ref::<Refused>().is_some() => Ok(false),
        Err(error) => Err(error),
    }
}

#[derive(Serialize, Deserialize)]
struct Pending {
    user_id: u64,
    link: Link,
}

/// Holds an adoption until the account's second factor has passed.
pub fn hold_for_challenge(session: &Session, user_id: u64, link: &Link) {
    session.put(
        PENDING,
        Pending {
            user_id,
            link: link.clone(),
        },
    );
}

/// After the challenge: applies the held link if it was held for `user_id`; whatever is held is
/// dropped either way.
pub async fn apply_held(session: &Session, user_id: u64) -> laravel::Result<()> {
    let Some(held) = session.pull::<Pending>(PENDING) else {
        return Ok(());
    };
    if held.user_id == user_id {
        adopt(user_id, &held.link).await?;
    }

    Ok(())
}
