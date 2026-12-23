//! Confirming two-factor authentication with a first code, as Fortify's
//! `ConfirmedTwoFactorAuthenticationController`.

use laravel::auth::Authenticated;
use laravel::hash::Password;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, ValidRequest};

use crate::actions::two_factor;
use crate::http::handlers::two_factor_authentication::done;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct Confirm {
    /// A `Password` so that it never goes back to the session as old input.
    #[serde(default)]
    code: Option<Password>,
}

pub async fn store(
    Authenticated(mut user): Authenticated<User>,
    form: ValidRequest<Confirm>,
) -> laravel::Result<Response> {
    if !two_factor::confirm(&mut user, form.code.as_ref().map(Password::as_str)).await? {
        // The Security page's setup modal reads this error bag...
        let errors = InvalidInput::new()
            .with("code", laravel::lang::get!(two_factor::INVALID_CODE))
            .for_form("confirmTwoFactorAuthentication");
        return Err(errors.into());
    }

    Ok(done(form.request(), "two-factor-authentication-confirmed"))
}
