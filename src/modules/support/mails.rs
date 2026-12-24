use laravel::mail::{Mailable, Message};

use crate::mail::layout::{Layout, app_link};
use crate::modules::telegram::php_text::str_limit;

/// To whoever answers for the project. Only the identifier and the subject: the client's users may be
/// patients.
#[derive(Clone, Debug)]
pub struct TicketReceivedMail {
    pub identifier: String,
    pub title: String,
    pub project_name: String,
}

impl Mailable for TicketReceivedMail {
    fn build(&self) -> laravel::Result<Message> {
        Layout {
            subject: format!("Nuevo ticket de soporte: {}", self.identifier),
            heading: "Nuevo ticket de soporte",
            intro: format!(
                "Ha llegado un ticket al proyecto «{}». Está en «Por revisar».",
                self.project_name
            ),
            badge: Some(&self.identifier),
            headline: &self.title,
            meta: vec![],
            status: None,
            action_url: app_link(&format!("/issues/{}", self.identifier)),
            action_text: "Revisar el ticket",
            footnote: None,
        }
        .message()
    }
}

/// To the client's user who sent a ticket: the team's answer, or that it is solved.
#[derive(Clone, Debug)]
pub struct TicketReplyMail {
    pub title: String,
    pub project_name: String,
    /// `None` when the ticket was solved.
    pub reply: Option<String>,
}

impl Mailable for TicketReplyMail {
    fn build(&self) -> laravel::Result<Message> {
        let (subject, heading, intro) = match &self.reply {
            Some(reply) => (
                "Respuesta a tu consulta",
                "Tienes una respuesta",
                str_limit(reply, 2000),
            ),
            None => (
                "Resuelto",
                "Hemos resuelto tu consulta",
                format!(
                    "Hemos dado por resuelta tu consulta sobre {}. Si el problema continúa, envíanos un nuevo \
                     ticket desde la aplicación.",
                    self.project_name
                ),
            ),
        };
        Layout {
            subject: format!("{subject}: {}", self.title),
            heading,
            intro,
            badge: None,
            headline: &self.title,
            meta: vec![],
            status: None,
            // They have no account to open anything with.
            action_url: String::new(),
            action_text: "",
            footnote: Some("Has recibido este correo porque enviaste una consulta de soporte."),
        }
        .message()
    }
}
