//! The PHP app's `emails.notification` layout (Spanish), which its module notifications render, and
//! the helpers their mails share. Links are built from `APP_URL`, never from the request's host (see
//! `password_reset_link::reset_link`): a forged `Host` would otherwise put a valid invitation token
//! in a link to another site.

use laravel::mail::Message;
use laravel::view::{data, view};
use serde_json::Value;

/// `APP_URL` followed by `path`.
pub(crate) fn app_link(path: &str) -> String {
    format!("{}{path}", laravel::config().app.url.trim_end_matches('/'))
}

/// A URL for an `href` and a text node. It is built here from `APP_URL` and a path, and the template
/// prints it with `safe`, because the engine would also escape its slashes.
pub(crate) fn escaped(url: &str) -> String {
    url.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

/// A subject without control characters: a workspace or user name with a line break would make the
/// header invalid, and the send would fail after the row it announces was written.
pub(crate) fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// What `emails.notification` takes (`badge` and the status change are unused by these mails).
pub(crate) struct Layout<'a> {
    pub(crate) subject: String,
    pub(crate) heading: &'a str,
    pub(crate) intro: String,
    pub(crate) headline: &'a str,
    pub(crate) meta: Vec<Value>,
    pub(crate) action_url: String,
    pub(crate) action_text: &'a str,
    pub(crate) footnote: Option<&'a str>,
}

impl Layout<'_> {
    pub(crate) fn message(&self) -> laravel::Result<Message> {
        let html = view(
            "mail.workspace",
            data! {
                heading => self.heading,
                intro => self.intro.as_str(),
                headline => self.headline,
                meta => self.meta.clone(),
                action_url => escaped(&self.action_url),
                action_text => self.action_text,
                footnote => self.footnote,
                app_name => laravel::config().app.name.as_str(),
            },
        );

        Ok(Message::new().subject(one_line(&self.subject)).html(html))
    }
}
