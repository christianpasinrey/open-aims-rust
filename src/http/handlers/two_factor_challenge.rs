//! The second step of a two-factor sign-in, as Fortify's `TwoFactorAuthenticatedSessionController`
//! with its `TwoFactorLoginRequest`.

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest};

use crate::actions::{github_link, two_factor};
use crate::http::handlers::auth;
use crate::models::User;

/// The session key of the user waiting for the challenge, as Fortify's.
pub(crate) const PENDING_USER: &str = "login.id";
/// The session key of the pending login's "remember me" choice, as Fortify's.
pub(crate) const PENDING_REMEMBER: &str = "login.remember";

pub async fn create(request: Request) -> laravel::Result<Response> {
    if pending_user(&request).await?.is_none() {
        return Ok(Redirect::route(auth::create, ()).into_response());
    }

    Ok(inertia::render("auth/TwoFactorChallenge", ()).into_response())
}

/// Both codes are `Password`s so that, like passwords, they never go back to the session as old input.
#[laravel::input]
#[validate(anyone)]
pub struct Challenge {
    #[serde(default)]
    code: Option<Password>,
    #[serde(default)]
    recovery_code: Option<Password>,
}

pub async fn store(auth: Auth<User>, challenge: ValidRequest<Challenge>) -> laravel::Result<Response> {
    let request = challenge.request();

    // PHP's `two-factor` limiter: 5 a minute per pending login, every attempt counted...
    let pending_id: Option<u64> = request.session()?.get(PENDING_USER);
    let key = format!("two-factor:{}", pending_id.map(|id| id.to_string()).unwrap_or_default());
    rate_limit::attempt(&key, Limit::per_minute(5)).await??;

    let recovery_code = filled(&challenge.recovery_code);
    let code = filled(&challenge.code);
    let failed = || refused(request, recovery_code.is_some());

    let Some(user) = pending_user(request).await? else {
        return failed();
    };
    let secret = match two_factor::secret(&user) {
        Ok(Some(secret)) => secret,
        // Two-factor was turned off after the password step: nothing to challenge, start over...
        Ok(None) => {
            forget_pending(request)?;
            return Ok(Redirect::route(auth::create, ()).into_response());
        }
        Err(_) => return unusable(request, "code"),
    };
    if recovery_code.is_some() && two_factor::recovery_codes(&user).is_err() {
        return unusable(request, "recovery_code");
    }

    let passed = match (recovery_code, code) {
        (Some(recovery_code), _) if two_factor::use_recovery_code(&user, recovery_code).await? => true,
        (_, Some(code)) => two_factor::verify(&secret, code).await?,
        _ => false,
    };
    if !passed {
        return failed();
    }

    let session = request.session()?;
    session.forget(PENDING_USER);
    let remember = session.pull::<bool>(PENDING_REMEMBER).unwrap_or(false);
    // A GitHub adoption waited for this: the second factor has passed, so it is written now, before
    // the session is signed in, so a failure here leaves a guest rather than a user behind an error.
    github_link::apply_held(session, user.id).await?;
    auth::forget_previous_identity(session);
    auth.login(&user).remember(remember).await?;

    if request.wants_json() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(auth::intended_or_dashboard(request).into_response())
}

/// The user of the pending login, if it is still there.
async fn pending_user(request: &Request) -> laravel::Result<Option<User>> {
    let Some(id) = request.session()?.get::<u64>(PENDING_USER) else {
        return Ok(None);
    };

    Ok(User::find(id).await?.filter(|user| user.disabled_at.is_none()))
}

/// Credentials this app cannot decrypt: the pending login ends with the clear message, never with
/// a server error, and never with the first factor alone. A browser goes straight to the login
/// page with the message on `email`, as the password step shows it: the challenge page would only
/// redirect there and lose it.
fn unusable(request: &Request, field: &str) -> laravel::Result<Response> {
    forget_pending(request)?;

    if request.wants_json() {
        return Err(InvalidInput::new()
            .with(field, laravel::lang::get!(two_factor::UNUSABLE))
            .into());
    }
    let errors = InvalidInput::new().with("email", laravel::lang::get!(two_factor::UNUSABLE));
    Ok(Redirect::route(auth::create, ()).with_errors(errors).into_response())
}

fn forget_pending(request: &Request) -> laravel::Result<()> {
    let session = request.session()?;
    session.forget(PENDING_USER);
    session.forget(PENDING_REMEMBER);
    session.forget(github_link::PENDING);

    Ok(())
}

/// Fortify's `FailedTwoFactorLoginResponse`: the pending login stays, the message goes on the
/// field that was used, and a form goes back to the challenge page rather than to the referrer.
fn refused(request: &Request, used_recovery_code: bool) -> laravel::Result<Response> {
    let errors = if used_recovery_code {
        InvalidInput::new().with("recovery_code", laravel::lang::get!(two_factor::INVALID_RECOVERY_CODE))
    } else {
        InvalidInput::new().with("code", laravel::lang::get!(two_factor::INVALID_CODE))
    };
    if request.wants_json() {
        return Err(errors.into());
    }

    Ok(Redirect::route(create, ()).with_errors(errors).into_response())
}

fn filled(value: &Option<Password>) -> Option<&str> {
    value
        .as_ref()
        .map(Password::as_str)
        .filter(|value| !value.trim().is_empty())
}
