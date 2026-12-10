//! Email verification, as Fortify's `EmailVerificationPromptController` (`notice`),
//! `EmailVerificationNotificationController` (`resend`) and `VerifyEmailController` (`verify`).
//!
//! Nothing requires a verified email: PHP's `User` is not `MustVerifyEmail`, so its `verified`
//! middleware never blocks, and no route here uses `RequireVerifiedEmail`.

use laravel::auth::{Authenticated, EmailVerification, MustVerifyEmail};
use laravel::inertia::{self, props};
use laravel::mail;
use laravel::prelude::*;

use crate::http::handlers::auth::{flashed_status, intended_or};
use crate::http::handlers::dashboard;
use crate::mail::VerifyEmailMail;
use crate::models::User;

/// Fortify's `VERIFICATION_LINK_SENT`, which `auth/VerifyEmail.vue` compares against.
const LINK_SENT: &str = "verification-link-sent";

#[laravel::auth::page(verification_notice)]
pub async fn notice(Authenticated(user): Authenticated<User>, request: Request) -> Response {
    if user.has_verified_email() {
        return intended_or(&request, || Redirect::route(dashboard::show, ())).into_response();
    }

    inertia::render("auth/VerifyEmail", props! { status => flashed_status(&request) }).into_response()
}

pub async fn resend(
    Authenticated(user): Authenticated<User>,
    verification: EmailVerification<User>,
    request: Request,
) -> laravel::Result<Response> {
    if user.has_verified_email() {
        if request.wants_json() {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        return Ok(intended_or(&request, || Redirect::route(dashboard::show, ())).into_response());
    }

    // Laravel's `VerifyEmail` notification is not queued: PHP sends it during the request...
    let url = verification.url(&user)?;
    mail::to(user.email.as_str()).send(VerifyEmailMail { url }).await?;

    if request.wants_json() {
        return Ok(StatusCode::ACCEPTED.into_response());
    }
    Ok(Redirect::back().with("status", LINK_SENT).into_response())
}

/// `verify` answers `403` to a link that is tampered with, expired, another user's, or for an
/// address the user no longer has, and does nothing more for an address already verified.
#[laravel::auth::page(verify_email)]
pub async fn verify(verification: EmailVerification<User>, request: Request) -> laravel::Result<Response> {
    verification.verify().await?;

    if request.wants_json() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let home = format!("{}?verified=1", route!(dashboard::show)?);
    Ok(intended_or(&request, || Redirect::to(home)).into_response())
}
