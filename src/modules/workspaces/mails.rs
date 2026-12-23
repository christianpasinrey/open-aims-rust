//! The three workspace mails, as the PHP app's notifications send them: Spanish, on its
//! `emails.notification` layout (`crate::mail::layout`), queued (the notifications are
//! `ShouldQueue`).

use crate::mail::layout::{Layout, MetaRow, app_link};
use laravel::mail::{Mailable, Message};
use laravel::time::Timestamp;

fn app_name() -> String {
    laravel::config().app.name.clone()
}

/// `WorkspaceInvitationNotification`, to the invited address (an on-demand route in PHP).
#[derive(Clone)]
pub struct WorkspaceInvitationMail {
    pub token: String,
    pub workspace_name: String,
    pub inviter_name: String,
    pub email: String,
    pub expires_at: Timestamp,
}

/// The token is the credential of the link: it never reaches a log or a failed test's output.
impl std::fmt::Debug for WorkspaceInvitationMail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceInvitationMail")
            .field("token", &"[redacted]")
            .field("workspace_name", &self.workspace_name)
            .field("inviter_name", &self.inviter_name)
            .field("email", &self.email)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl Mailable for WorkspaceInvitationMail {
    fn build(&self) -> laravel::Result<Message> {
        let app = app_name();
        let by = format!("{} te ha invitado", self.inviter_name);
        Layout {
            subject: format!("Invitación a {} en {app}", self.workspace_name),
            heading: "Te han invitado a un espacio de trabajo",
            intro: format!(
                "{by} a unirte al espacio de trabajo «{}» en {app}.",
                self.workspace_name
            ),
            headline: &self.workspace_name,
            badge: None,
            meta: vec![
                MetaRow::new("Para", &self.email),
                MetaRow::new("Caduca", &self.expires_at.strftime("%d/%m/%Y %H:%M").to_string()),
            ],
            status: None,
            action_url: app_link(&format!("/invite/{}", self.token)),
            action_text: "Aceptar invitación",
            footnote: Some("Si no esperabas esta invitación, puedes ignorar este correo."),
        }
        .message()
    }
}

/// `WorkspaceJoinRequestNotification`, to each owner and admin.
#[derive(Debug, Clone)]
pub struct WorkspaceJoinRequestMail {
    pub workspace_name: String,
    pub requester_name: String,
}

impl Mailable for WorkspaceJoinRequestMail {
    fn build(&self) -> laravel::Result<Message> {
        Layout {
            subject: format!("Solicitud para unirse a {}", self.workspace_name),
            heading: "Nueva solicitud de acceso",
            intro: format!(
                "{} ha solicitado unirse al espacio de trabajo «{}».",
                self.requester_name, self.workspace_name
            ),
            headline: &self.workspace_name,
            badge: None,
            meta: vec![MetaRow::new("Solicitante", &self.requester_name)],
            status: None,
            action_url: app_link("/workspace/members"),
            action_text: "Revisar solicitudes",
            footnote: Some("Recibes este correo porque administras este espacio de trabajo."),
        }
        .message()
    }
}

/// `WorkspaceJoinDecisionNotification`, to the requester.
#[derive(Debug, Clone)]
pub struct WorkspaceJoinDecisionMail {
    pub workspace_name: String,
    pub approved: bool,
}

impl Mailable for WorkspaceJoinDecisionMail {
    fn build(&self) -> laravel::Result<Message> {
        let layout = if self.approved {
            Layout {
                subject: format!("Aceptado en {}", self.workspace_name),
                heading: "Solicitud aprobada",
                intro: format!("Ya formas parte del espacio de trabajo «{}».", self.workspace_name),
                headline: &self.workspace_name,
                badge: None,
                meta: Vec::new(),
                status: None,
                action_url: app_link("/issues"),
                action_text: "Ir a la app",
                footnote: None,
            }
        } else {
            Layout {
                subject: format!("Solicitud no aceptada — {}", self.workspace_name),
                heading: "Solicitud no aceptada",
                intro: format!(
                    "Tu solicitud para unirte a «{}» no ha sido aceptada.",
                    self.workspace_name
                ),
                headline: &self.workspace_name,
                badge: None,
                meta: Vec::new(),
                status: None,
                action_url: app_link("/onboarding"),
                action_text: "Explorar espacios de trabajo",
                footnote: None,
            }
        };
        layout.message()
    }
}
