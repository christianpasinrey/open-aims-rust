//! The session resource, as Fortify's `AuthenticatedSessionController`: login page, login, logout.

use laravel::auth::Auth;
use laravel::hash::{self, Password};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};
use serde_json::json;

use crate::actions::{github_link, two_factor};
use crate::core::workspace;
use crate::http::handlers::{dashboard, two_factor_challenge};
use crate::http::middleware::password_confirmation;
use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required)]
    email: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember: bool,
}

#[laravel::auth::page(login)]
pub async fn create(request: Request) -> Page {
    inertia::render(
        "auth/Login",
        props! { canResetPassword => true, canRegister => false, status => flashed_status(&request) },
    )
}

/// The `status` a page shows once, as the PHP views read `session('status')`.
pub(crate) fn flashed_status(request: &Request) -> Option<String> {
    request
        .session()
        .ok()
        .and_then(|session| session.get::<String>("status"))
}

pub async fn store(auth: Auth<User>, login: ValidRequest<Login>) -> laravel::Result<Response> {
    // Fortify's `throttle:login` route middleware counts every request, successful ones too...
    let key = format!("login:{}|{}", login.email, login.request().ip_network());
    rate_limit::attempt(&key, Limit::per_minute(5)).await??;

    // Not `auth.attempt` or `auth.validate`: both store a new hash when its cost differs from
    // BCRYPT_ROUNDS, and Phase 0 leaves the PHP app's hashes untouched...
    let user = User::first_where(User::email.eq(&login.email)).await?;
    let matches = match &user {
        Some(user) => hash::check(&login.password, &user.password).await,
        None => {
            // Equalises timing with a wrong password; only holds while BCRYPT_ROUNDS matches the stored cost...
            let _ = hash::make(&login.password).await;
            false
        }
    };
    let Some(user) = user.filter(|user| matches && user.disabled_at.is_none()) else {
        invalid!(email => laravel::lang::get!("These credentials do not match our records."));
    };

    let request = login.request();
    let signed_in = sign_in(&auth, request, &user, login.remember).await?;

    // Fortify's `LoginResponse`, and `RedirectIfTwoFactorAuthenticatable`'s challenge response...
    let challenged = signed_in == SignIn::TwoFactorChallenge;
    if request.wants_json() {
        return Ok(Json(json!({ "two_factor": challenged })).into_response());
    }
    if challenged {
        return Ok(Redirect::route(two_factor_challenge::create, ()).into_response());
    }
    Ok(intended_or_dashboard(request).into_response())
}

/// How a sign-in whose first factor is verified ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SignIn {
    Authenticated,
    TwoFactorChallenge,
}

/// Completes a sign-in whose first factor is verified, or holds it for the two-factor challenge.
///
/// Every way of signing in goes through here (the password login now, and GitHub sign-in once it
/// is ported), so none skips the second factor. A user with confirmed two-factor is not logged in: the session only
/// remembers who is waiting (`login.id`, `login.remember`, as Fortify) until the challenge accepts
/// a code. A secret this app can't decrypt refuses the sign-in rather than accept one factor.
pub(crate) async fn sign_in(
    auth: &Auth<User>,
    request: &Request,
    user: &User,
    remember: bool,
) -> laravel::Result<SignIn> {
    let session = request.session()?;
    // A GitHub adoption held for an earlier pending login is never carried into this one...
    session.forget(github_link::PENDING);
    if !two_factor::requires_challenge(user) {
        // A pending login left by an earlier password step must not outlive this sign-in...
        session.forget(two_factor_challenge::PENDING_USER);
        session.forget(two_factor_challenge::PENDING_REMEMBER);
        forget_previous_identity(session);
        auth.login(user).remember(remember).await?;
        return Ok(SignIn::Authenticated);
    }
    if two_factor::secret(user).is_err() {
        invalid!(email => laravel::lang::get!(two_factor::UNUSABLE));
    }

    // A fresh id, so a session id planted before this step never holds the pending login...
    session.regenerate()?;
    session.put(two_factor_challenge::PENDING_USER, user.id);
    session.put(two_factor_challenge::PENDING_REMEMBER, remember);

    Ok(SignIn::TwoFactorChallenge)
}

/// What the browser's session remembered about whoever used it before: their workspace and their
/// password confirmation. Laravel's login regenerates the session id but keeps its data (deviation:
/// a second person on the same browser does not inherit either).
pub(crate) fn forget_previous_identity(session: &laravel::session::Session) {
    session.forget(workspace::SESSION_KEY);
    session.forget(password_confirmation::CONFIRMED_AT);
}

/// `Redirect::intended`, but only to a page of this site: the framework stores the absolute URL
/// the guest asked for, so anything that isn't this origin, or is protocol-relative, is dropped.
pub(crate) fn intended_or_dashboard(request: &Request) -> Redirect {
    intended_or(request, || Redirect::route(dashboard::show, ()))
}

/// As [`intended_or_dashboard`], with another fallback.
pub(crate) fn intended_or(request: &Request, fallback: impl FnOnce() -> Redirect) -> Redirect {
    let intended: Option<String> = request.session().ok().and_then(|session| session.pull("url.intended"));
    let origin = request.origin();

    let path = intended.and_then(|url| match url.strip_prefix(origin.as_str()) {
        Some(path) if path.starts_with('/') => Some(path.to_owned()),
        Some(_) => None,
        None => Some(url),
    });
    match path.filter(|path| is_local_path(path)) {
        Some(path) => Redirect::to(path),
        None => fallback(),
    }
}

fn is_local_path(path: &str) -> bool {
    path.starts_with('/') && !path.starts_with("//") && !path.starts_with("/\\") && !path.chars().any(char::is_control)
}

pub async fn destroy(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout().await?;

    Ok(Redirect::to("/"))
}
