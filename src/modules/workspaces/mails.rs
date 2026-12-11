//! The three workspace mails, as the PHP app's notifications send them: Spanish, on its
//! `emails.notification` layout, queued (the notifications are `ShouldQueue`). Links are built from
//! `APP_URL`, never from the request's host (see `password_reset_link::reset_link`): a forged `Host`
//! would otherwise put a valid invitation token in a link to another site.

use laravel::mail::{Mailable, Message};
use laravel::time::Timestamp;
use laravel::view::{data, view};
use serde_json::{Value, json};

/// `APP_URL` followed by `path`.
fn app_link(path: &str) -> String {
    format!("{}{path}", laravel::config().app.url.trim_end_matches('/'))
}

/// A URL for an `href` and a text node. It is built here from `APP_URL` and a path, and the template
/// prints it with `safe`, because the engine would also escape its slashes.
fn escaped(url: &str) -> String {
    url.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

/// A subject without control characters: a workspace or user name with a line break would make the
/// header invalid, and the send would fail after the row it announces was written.
fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// What `emails.notification` takes (`badge` and the status change are unused by these mails).
struct Layout<'a> {
    subject: String,
    heading: &'a str,
    intro: String,
    headline: &'a str,
    meta: Vec<Value>,
    action_url: String,
    action_text: &'a str,
    footnote: Option<&'a str>,
}

impl Layout<'_> {
    fn message(&self) -> laravel::Result<Message> {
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
            heading: "Te han invitado a un workspace",
            intro: format!("{by} a unirte al workspace «{}» en {app}.", self.workspace_name),
            headline: &self.workspace_name,
            meta: vec![
                json!({ "label": "Para", "value": self.email }),
                json!({ "label": "Caduca", "value": self.expires_at.strftime("%d/%m/%Y %H:%M").to_string() }),
            ],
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
                "{} ha solicitado unirse al workspace «{}».",
                self.requester_name, self.workspace_name
            ),
            headline: &self.workspace_name,
            meta: vec![json!({ "label": "Solicitante", "value": self.requester_name })],
            action_url: app_link("/workspace/members"),
            action_text: "Revisar solicitudes",
            footnote: Some("Recibes este correo porque administras este workspace."),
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
                intro: format!("Ya formas parte del workspace «{}».", self.workspace_name),
                headline: &self.workspace_name,
                meta: Vec::new(),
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
                meta: Vec::new(),
                action_url: app_link("/onboarding"),
                action_text: "Explorar workspaces",
                footnote: None,
            }
        };
        layout.message()
    }
}
