//! The forgot-password page, as Fortify's `PasswordResetLinkController`.

use laravel::inertia::{self, Page, props};
use laravel::mail;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::validation::ValidRequest;

use crate::actions::password_broker::{self, LINK_SENT};
use crate::http::handlers::auth::flashed_status;
use crate::http::handlers::new_password;
use crate::mail::ResetPasswordMail;

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
}

pub async fn create(request: Request) -> Page {
    inertia::render("auth/ForgotPassword", props! { status => flashed_status(&request) })
}

pub async fn store(form: ValidRequest<ForgotPassword>) -> laravel::Result<Redirect> {
    // The same answer and the same work whether the address is known, unknown or asked too recently:
    // Fortify's own errors, or the time a mail takes, tell whether an account exists.
    SendResetLink {
        email: form.email.clone(),
    }
    .dispatch()
    .await?;

    Ok(Redirect::back().with("status", laravel::lang::get!(LINK_SENT)))
}

/// Mails a reset link to the account with this email, if there is one.
#[derive(Queueable)]
pub struct SendResetLink {
    pub email: String,
}

#[job]
impl SendResetLink {
    async fn handle(self) -> laravel::Result<()> {
        let Some((user, token)) = password_broker::new_token(&self.email).await? else {
            return Ok(());
        };
        let url = reset_link(&token, &user.email)?;
        mail::to(user.email.as_str()).queue(ResetPasswordMail { url }).await?;

        Ok(())
    }
}

/// The reset page's URL on `APP_URL`, never on the request's host: `route!` takes the origin from
/// `Host`/`X-Forwarded-Host`, and `TrustHosts` does not check them in `local` or `testing`, so a
/// forged host would put a valid token in a link to another site.
fn reset_link(token: &str, email: &str) -> laravel::Result<String> {
    let routed = url::Url::parse(&route!(new_password::create, token = token, email = email)?)?;
    let query = routed.query().map(|query| format!("?{query}")).unwrap_or_default();

    Ok(format!(
        "{}{}{query}",
        laravel::config().app.url.trim_end_matches('/'),
        routed.path()
    ))
}
