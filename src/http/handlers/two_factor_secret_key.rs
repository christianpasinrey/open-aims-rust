//! The setup key for manual entry, as Fortify's `TwoFactorSecretKeyController`.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::two_factor;
use crate::models::User;

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<serde_json::Value>> {
    let Some(secret) = two_factor::secret(&user)? else {
        laravel::abort!(404, "Two factor authentication has not been enabled.");
    };

    Ok(Json(json!({ "secretKey": secret })))
}
