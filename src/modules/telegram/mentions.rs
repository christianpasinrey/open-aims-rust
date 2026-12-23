//! PHP's `IssueMentionResolver`: who an event pings, or nobody.

use serde_json::Value;

use crate::models::TelegramUsername;

/// The user an activity pings: the assignee of an `assigned`, unless they assigned themselves.
/// PHP compares `(int)` casts, so a missing actor is `0`.
pub fn activity_target(kind: &str, payload: Option<&Value>, actor_user_id: Option<u64>) -> Option<u64> {
    if kind != "assigned" {
        return None;
    }
    let assignee = match payload?.get("user_id")? {
        Value::Null => return None,
        Value::Number(number) => number.as_u64().unwrap_or(0),
        Value::String(text) => text.trim().parse().unwrap_or(0),
        Value::Bool(flag) => u64::from(*flag),
        _ => return None,
    };
    (assignee != actor_user_id.unwrap_or(0) && assignee != 0).then_some(assignee)
}

/// The user a comment pings: the author of the comment it replies to (`None` for a top-level
/// comment or a parent that is gone), unless they reply to themselves.
pub fn comment_target(parent_author: Option<Option<u64>>, author: Option<u64>) -> Option<u64> {
    let parent_author = parent_author?.unwrap_or(0);
    (parent_author != author.unwrap_or(0) && parent_author != 0).then_some(parent_author)
}

/// `@handle` of a stored `users.telegram_username`, or `None`: unset, empty, or not a handle (PHP's
/// cast throws there and fails the write; nobody is pinged instead).
pub fn handle(stored: Option<&str>) -> Option<String> {
    let stored = stored.filter(|stored| !stored.is_empty())?;
    TelegramUsername::parse(stored)
        .ok()
        .map(|username| username.to_string())
}
