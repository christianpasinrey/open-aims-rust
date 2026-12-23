//! Password and two-factor settings, as PHP's `SecurityController`.

use laravel::auth::{Auth, Authenticated};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::Valid;
use serde_json::{Value, json};

use crate::actions::two_factor;
use crate::leaked_password::NotLeaked;
use crate::models::User;
use crate::oauth::tokens;

const EMPTY_AT: &str = "two_factor_empty_at";
const CONFIRMING_AT: &str = "two_factor_confirming_at";

pub async fn edit(Authenticated(mut user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    drop_abandoned_two_factor(&mut user, &request).await?;

    Ok(inertia::render(
        "settings/Security",
        props! {
            canManageTwoFactor => true,
            twoFactorEnabled => two_factor::requires_challenge(&user),
            requiresConfirmation => true,
        },
    ))
}

/// Fortify's `ensureStateIsValid`: a two-factor setup the user began and left without confirming is
/// turned off the next time they open the page. The page load right after it began, and the one that
/// shows a refused code, keep it.
async fn drop_abandoned_two_factor(user: &mut User, request: &Request) -> laravel::Result<()> {
    if two_factor::requires_challenge(user) {
        return Ok(());
    }
    let session = request.session()?;
    let now = laravel::now().timestamp().as_second();
    session.put(EMPTY_AT, now);

    let mut confirming_at: Option<i64> = session.get(CONFIRMING_AT);
    if user.two_factor_secret.is_some() && confirming_at.is_none() {
        session.put(CONFIRMING_AT, now);
        confirming_at = Some(now);
    }

    let refused_a_code = session.old::<Value>("code").is_some();
    if !refused_a_code && confirming_at != Some(now) {
        two_factor::disable(user).await?;
        session.forget(CONFIRMING_AT);
    }

    Ok(())
}

/// PHP's `PasswordValidationRules`.
#[laravel::input]
#[validate(authenticated)]
pub struct ChangePassword {
    #[validate(required, current_password)]
    current_password: Password,
    #[validate(bail, required, password, NotLeaked, confirmed)]
    password: Password,
    #[serde(default)]
    #[allow(dead_code)]
    password_confirmation: Option<Password>,
}

pub async fn update(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<ChangePassword>,
) -> laravel::Result<Redirect> {
    db::transaction(async |_| {
        // The grants first: a code exchange locks its code before it reads the user row...
        tokens::revoke_all_for_user(user.id).await?;
        auth.update_password(&form.password).await
    })
    .await?;

    inertia::flash("toast", json!({ "type": "success", "message": "Password updated." }))?;

    Ok(Redirect::back())
}
