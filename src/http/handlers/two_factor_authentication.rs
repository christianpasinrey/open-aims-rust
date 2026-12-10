//! Turning two-factor authentication on and off, as Fortify's `TwoFactorAuthenticationController`.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::actions::two_factor;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct Enable {
    #[serde(default)]
    force: bool,
}

pub async fn store(
    Authenticated(mut user): Authenticated<User>,
    form: ValidRequest<Enable>,
) -> laravel::Result<Response> {
    two_factor::enable(&mut user, form.force).await?;

    Ok(done(form.request(), "two-factor-authentication-enabled"))
}

pub async fn destroy(Authenticated(mut user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    two_factor::disable(&mut user).await?;

    Ok(done(&request, "two-factor-authentication-disabled"))
}

/// Fortify's answer to a two-factor change: an empty JSON `200` for a script, and back to the page
/// with its `status` for a form.
pub(crate) fn done(request: &Request, status: &'static str) -> Response {
    if request.wants_json() {
        return Json("").into_response();
    }

    Redirect::back().with("status", status).into_response()
}
