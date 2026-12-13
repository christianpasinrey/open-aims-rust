//! PHP's `IssueAssignedNotification` and `IssueStatusChangedNotification`
//! (`app/Modules/Issues/Notifications/`): Spanish, on the `emails.notification` layout, queued.
//! Rendered when they are queued (PHP renders when the queue sends them, from the re-fetched issue).

use laravel::mail::{Mailable, Message};

use crate::mail::layout::{Layout, MetaRow, app_link};

/// `IssueAssignedNotification`, to the new assignee.
#[derive(Debug, Clone)]
pub struct IssueAssignedMail {
    /// `TEAM-N` (PHP's `Issue::identifier()`).
    pub identifier: String,
    pub title: String,
    /// The name of who assigned it; `None` reads "Se te ha asignado esta incidencia.".
    pub actor_name: Option<String>,
    /// The issue's workflow state, shown as `Estado` when there is one.
    pub state_name: Option<String>,
}

impl Mailable for IssueAssignedMail {
    fn build(&self) -> laravel::Result<Message> {
        let mut meta = Vec::new();
        if let Some(actor) = &self.actor_name {
            meta.push(MetaRow::new("Asignada por", actor));
        }
        if let Some(state) = &self.state_name {
            meta.push(MetaRow::new("Estado", state));
        }
        Layout {
            subject: format!("Se te ha asignado {}: {}", self.identifier, self.title),
            heading: "Se te ha asignado una incidencia",
            intro: match &self.actor_name {
                Some(actor) => format!("{actor} te ha asignado esta incidencia."),
                None => "Se te ha asignado esta incidencia.".to_owned(),
            },
            badge: Some(&self.identifier),
            headline: &self.title,
            meta,
            status: None,
            action_url: app_link(&format!("/issues/{}", self.identifier)),
            action_text: "Ver incidencia",
            footnote: None,
        }
        .message()
    }
}

/// `IssueStatusChangedNotification`, to the issue's creator.
#[derive(Debug, Clone)]
pub struct IssueStatusChangedMail {
    pub identifier: String,
    pub title: String,
    /// The state names before and after; `None` prints PHP's `—`.
    pub from_state: Option<String>,
    pub to_state: Option<String>,
    /// The name of who changed it; `None` (an automatic transition) leaves out `Cambiado por`.
    pub actor_name: Option<String>,
}

impl Mailable for IssueStatusChangedMail {
    fn build(&self) -> laravel::Result<Message> {
        let meta = self
            .actor_name
            .iter()
            .map(|actor| MetaRow::new("Cambiado por", actor))
            .collect();
        Layout {
            subject: format!("Cambio de estado en {}: {}", self.identifier, self.title),
            heading: "Cambio de estado",
            intro: "El estado de una incidencia que creaste ha cambiado.".to_owned(),
            badge: Some(&self.identifier),
            headline: &self.title,
            meta,
            status: Some((self.from_state.as_deref(), self.to_state.as_deref())),
            action_url: app_link(&format!("/issues/{}", self.identifier)),
            action_text: "Ver incidencia",
            footnote: None,
        }
        .message()
    }
}
