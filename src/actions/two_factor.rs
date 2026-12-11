//! Two-factor authentication as Fortify's `TwoFactorAuthenticatable` with its google2fa provider:
//! TOTP (RFC 6238, HMAC-SHA-1, 6 digits, 30-second steps, one step either side), 16-character
//! base32 secrets and 8 recovery codes, both stored encrypted with the application key.
//!
//! Fortify's columns written by the PHP app use Laravel's encrypter, which this one can't read: such
//! a value is "two-factor enabled but unusable", and the login refuses it rather than skipping the
//! second factor.

use hmac::{Hmac, KeyInit, Mac};
use laravel::cache;
use laravel::crypt;
use laravel::db;
use laravel::model::update;
use laravel::time::ToSpan;
use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::models::User;
use crate::oauth::tokens;

pub const INVALID_CODE: &str = "The provided two factor authentication code was invalid.";
pub const INVALID_RECOVERY_CODE: &str = "The provided two factor recovery code was invalid.";
pub const UNUSABLE: &str =
    "Two-factor authentication for this account must be set up again. Please contact an administrator.";

/// Fortify's `secret-length` default, in base32 characters (80 bits).
const SECRET_LENGTH: usize = 16;
const RECOVERY_CODES: usize = 8;
const STEP_SECONDS: i64 = 30;
const DIGITS: u32 = 6;
/// google2fa's default window: a code is accepted one step before and after the current one.
const WINDOW: i64 = 1;
const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// A stored secret or recovery list that the current key can't decrypt.
#[derive(Debug, thiserror::Error)]
#[error("the stored two-factor credentials cannot be decrypted")]
pub struct Unreadable;

/// Whether the login must ask this user for a second factor: Fortify with the `confirm` option
/// challenges only a user who has a secret and has confirmed it.
pub fn requires_challenge(user: &User) -> bool {
    user.two_factor_secret.is_some() && user.two_factor_confirmed_at.is_some()
}

/// The user's decrypted secret, `None` when two-factor was never enabled.
pub fn secret(user: &User) -> Result<Option<String>, Unreadable> {
    user.two_factor_secret
        .as_deref()
        .map(|stored| crypt::decrypt_string(stored).map_err(|_| Unreadable))
        .transpose()
}

/// The user's decrypted recovery codes, `None` when there are none.
pub fn recovery_codes(user: &User) -> Result<Option<Vec<String>>, Unreadable> {
    user.two_factor_recovery_codes
        .as_deref()
        .map(|stored| {
            let json = crypt::decrypt_string(stored).map_err(|_| Unreadable)?;
            serde_json::from_str(&json).map_err(|_| Unreadable)
        })
        .transpose()
}

/// Fortify's `EnableTwoFactorAuthentication`: a new secret and recovery codes, unless the user
/// already has a secret and `force` is off. As in Fortify, a forced re-enable keeps
/// `two_factor_confirmed_at`, so the new secret is enforced at once.
pub async fn enable(user: &mut User, force: bool) -> laravel::Result<()> {
    let replacing = user.two_factor_secret.is_some();
    if replacing && !force {
        return Ok(());
    }

    let secret = crypt::encrypt_string(&new_secret()?)?;
    let codes = encrypt_codes(&new_recovery_codes())?;
    // Replacing a secret retires the remember cookies in the same write, so no failure can leave the
    // new secret enforced while an older cookie still skips it...
    if replacing {
        // A new secret is a credential change: the user's OAuth grants end in the same write...
        db::transaction(async |_| {
            update!(user {
                two_factor_secret: Some(secret.clone()),
                two_factor_recovery_codes: Some(codes.clone()),
                remember_token: new_remember_token(),
            })
            .await?;
            tokens::revoke_all_for_user(user.id).await
        })
        .await?;
    } else {
        update!(user {
            two_factor_secret: Some(secret),
            two_factor_recovery_codes: Some(codes),
        })
        .await?;
    }

    Ok(())
}

