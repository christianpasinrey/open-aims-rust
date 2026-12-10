//! The forgot-password page, as Fortify's `PasswordResetLinkController`.

use laravel::inertia::{self, Page, props};
use laravel::mail;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};

use crate::actions::password_broker::{self, LinkStatus};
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
    // Laravel's `ResetPassword` notification is not queued: PHP sends it during the request...
    let status = password_broker::send_reset_link(&form.email, async |user, token| {
        let url = reset_link(token, &user.email)?;
        mail::to(user.email.as_str()).send(ResetPasswordMail { url }).await?;
        Ok(())
    })
    .await?;

    // Fortify answers an unknown address and a throttled one with an error on `email`...
    if status != LinkStatus::Sent {
        invalid!(email => status.message());
    }

    Ok(Redirect::back().with("status", status.message()))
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
