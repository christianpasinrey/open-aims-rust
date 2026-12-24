//! Mails about clients: Spanish, on the `emails.notification` layout, queued.

use laravel::mail::{Mailable, Message};
use laravel::time::Timestamp;

use crate::mail::layout::{Layout, MetaRow, app_link, one_line};
use crate::modules::telegram::php_text::str_limit;

/// The link to create an account in a client's portal, to the invited address.
#[derive(Clone)]
pub struct ClientInvitationMail {
    pub token: String,
    pub client_name: String,
    pub workspace_name: String,
    pub inviter_name: String,
    pub expires_at: Timestamp,
}

/// The token is the credential of the link: it never reaches a log or a failed test's output.
impl std::fmt::Debug for ClientInvitationMail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientInvitationMail")
            .field("token", &"[redacted]")
            .field("client_name", &self.client_name)
            .field("workspace_name", &self.workspace_name)
            .field("inviter_name", &self.inviter_name)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl Mailable for ClientInvitationMail {
    fn build(&self) -> laravel::Result<Message> {
        let by = if self.inviter_name.is_empty() {
            self.workspace_name.clone()
        } else {
            format!("{} ({})", self.inviter_name, self.workspace_name)
        };
        Layout {
            subject: one_line(&format!("Acceso al portal de proyectos de {}", self.workspace_name)),
            heading: "Tu acceso al portal de proyectos",
            intro: format!(
                "{by} te da acceso al portal de {}: podrás seguir el backlog y los sprints de tus proyectos y dejar \
                 comentarios.",
                self.client_name
            ),
            headline: &self.client_name,
            badge: None,
            meta: vec![MetaRow::new(
                "Caduca",
                &self.expires_at.strftime("%d/%m/%Y").to_string(),
            )],
            status: None,
            action_url: app_link(&format!("/portal/invitacion/{}", self.token)),
            action_text: "Crear mi acceso",
            footnote: Some("Si no esperabas este correo, puedes ignorarlo."),
        }
        .message()
    }
}

/// A contact commented on an issue from the portal, to whoever answers for it.
#[derive(Clone, Debug)]
pub struct ClientCommentedMail {
    pub identifier: String,
    pub title: String,
    pub client_name: String,
    pub author_name: String,
    pub body: String,
}

impl Mailable for ClientCommentedMail {
    fn build(&self) -> laravel::Result<Message> {
        Layout {
            subject: one_line(&format!("{} ha comentado en {}", self.client_name, self.identifier)),
            heading: "Comentario del cliente",
            intro: format!(
                "{} ({}) ha escrito: «{}»",
                self.author_name,
                self.client_name,
                str_limit(&self.body, 400)
            ),
            badge: Some(&self.identifier),
            headline: &self.title,
            meta: vec![],
            status: None,
            action_url: app_link(&format!("/issues/{}", self.identifier)),
            action_text: "Ver la tarea",
            footnote: Some("Marca tu respuesta como «Visible para el cliente» si quieres que la lea."),
        }
        .message()
    }
}
