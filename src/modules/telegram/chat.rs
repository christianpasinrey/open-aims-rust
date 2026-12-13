//! PHP's `WorkspaceTelegram::resolveChatId`, without its last step.

use serde_json::Value;

/// The chat a workspace's feed goes to, or `None` when it has none: no bot token, the workspace's
/// `settings.telegram.enabled` is not exactly `true`, or its `chat_id` is not a non-empty string.
///
/// D92: PHP falls back to one global channel (`services.telegram.channel`) for every workspace that
/// enabled the feed without naming a chat, which posts one tenant's titles where another reads
/// them. There is no fallback here.
pub fn chat_id(token: Option<&str>, settings: Option<&Value>) -> Option<String> {
    // PHP's `empty()`: unset, `''` and `'0'`.
    if matches!(token, None | Some("" | "0")) {
        return None;
    }
    let telegram = settings?.get("telegram")?;
    if telegram.get("enabled") != Some(&Value::Bool(true)) {
        return None;
    }
    telegram
        .get("chat_id")?
        .as_str()
        .filter(|chat_id| !chat_id.is_empty())
        .map(str::to_owned)
}
