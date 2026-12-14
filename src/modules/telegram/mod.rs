//! The workspace's Telegram feed (PHP's `App\Support\Telegram`, the three `*TelegramFormatter`s,
//! `IssueMentionResolver` and `WorkspaceTelegram`). Outbound only: nothing reads from Telegram.
//!
//! The functions of `chat`, `format`, `mentions`, `batch_message` and `php_text` are pure: they take
//! what the listeners read and give back text.

pub mod batch_message;
pub mod chat;
pub mod format;
pub mod mentions;
pub mod models;
pub mod notify;
pub mod php_text;
mod php_width;
