//! Whether the password was confirmed recently, as Fortify's `ConfirmedPasswordStatusController`.

use laravel::config::Section;
use laravel::prelude::*;
use serde_json::json;

use crate::config::auth::PasswordConfirmation;
use crate::http::middleware::password_confirmation::seconds_since_confirmation;

#[laravel::query]
pub struct Status {
    seconds: Option<i64>,
}

pub async fn show(
    confirmation: Section<PasswordConfirmation>,
    Query(status): Query<Status>,
    request: Request,
) -> laravel::Result<Response> {
    let elapsed = seconds_since_confirmation(request.session()?);
    let confirmed = elapsed < status.seconds.unwrap_or(confirmation.timeout_seconds);

    let response = Json(json!({ "confirmed": confirmed })).into_response();
    if confirmed {
        return Ok(response.with_header("x-retry-after", elapsed.to_string()));
    }
    Ok(response)
}
