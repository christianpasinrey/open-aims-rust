//! Listing and regenerating recovery codes, as Fortify's `RecoveryCodeController`.

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::actions::two_factor;
use crate::http::handlers::two_factor_authentication::done;
use crate::models::User;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<String>>> {
    if user.two_factor_secret.is_none() {
        return Ok(Json(Vec::new()));
    }

    Ok(Json(two_factor::recovery_codes(&user)?.unwrap_or_default()))
}

pub async fn store(Authenticated(mut user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    two_factor::regenerate_recovery_codes(&mut user).await?;

    Ok(done(&request, "recovery-codes-generated"))
}
