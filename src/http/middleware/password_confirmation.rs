//! `password.confirm`, as Laravel's `RequirePassword`.

use laravel::config::Section;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use laravel::session::Session;
use serde_json::json;

use crate::config::auth::PasswordConfirmation;
use crate::http::handlers::confirmable_password;

/// The session key of the last password confirmation, in Unix seconds, as Laravel's.
pub const CONFIRMED_AT: &str = "auth.password_confirmed_at";

/// Lets a request through only when the password was confirmed within `auth.password_timeout`.
/// Otherwise a JSON request gets `423`, and a browser is sent to confirm it and brought back.
#[middleware]
pub async fn require_password(
    confirmation: Section<PasswordConfirmation>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let session = request.session()?;
    if is_confirmed(session, confirmation.timeout_seconds) {
        return Ok(next.run(request).await);
    }

    if request.expects_json() {
        let body = Json(json!({ "message": laravel::lang::get!("Password confirmation required.") }));
        return Ok((StatusCode::LOCKED, body).into_response());
    }

    Ok(redirect_to_confirmation(&request, session).into_response())
}

/// Laravel's `redirect()->guest()` to the confirmation page: back to this page for a GET, to the
/// referring page otherwise, once the password is confirmed.
pub fn redirect_to_confirmation(request: &Request, session: &Session) -> Redirect {
    let intended = if request.method() == laravel::http::Method::GET {
        Some(request.full_url())
    } else {
        request
            .header("referer")
            .map(str::to_owned)
            .or_else(|| session.previous_url())
    };
    if let Some(intended) = intended {
        session.put("url.intended", intended);
    }

    Redirect::route(confirmable_password::create, ())
}

/// Whether the password was confirmed within `timeout_seconds`.
pub fn is_confirmed(session: &Session, timeout_seconds: i64) -> bool {
    seconds_since_confirmation(session) <= timeout_seconds
}

/// How long ago the password was confirmed; never confirmed counts from the Unix epoch, as in PHP.
pub fn seconds_since_confirmation(session: &Session) -> i64 {
    let confirmed_at: i64 = session.get(CONFIRMED_AT).unwrap_or(0);

    laravel::now().timestamp().as_second() - confirmed_at
}
