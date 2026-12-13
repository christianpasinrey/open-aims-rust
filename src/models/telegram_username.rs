use std::fmt;

use serde::{Serialize, Serializer};

/// A Telegram handle (PHP's `App\ValueObjects\TelegramUsername`): stored without its `@`, shown
/// with one. PHP's rule: `trim`, every leading `@` off, then 5 to 32 of `[A-Za-z0-9_]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelegramUsername {
    handle: String,
}

/// PHP's `InvalidArgumentException("Invalid Telegram username: {$value}")`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Invalid Telegram username: {0}")]
pub struct InvalidTelegramUsername(pub String);

impl TelegramUsername {
    /// PHP's constructor.
    pub fn parse(value: &str) -> Result<Self, InvalidTelegramUsername> {
        let handle = normalised(value);
        let valid =
            (5..=32).contains(&handle.len()) && handle.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        if !valid {
            return Err(InvalidTelegramUsername(value.to_owned()));
        }
        Ok(Self {
            handle: handle.to_owned(),
        })
    }

    /// What the column stores (PHP's `toDatabase`): the handle without its `@`.
    pub fn to_database(&self) -> &str {
        &self.handle
    }

    /// PHP's cast `set`: what to store for `value`. NULL and `''` store NULL; anything else must be
    /// a valid handle, stored without its `@`.
    pub fn for_storage(value: Option<&str>) -> Result<Option<String>, InvalidTelegramUsername> {
        match value {
            None | Some("") => Ok(None),
            Some(value) => Ok(Some(Self::parse(value)?.handle)),
        }
    }
}

impl fmt::Display for TelegramUsername {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "@{}", self.handle)
    }
}

/// PHP's `jsonSerialize`: `@handle`.
impl Serialize for TelegramUsername {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// PHP's `trim` (space, `\t`, `\n`, `\r`, `\0`, `\x0B`), then `ltrim($value, '@')`.
fn normalised(value: &str) -> &str {
    value
        .trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
        .trim_start_matches('@')
}

/// Serialises the stored column as PHP's cast `get` then `jsonSerialize` do: NULL and `''` are
/// null, a valid value is `@handle`. A stored value PHP's rule refuses makes PHP throw (every page
/// that serialises the user answers 500, inventory quirk 23); here it is written as PHP writes a
/// valid one, `@` and the normalised value, or null when nothing is left (deliberate deviation).
pub fn serialize<S: Serializer>(stored: &Option<String>, serializer: S) -> Result<S::Ok, S::Error> {
    let Some(stored) = stored.as_deref().filter(|stored| !stored.is_empty()) else {
        return serializer.serialize_none();
    };
    match TelegramUsername::parse(stored) {
        Ok(handle) => handle.serialize(serializer),
        Err(_) => match normalised(stored) {
            "" => serializer.serialize_none(),
            handle => serializer.collect_str(&format_args!("@{handle}")),
        },
    }
}
