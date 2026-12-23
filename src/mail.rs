//! The auth mails, worded and laid out as the PHP app sends them: Laravel's `ResetPassword` and
//! `VerifyEmail` notifications rendered by its `notifications::email` template (English).

pub mod layout;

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
            subject: "Reset your password",
            intro: &["You are receiving this email because we received a password reset request for your account."],
            action: "Reset Password",
            url: &self.url,
            outro: &[
                &format!("This password reset link will expire in {TOKEN_LIFETIME_MINUTES} minutes."),
                "If you did not request a password reset, no further action is required.",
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
            subject: "Verify your email address",
            intro: &["Please click the button below to verify your email address."],
            action: "Verify Email Address",
            url: &self.url,
            outro: &["If you did not create an account, no further action is required."],
        }
        .message()
    }
}

/// Laravel's `MailMessage`: greeting, lines, one button, more lines, salutation, and the
/// "having trouble clicking" fine print.
struct NotificationMail<'a> {
    subject: &'a str,
    intro: &'a [&'a str],
    action: &'a str,
    url: &'a str,
    outro: &'a [&'a str],
}

impl NotificationMail<'_> {
    fn message(&self) -> laravel::Result<Message> {
        let html = view(
            "mail.notification",
            data! {
                intro => self.intro,
                action => self.action,
                url => self.url,
                outro => self.outro,
                year => laravel::now().year(),
            },
        );

        Ok(Message::new().subject(self.subject).html(html).text(self.text()))
    }

    /// The plain-text body Laravel's markdown mail renders, byte for byte.
    fn text(&self) -> String {
        let config = laravel::config();
        let app = &config.app;
        let mut text = format!("{}: {}\n\n# Hello!\n\n", app.name, app.url.trim_end_matches('/'));
        for line in self.intro {
            text.push_str(&format!("{line}\n\n"));
        }
        text.push_str(&format!("{}: {}\n\n", self.action, self.url));
        for line in self.outro {
            text.push_str(&format!("{line}\n\n"));
        }
        text.push_str(&format!("Regards,\n{}\n\n", app.name));
        text.push_str(&format!(
            "If you're having trouble clicking the \"{}\" button, copy and paste the URL below\n\
             into your web browser: [{url}]({url})\n\n",
            self.action,
            url = self.url,
        ));
        text.push_str(&format!(
            "© {} {}. All rights reserved.\n",
            laravel::now().year(),
            app.name
        ));
        text
    }
}
