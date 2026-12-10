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
pub async fn create() -> Page {
    inertia::render("auth/Login", props! { canResetPassword => true, canRegister => false })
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

    Ok(Redirect::intended(dashboard::show, ()))
}

pub async fn destroy(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout().await?;

    Ok(Redirect::to("/"))
}
