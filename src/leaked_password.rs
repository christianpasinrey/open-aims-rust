//! PHP's `Password::uncompromised()`: refuses a password that appears in a known data leak. The
//! framework has no such rule.

use laravel::http::client;
use laravel::prelude::*;
use laravel::validation::{Field, RuleError, ValidationRule};
use sha1::{Digest, Sha1};

/// How long to wait for the leak service. PHP waits 30 seconds, as long as a whole request may take
/// here.
const TIMEOUT_SECONDS: i64 = 5;

/// Whether passwords are checked against known leaks: in production only, as PHP's
/// `Password::defaults`.
pub struct LeakedPasswordCheck {
    pub enabled: bool,
}

/// Refuses a password seen in a data leak. Goes after the other password rules with `bail`, so only
/// a password that passes them is looked up.
///
/// The service receives the first five characters of the password's SHA-1, never the password. When
/// it can't be reached the password is accepted, as in PHP.
pub struct NotLeaked;

impl ValidationRule for NotLeaked {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(password) = field.value.and_then(|value| value.as_str()) else {
            return Ok(());
        };
        if !laravel::resolve::<LeakedPasswordCheck>().await?.enabled {
            return Ok(());
        }
        match is_leaked(password).await {
            Ok(false) => Ok(()),
            Ok(true) => {
                Err(field
                    .reject("The given :attribute has appeared in a data leak. Please choose a different :attribute."))
            }
            Err(error) => {
                laravel::report(error);
                Ok(())
            }
        }
    }
}

async fn is_leaked(password: &str) -> laravel::Result<bool> {
    let hash = hex::encode_upper(Sha1::digest(password.as_bytes()));
    let (prefix, suffix) = hash.split_at(5);
    let answer = client::get(format!("https://api.pwnedpasswords.com/range/{prefix}"))
        // Pads the answer with entries that count 0, so its size does not tell the prefix...
        .header("Add-Padding", "true")
        .timeout(TIMEOUT_SECONDS.seconds())
        .ensure_successful()
        .await?;

    Ok(answer.text().lines().any(|line| {
        line.trim()
            .split_once(':')
            .is_some_and(|(found, count)| found == suffix && count != "0")
    }))
}
