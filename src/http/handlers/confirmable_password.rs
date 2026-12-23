//! Password confirmation, as Fortify's `ConfirmablePasswordController`: the page `password.confirm`
//! sends users to, and the form that records a fresh confirmation.

use laravel::auth::Authenticated;
use laravel::hash::{self, Password};
use laravel::inertia::{self, Page};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::http::handlers::auth::intended_or_dashboard;
use crate::http::middleware::password_confirmation::CONFIRMED_AT;
use crate::models::User;

pub async fn create() -> Page {
    inertia::render("auth/ConfirmPassword", ())
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmPassword {
    #[serde(default)]
    password: Option<Password>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    form: ValidRequest<ConfirmPassword>,
) -> laravel::Result<Response> {
    let request = form.request();

    count_password_attempt(user.id).await?;

    // `hash::check`, not the guard's `validate`, which would rehash the password as the login avoids...
    let confirmed = match &form.password {
        Some(password) => hash::check(password, &user.password).await,
        None => false,
    };
    if !confirmed {
        invalid!(password => laravel::lang::get!("The provided password was incorrect."));
    }

    request
        .session()?
        .put(CONFIRMED_AT, laravel::now().timestamp().as_second());

    if request.wants_json() {
        return Ok((StatusCode::CREATED, Json("")).into_response());
    }
    Ok(intended_or_dashboard(request).into_response())
}

/// Counts an attempt at the signed-in user's own password, and refuses the sixth in a minute. PHP has
/// no limiter here; an authenticated session must not be an oracle for unlimited password guesses, so
/// every form that checks it draws on this one counter, per user whatever the address.
pub(crate) async fn count_password_attempt(user_id: u64) -> laravel::Result<()> {
    let key = format!("confirm-password:{user_id}");
    rate_limit::attempt(&key, Limit::per_minute(5)).await??;

    Ok(())
}
