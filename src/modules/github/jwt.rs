//! The App's JWT (PHP's `GithubAppService::appJwt`): RS256 over the App's private key, read inline
//! or from a file. Signing only; nothing here verifies a token.
//!
//! D93 revised (D107): signed with `ring`, which the dependency tree already holds (the TLS stack),
//! instead of adding `jsonwebtoken`. The token is three fixed parts, written here.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};

use crate::config::services::GithubApp;

/// GitHub accepts a token issued up to a minute ago (clock skew) and living at most ten minutes.
const ISSUED_BEFORE_SECONDS: i64 = 30;
const LIFETIME_SECONDS: i64 = 600;

/// The App id, unless PHP's `empty()` would call it unset.
pub fn app_id(config: &GithubApp) -> Option<&str> {
    config.app_id.as_deref().filter(|id| !matches!(*id, "" | "0"))
}

/// The private key's PEM: the inline one (its literal `\n` and its `\r\n` made line breaks, as PHP
/// does), or else the file at `private_key_path` (under the base path unless absolute). `None`
/// when neither gives one.
pub fn private_key_pem(config: &GithubApp) -> Option<String> {
    if let Some(inline) = config.private_key.as_deref()
        && !inline.trim().is_empty()
    {
        return Some(inline.replace("\r\n", "\n").replace("\\n", "\n"));
    }
    let path = config.private_key_path.as_str();
    if path.is_empty() {
        return None;
    }
    let bytes = path.as_bytes();
    let absolute = path.starts_with('/') || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':');
    let path = if absolute {
        std::path::PathBuf::from(path)
    } else {
        laravel::config().app.base_path.join(path)
    };
    std::fs::read_to_string(path).ok().filter(|pem| !pem.is_empty())
}

/// The key pair of a PEM: `RSA PRIVATE KEY` (PKCS#1, what GitHub hands out) or `PRIVATE KEY`
/// (PKCS#8).
pub fn key_pair(pem: &str) -> Option<RsaKeyPair> {
    let (label, der) = pem_der(pem)?;
    match label {
        "RSA PRIVATE KEY" => RsaKeyPair::from_der(&der).ok(),
        "PRIVATE KEY" => RsaKeyPair::from_pkcs8(&der).ok(),
        _ => None,
    }
}

/// The label and the bytes of the first block of a PEM.
fn pem_der(pem: &str) -> Option<(&str, Vec<u8>)> {
    let mut lines = pem
        .lines()
        .map(str::trim)
        .skip_while(|line| !line.starts_with("-----BEGIN "));
    let label = lines.next()?.strip_prefix("-----BEGIN ")?.strip_suffix("-----")?;
    let mut body = String::new();
    for line in lines {
        if line.starts_with("-----END ") {
            return STANDARD.decode(body).ok().map(|der| (label, der));
        }
        body.push_str(line);
    }
    None
}

/// The App's JWT at `now` (Unix seconds): `iat = now - 30`, `exp = now + 600`, `iss` the App id.
/// `None` when the App id or a usable key is missing.
pub fn app_jwt(config: &GithubApp, now: i64) -> Option<String> {
    let app_id = app_id(config)?;
    let keys = key_pair(&private_key_pem(config)?)?;
    let header = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"RS256"}"#);
    let claims = serde_json::json!({
        "iat": now - ISSUED_BEFORE_SECONDS,
        "exp": now + LIFETIME_SECONDS,
        "iss": app_id,
    });
    let signed = format!("{header}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
    let mut signature = vec![0; keys.public().modulus_len()];
    keys.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        signed.as_bytes(),
        &mut signature,
    )
    .ok()?;
    Some(format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature)))
}
