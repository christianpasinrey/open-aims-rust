//! The setup QR code, as Fortify's `TwoFactorQrCodeController`.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::two_factor;
use crate::models::User;

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<serde_json::Value>> {
    let Some(secret) = two_factor::secret(&user)? else {
        return Ok(Json(json!([])));
    };

    let url = two_factor::qr_code_url(&laravel::config().app.name, &user.email, &secret);
    let svg = two_factor::qr_code_svg(&url)?;

    Ok(Json(json!({ "svg": svg, "url": url })))
}
