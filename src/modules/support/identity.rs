//! Who the client's user is, signed by the client's own server:
//! `base64url(json).base64url(HMAC-SHA256(json part, the form's secret))`.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::validation::Validate;
use serde_json::Value;
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::mcp::validation::php_string;

const LONGEST_LIFE_SECONDS: i64 = 3600;

#[derive(Clone, Debug)]
pub struct Identity {
    pub email: String,
    pub name: Option<String>,
    pub external_id: Option<String>,
}

#[derive(Validate)]
struct Address {
    #[validate(required, email, max_length(255))]
    email: String,
}

/// `None` for a token that is forged, expired, valid for more than an hour or without an email.
pub async fn verify(token: &str, secret: &str) -> Option<Identity> {
    let (body, signature) = token.split_once('.')?;
    if !signed(body, signature, secret) {
        return None;
    }
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body.trim_end_matches('=')).ok()?).ok()?;
    let now = laravel::now().timestamp().as_second();
    let expires = claims.get("exp")?.as_i64()?;
    if expires < now || expires > now + LONGEST_LIFE_SECONDS {
        return None;
    }
    let address = Address {
        email: claims.get("email")?.as_str()?.to_owned(),
    };
    address.validate().await.ok()?;
    let text = |name: &str| {
        claims
            .get(name)
            .filter(|value| value.is_string() || value.is_number())
            .map(|value| php_string(value).chars().take(255).collect())
    };
    Some(Identity {
        email: address.email,
        name: text("name"),
        external_id: text("external_id"),
    })
}

fn signed(body: &str, signature: &str, secret: &str) -> bool {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body.as_bytes());
    let expected = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    expected.as_bytes().ct_eq(signature.as_bytes()).into()
}