/// Fortify's `ConfirmTwoFactorAuthentication`: marks two-factor confirmed when `code` is valid for
/// the user's secret. Returns whether it was.
pub async fn confirm(user: &mut User, code: Option<&str>) -> laravel::Result<bool> {
    let Some(code) = code.filter(|code| !code.is_empty()) else {
        return Ok(false);
    };
    let Some(secret) = secret(user)? else {
        return Ok(false);
    };
    if !verify(&secret, code).await? {
        return Ok(false);
    }

    // One write: two-factor is never confirmed while older remember cookies still sign in...
    // ...as does a second factor that starts being required.
    db::transaction(async |_| {
        update!(user {
            two_factor_confirmed_at: laravel::now(),
            remember_token: new_remember_token(),
        })
        .await?;
        tokens::revoke_all_for_user(user.id).await
    })
    .await?;

    Ok(true)
}

/// A new remember token: "remember me" cookies issued before the second factor was required (or
/// before its secret changed), this device's included, no longer sign the user in, so the next
/// sign-in meets the challenge. The current session is not affected.
fn new_remember_token() -> String {
    laravel::str::random(60)
}

/// Fortify's `DisableTwoFactorAuthentication` with the `confirm` option: clears all three columns.
pub async fn disable(user: &mut User) -> laravel::Result<()> {
    if user.two_factor_secret.is_none()
        && user.two_factor_recovery_codes.is_none()
        && user.two_factor_confirmed_at.is_none()
    {
        return Ok(());
    }

    update!(user {
        two_factor_secret: None::<String>,
        two_factor_recovery_codes: None::<String>,
        two_factor_confirmed_at: None::<laravel::time::Timestamp>,
    })
    .await?;

    Ok(())
}

/// Fortify's `GenerateNewRecoveryCodes`.
pub async fn regenerate_recovery_codes(user: &mut User) -> laravel::Result<()> {
    let codes = encrypt_codes(&new_recovery_codes())?;
    update!(user {
        two_factor_recovery_codes: Some(codes)
    })
    .await?;

    Ok(())
}

/// Whether `code` is a valid TOTP for `secret` now, within the window, and not already accepted.
///
/// An accepted step is claimed in the cache until it leaves the window, so its code can't be used a
/// second time; the claim is atomic, so two requests racing with one code can't both pass. The key
/// holds a hash of the secret, never the secret.
pub async fn verify(secret: &str, code: &str) -> laravel::Result<bool> {
    let now = laravel::now().timestamp().as_second();
    let current = now.div_euclid(STEP_SECONDS);

    let Some(step) = (current - WINDOW..=current + WINDOW).find(|&step| code_matches(secret, step, code)) else {
        return Ok(false);
    };

    let claim = format!("two-factor:used:{}:{step}", fingerprint(secret));
    let lifetime = (STEP_SECONDS * (2 * WINDOW + 1)).seconds();

    cache::add(&claim, true, lifetime).await
}

/// The TOTP code of `secret` for the instant `unix_seconds`, `None` for a secret that isn't base32.
pub fn code_at(secret: &str, unix_seconds: i64) -> Option<String> {
    code_for_step(secret, unix_seconds.div_euclid(STEP_SECONDS))
}

/// Fortify's `RecoveryCode::replaceRecoveryCode` after a successful match: the code is swapped for a
/// new one. Returns whether `code` was one of the user's codes and this request used it; the swap
/// only applies if the stored list is still the one that was read, so a code is never used twice.
pub async fn use_recovery_code(user: &User, code: &str) -> laravel::Result<bool> {
    let Some(stored) = user.two_factor_recovery_codes.clone() else {
        return Ok(false);
    };
    let codes = recovery_codes(user)?.unwrap_or_default();
    let Some(used) = codes
        .iter()
        .find(|candidate| candidate.as_bytes().ct_eq(code.as_bytes()).into())
    else {
        return Ok(false);
    };

    let replaced: Vec<String> = codes
        .iter()
        .map(|candidate| {
            if candidate == used {
                new_recovery_code()
            } else {
                candidate.clone()
            }
        })
        .collect();
    let swapped = update!(
        User::query().filter(User::id.eq(user.id) & User::two_factor_recovery_codes.eq(stored)) {
            two_factor_recovery_codes: Some(encrypt_codes(&replaced)?),
        }
    )
    .await?;

    Ok(swapped == 1)
}

