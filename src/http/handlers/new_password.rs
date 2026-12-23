//! The reset-password page, as Fortify's `NewPasswordController` with the app's
//! `ResetUserPassword` action.

use laravel::db;
use laravel::hash::{self, Password};
use laravel::http::{HeaderValue, header};
use laravel::inertia::{self, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, Validate, invalid};

use crate::actions::password_broker::{self, INVALID_TOKEN, PASSWORD_RESET, Timebox};
use crate::http::handlers::auth;
use crate::leaked_password::NotLeaked;
use crate::oauth::tokens;

#[laravel::query]
pub struct ResetLink {
    email: Option<String>,
}

pub async fn create(Params(token): Params<String>, Query(link): Query<ResetLink>) -> Response {
    let mut response = Response::new(inertia::render(
        "auth/ResetPassword",
        props! { email => link.email, token => token },
    ));
    // The token is in this page's path: keep it out of the `Referer` of any other origin...
    response
        .headers_mut()
        .insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    response
}

/// Fortify's own rules, checked before the broker runs. `token` is a `Password` so that, like the
/// password fields, it never goes back to the session as old input of a failed form.
#[laravel::input]
#[validate(anyone)]
pub struct ResetPassword {
    #[validate(required)]
    token: Password,
    #[validate(required, email)]
    email: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    password_confirmation: Option<Password>,
}

/// `ResetUserPassword`'s rules (`PasswordValidationRules`), checked once the token is accepted.
#[derive(Validate)]
struct NewPassword {
    #[validate(bail, required, password, NotLeaked, confirmed)]
    password: Password,
    password_confirmation: Option<Password>,
}

pub async fn store(form: ValidRequest<ResetPassword>) -> laravel::Result<Redirect> {
    let (form, _) = form.into_parts();
    let timebox = Timebox::start();

    let checked = match password_broker::validate_reset(&form.email, form.token.as_ref()).await? {
        Ok(checked) => checked,
        Err(message) => {
            timebox.finish().await;
            invalid!(email => message);
        }
    };

    let rules = NewPassword {
        password: form.password,
        password_confirmation: form.password_confirmation,
    };
    if let Err(error) = rules.validate().await {
        timebox.finish().await;
        return Err(error.into());
    }

    let hash = hash::make(&rules.password).await?;
    let remember_token = laravel::str::random(60);
    // PHP deletes the token after saving; claiming the checked row first, in one transaction, lets
    // only one reset follow one check...
    let reset = db::transaction(async |_| {
        if !password_broker::claim_token(&checked).await? {
            return Ok(false);
        }
        let mut user: crate::models::User = checked.user.clone();
        update!(user {
            password: hash.clone(),
            remember_token: remember_token.clone()
        })
        .await?;
        // A reset is a credential change: the user's OAuth grants end with it...
        tokens::revoke_all_for_user(user.id).await?;
        Ok(true)
    })
    .await?;
    if !reset {
        invalid!(email => INVALID_TOKEN);
    }

    Ok(Redirect::route(auth::create, ()).with("status", PASSWORD_RESET))
}
