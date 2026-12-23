//! The auth mails, worded and laid out as the PHP app sends them: Laravel's `ResetPassword` and
//! `VerifyEmail` notifications rendered by its `notifications::email` template (English).

pub mod layout;

use laravel::lang;
use laravel::mail::{Mailable, Message};
use laravel::view::{data, view};

use crate::actions::password_broker::TOKEN_LIFETIME_MINUTES;

/// Laravel's `ResetPassword` notification.
#[derive(Debug, Clone)]
pub struct ResetPasswordMail {
    /// `/reset-password/{token}?email=…`.
    pub url: String,
}

impl Mailable for ResetPasswordMail {
    fn build(&self) -> laravel::Result<Message> {
        NotificationMail {
            subject: lang::get!("Reset your password"),
            intro: vec![lang::get!(
                "You are receiving this email because we received a password reset request for your account."
            )],
            action: lang::get!("Reset Password"),
            url: &self.url,
            outro: vec![
                lang::get!(
                    "This password reset link will expire in :count minutes.",
                    count = TOKEN_LIFETIME_MINUTES
                ),
                lang::get!("If you did not request a password reset, no further action is required."),
            ],
        }
        .message()
    }
}

/// Laravel's `VerifyEmail` notification.
#[derive(Debug, Clone)]
pub struct VerifyEmailMail {
    /// The signed `/email/verify/{id}/{hash}` link.
    pub url: String,
}

impl Mailable for VerifyEmailMail {
    fn build(&self) -> laravel::Result<Message> {
        NotificationMail {
            subject: lang::get!("Verify your email address"),
            intro: vec![lang::get!(
                "Please click the button below to verify your email address."
            )],
            action: lang::get!("Verify Email Address"),
            url: &self.url,
            outro: vec![lang::get!(
                "If you did not create an account, no further action is required."
            )],
        }
        .message()
    }
}

/// Laravel's `MailMessage`: greeting, lines, one button, more lines, salutation, and the
/// "having trouble clicking" fine print.
struct NotificationMail<'a> {
    subject: String,
    intro: Vec<String>,
    action: String,
    url: &'a str,
    outro: Vec<String>,
}

impl NotificationMail<'_> {
    fn message(&self) -> laravel::Result<Message> {
        let html = view(
            "mail.notification",
            data! {
                intro => &self.intro,
                action => &self.action,
                url => self.url,
                outro => &self.outro,
                year => laravel::now().year(),
            },
        );

        Ok(Message::new().subject(&self.subject).html(html).text(self.text()))
    }

    /// The plain-text body Laravel's markdown mail renders, byte for byte.
    fn text(&self) -> String {
        let config = laravel::config();
        let app = &config.app;
        let mut text = format!(
            "{}: {}\n\n# {}\n\n",
            app.name,
            app.url.trim_end_matches('/'),
            lang::get!("Hello!")
        );
        for line in &self.intro {
            text.push_str(&format!("{line}\n\n"));
        }
        text.push_str(&format!("{}: {}\n\n", self.action, self.url));
        for line in &self.outro {
            text.push_str(&format!("{line}\n\n"));
        }
        text.push_str(&format!("{}\n{}\n\n", lang::get!("Regards,"), app.name));
        text.push_str(&format!(
            "{} [{url}]({url})\n\n",
            lang::get!(
                "If you're having trouble clicking the \":action\" button, copy and paste the URL below\ninto your web browser:",
                action = self.action
            ),
            url = self.url,
        ));
        text.push_str(&format!(
            "© {} {}. {}\n",
            laravel::now().year(),
            app.name,
            lang::get!("All rights reserved.")
        ));
        text
    }
}