/// google2fa's `getQRCodeUrl`, in its parameter order.
pub fn qr_code_url(issuer: &str, email: &str, secret: &str) -> String {
    let issuer = raw_url_encode(issuer);
    format!(
        "otpauth://totp/{issuer}:{}?secret={secret}&issuer={issuer}&algorithm=SHA1&digits={DIGITS}&period={STEP_SECONDS}",
        raw_url_encode(email),
    )
}

/// The QR code of `url` as inline SVG, with Fortify's size and colours (192 px, no margin, slate on
/// white) and without the XML declaration, as Fortify trims it.
pub fn qr_code_svg(url: &str) -> laravel::Result<String> {
    let code =
        QrCode::with_error_correction_level(url, EcLevel::L).map_err(|error| laravel::Error::msg(error.to_string()))?;
    let svg = code
        .render()
        .min_dimensions(192, 192)
        .quiet_zone(false)
        .dark_color(svg::Color("#2d3748"))
        .light_color(svg::Color("#ffffff"))
        .build();

    Ok(match svg.split_once("?>") {
        Some((_, rest)) => rest.to_owned(),
        None => svg,
    })
}

fn code_matches(secret: &str, step: i64, code: &str) -> bool {
    code_for_step(secret, step).is_some_and(|expected| bool::from(expected.as_bytes().ct_eq(code.as_bytes())))
}

fn code_for_step(secret: &str, step: i64) -> Option<String> {
    let key = base32_decode(secret)?;
    let mut mac = Hmac::<Sha1>::new_from_slice(&key).ok()?;
    mac.update(&step.to_be_bytes());
    let hash = mac.finalize().into_bytes();

    let offset = usize::from(hash[hash.len() - 1] & 0x0f);
    let binary = u32::from_be_bytes([hash[offset], hash[offset + 1], hash[offset + 2], hash[offset + 3]]) & 0x7fff_ffff;

    Some(format!(
        "{:0width$}",
        binary % 10u32.pow(DIGITS),
        width = DIGITS as usize
    ))
}

/// RFC 4648 base32 without padding, upper case, as google2fa decodes it.
fn base32_decode(encoded: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(encoded.len() * 5 / 8);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for symbol in encoded.bytes() {
        let value = BASE32.iter().position(|&candidate| candidate == symbol)?;
        buffer = (buffer << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }

    (!bytes.is_empty()).then_some(bytes)
}

/// google2fa's `generateSecretKey`: each character drawn uniformly from the base32 alphabet.
fn new_secret() -> laravel::Result<String> {
    let mut random = [0u8; SECRET_LENGTH];
    getrandom::fill(&mut random).map_err(|error| laravel::Error::msg(error.to_string()))?;

    Ok(random
        .iter()
        .map(|byte| char::from(BASE32[usize::from(byte & 0x1f)]))
        .collect())
}

/// Fortify's `RecoveryCode::generate`: two random 10-character alphanumeric halves.
fn new_recovery_code() -> String {
    format!("{}-{}", laravel::str::random(10), laravel::str::random(10))
}

fn new_recovery_codes() -> Vec<String> {
    (0..RECOVERY_CODES).map(|_| new_recovery_code()).collect()
}

fn encrypt_codes(codes: &[String]) -> laravel::Result<String> {
    crypt::encrypt_string(&serde_json::to_string(codes)?)
}

fn fingerprint(secret: &str) -> String {
    hex::encode(Sha256::digest(secret.as_bytes()))
}

/// PHP's `rawurlencode`: everything but unreserved characters is percent-encoded.
fn raw_url_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238 appendix B, SHA-1 seed `12345678901234567890`, truncated to google2fa's 6 digits.
    #[test]
    fn codes_match_the_rfc_6238_vectors() {
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        for (time, expected) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
            (20_000_000_000, "353130"),
        ] {
            assert_eq!(code_at(secret, time).as_deref(), Some(expected), "at {time}");
        }
    }

    #[test]
    fn a_secret_outside_the_alphabet_has_no_code() {
        assert_eq!(code_at("test-secret", 59), None);
    }

    #[test]
    fn the_otpauth_url_follows_google2fa() {
        assert_eq!(
            qr_code_url("My App", "ada+1@example.test", "JBSWY3DPEHPK3PXP"),
            "otpauth://totp/My%20App:ada%2B1%40example.test?secret=JBSWY3DPEHPK3PXP&issuer=My%20App&algorithm=SHA1&digits=6&period=30"
        );
    }
}
