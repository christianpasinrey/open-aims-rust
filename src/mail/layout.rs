//! The PHP app's `emails.notification` layout (Spanish), which its module notifications render, and
//! the helpers their mails share. Links are built from `APP_URL`, never from the request's host (see
//! `password_reset_link::reset_link`): a forged `Host` would otherwise put a valid invitation token
//! in a link to another site.

use laravel::mail::Message;
use laravel::view::{data, view};
use serde_json::{Value, json};

/// `APP_URL` followed by `path`.
pub(crate) fn app_link(path: &str) -> String {
    format!("{}{path}", laravel::config().app.url.trim_end_matches('/'))
}

/// Blade's `e()`: PHP's `htmlspecialchars` with `ENT_QUOTES` (`&#039;` for `'`). Every value of the
/// layout goes through it and the template prints it with `safe`, so the body is Blade's byte for
/// byte (the engine's own escaping writes `&#x27;` and also escapes `/`).
pub(crate) fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

/// A subject without control characters: a workspace or user name, an issue title or a project name
/// with a line break would make the header invalid, and the send would fail after the row it
/// announces was written.
pub(crate) fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// One `label`/`value` row under the headline.
pub(crate) struct MetaRow {
    label: String,
    value: String,
}

impl MetaRow {
    pub(crate) fn new(label: &str, value: &str) -> Self {
        Self {
            label: label.to_owned(),
            value: value.to_owned(),
        }
    }
}

/// What `emails.notification` takes.
pub(crate) struct Layout<'a> {
    pub(crate) subject: String,
    pub(crate) heading: &'a str,
    pub(crate) intro: String,
    /// The monospace badge above the headline (an issue's identifier).
    pub(crate) badge: Option<&'a str>,
    pub(crate) headline: &'a str,
    pub(crate) meta: Vec<MetaRow>,
    /// A state change, from and to; `None` on a side prints `—`, and the block shows only when a
    /// side is set (PHP's `!empty($statusFrom) || !empty($statusTo)`).
    pub(crate) status: Option<(Option<&'a str>, Option<&'a str>)>,
    /// Empty for a mail with nothing to open: no button.
    pub(crate) action_url: String,
    pub(crate) action_text: &'a str,
    pub(crate) footnote: Option<&'a str>,
}

impl Layout<'_> {
    pub(crate) fn message(&self) -> laravel::Result<Message> {
        let (status_from, status_to) = self.status.unwrap_or((None, None));
        let meta: Vec<Value> = self
            .meta
            .iter()
            .map(|row| json!({ "label": escaped(&row.label), "value": escaped(&row.value) }))
            .collect();
        let html = view(
            "mail.workspace",
            data! {
                heading => escaped(self.heading),
                intro => escaped(&self.intro),
                badge => self.badge.map(escaped),
                headline => escaped(self.headline),
                meta => meta,
                status_from => status_from.map(escaped),
                status_to => status_to.map(escaped),
                action_url => escaped(&self.action_url),
                action_text => escaped(self.action_text),
                footnote => self.footnote.map(escaped),
                app_name => escaped(&laravel::config().app.name),
            },
        );

        Ok(Message::new().subject(one_line(&self.subject)).html(html))
    }
}
