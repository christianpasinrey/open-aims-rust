//! The reset-password page, as Fortify's `NewPasswordController` with the app's
//! `ResetUserPassword` action.

use laravel::db;
use laravel::hash::{self, Password};
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, Validate, invalid};

use crate::actions::password_broker::{self, INVALID_TOKEN, PASSWORD_RESET, Timebox};
use crate::http::handlers::auth;

#[laravel::query]
pub struct ResetLink {
    email: Option<String>,
}

pub async fn create(Params(token): Params<String>, Query(link): Query<ResetLink>) -> Page {
    inertia::render("auth/ResetPassword", props! { email => link.email, token => token })
}

/// Fortify's own rules, checked before the broker runs.
#[laravel::input]
#[validate(anyone)]
pub struct ResetPassword {
    #[validate(required)]
    token: String,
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
    #[validate(required, password, confirmed)]
    password: Password,
    password_confirmation: Option<Password>,
}

pub async fn store(form: ValidRequest<ResetPassword>) -> laravel::Result<Redirect> {
    let (form, _) = form.into_parts();
    let timebox = Timebox::start();

    let user = match password_broker::validate_reset(&form.email, &form.token).await? {
        Ok(user) => user,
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
    // PHP deletes the token after saving; deleting it first, in one transaction, lets only one of
    // two concurrent resets with the same token through...
    let reset = db::transaction(async |_| {
        if !password_broker::delete_token(&user).await? {
            return Ok(false);
        }
        let mut user = user.clone();
        update!(user {
            password: hash.clone(),
            remember_token: remember_token.clone()
        })
        .await?;
        Ok(true)
    })
    .await?;
    if !reset {
        invalid!(email => INVALID_TOKEN);
    }

    Ok(Redirect::route(auth::create, ()).with("status", PASSWORD_RESET))
}
