//! The setup QR code, as Fortify's `TwoFactorQrCodeController`.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::two_factor;
use crate::http::no_store;
use crate::models::User;

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let Some(secret) = two_factor::secret(&user)? else {
        return Ok(no_store(Json(json!([])).into_response()));
    };

    let url = two_factor::qr_code_url(&laravel::config().app.name, &user.email, &secret);
    let svg = two_factor::qr_code_svg(&url)?;

    Ok(no_store(Json(json!({ "svg": svg, "url": url })).into_response()))
}
