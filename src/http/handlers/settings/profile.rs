//! The signed-in user's profile, as PHP's `ProfileController`.

use laravel::auth::{Auth, Authenticated};
use laravel::config::Section;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Valid, ValidRequest, ValidatesRequest, invalid};
use serde_json::{Value, json};

use crate::config::auth::PasswordConfirmation;
use crate::http::handlers::auth::flashed_status;
use crate::http::handlers::confirmable_password::count_password_attempt;
use crate::http::middleware::password_confirmation::{is_confirmed, redirect_to_confirmation};
use crate::models::User;
use crate::models::telegram_username::TelegramUsername;

pub async fn edit(request: Request) -> Page {
    inertia::render(
        "settings/Profile",
        // PHP's `User` is not `MustVerifyEmail`...
        props! { mustVerifyEmail => false, status => flashed_status(&request) },
    )
}

/// PHP's `ProfileValidationRules`.
#[laravel::input]
pub struct EditProfile {
    #[validate(required, max_length(255), invalid = "The name field must be a string.")]
    name: String,
    #[validate(
        required,
        email,
        max_length(255),
        unique(User::email, ignore = user),
        invalid = "The email field must be a string.",
    )]
    email: String,
    #[validate(
        regex(r"\A@?[A-Za-z0-9_]{5,32}\z"),
        invalid = "The telegram username field must be a string."
    )]
    telegram_username: Option<String>,
}

impl ValidatesRequest for EditProfile {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        if !request.authenticated().await? {
            return Ok(false);
        }
        // The framework reads a number into an `Option<String>` as its text...
        if request
            .json::<Value>()
            .is_ok_and(|body| body["telegram_username"].is_number())
        {
            invalid!(telegram_username => laravel::lang::get!("The telegram username field must be a string."));
        }
        Ok(true)
    }
}

pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    confirmation: Section<PasswordConfirmation>,
    input: ValidRequest<EditProfile>,
) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();

    // The email is where a password reset goes, so changing it needs the password again (PHP asks
    // for nothing); a session left open must not be enough to take the account...
    if form.email != user.email && !is_confirmed(request.session()?, confirmation.timeout_seconds) {
        return Ok(redirect_to_confirmation(&request, request.session()?));
    }

    let telegram_username = TelegramUsername::for_storage(form.telegram_username.as_deref())?;
    // Only a verified email opens the invitations sent to it, so a changed one starts unverified...
    let email_verified_at = user.email_verified_at.filter(|_| form.email == user.email);

    update!(user {
        name: form.name,
        email: form.email,
        telegram_username: telegram_username,
        email_verified_at: email_verified_at,
    })
    .await?;

    inertia::flash(
        "toast",
        json!({ "type": "success", "message": laravel::lang::get!("Profile updated.") }),
    )?;

    Ok(Redirect::route(edit, ()))
}

#[laravel::input]
pub struct DeleteAccount {
    #[validate(required, current_password)]
    password: Password,
}

impl ValidatesRequest for DeleteAccount {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        let user: Option<User> = request.user().await?;
        let Some(user) = user else {
            return Ok(false);
        };
        count_password_attempt(user.id).await?;
        Ok(true)
    }
}

/// Deletes the account and, through the foreign keys, everything PHP deletes with it: the workspaces
/// the user owns, the issues and comments they wrote anywhere, and their tokens.
pub async fn destroy(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    Valid(_): Valid<DeleteAccount>,
) -> laravel::Result<Redirect> {
    // Their comments would go with the account.
    if user.client_id.is_some() {
        return Err(laravel::abort_with(
            403,
            laravel::lang::get!("Ask the team to remove your access."),
        ));
    }
    db::transaction(async |_| {
        auth.logout().await?;
        user.clone().delete().await
    })
    .await?;

    Ok(Redirect::to("/"))
}
