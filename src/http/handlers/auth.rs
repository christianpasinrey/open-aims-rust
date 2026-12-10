//! The session resource, as Fortify's `AuthenticatedSessionController`: login page, login, logout.

use laravel::auth::Auth;
use laravel::hash::{self, Password};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::http::handlers::dashboard;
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

pub async fn store(auth: Auth<User>, login: ValidRequest<Login>) -> laravel::Result<Redirect> {
    // Fortify's `throttle:login` route middleware counts every request, successful ones too...
    let key = format!("login:{}|{}", login.email, login.request().ip());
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
    let Some(user) = user.filter(|_| matches) else {
        invalid!(email => "These credentials do not match our records.");
    };

    // PHP would ask for the second factor here; until that challenge is ported, fail closed...
    if user.two_factor_confirmed_at.is_some() {
        invalid!(email => "Two-factor sign-in is not available yet.");
    }

    auth.login(&user).remember(login.remember).await?;

    Ok(intended_or_dashboard(login.request()))
}

/// `Redirect::intended`, but only to a page of this site: the framework stores the absolute URL
/// the guest asked for, so anything that isn't this origin, or is protocol-relative, is dropped.
fn intended_or_dashboard(request: &Request) -> Redirect {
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
