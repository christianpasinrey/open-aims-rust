//! PHP's `NewProjectNotification` and `ProjectStatusChangedNotification`
//! (`app/Modules/Projects/Notifications/`): Spanish, on the `emails.notification` layout, queued.
//! Rendered when they are queued (PHP renders when the queue sends them, from the re-fetched project).

use laravel::mail::{Mailable, Message};

use crate::mail::layout::{Layout, MetaRow, app_link};

/// PHP's `ProjectState::labelFor`: the Spanish label of a known state, the value itself otherwise.
pub fn state_label(state: Option<&str>) -> Option<String> {
    let state = state?;
    Some(
        match state {
            "backlog" => "Backlog",
            "planned" => "Planificado",
            "started" => "En curso",
            "paused" => "En pausa",
            "completed" => "Completado",
            "canceled" => "Cancelado",
            other => other,
        }
        .to_owned(),
    )
}

/// `NewProjectNotification`, to every other member of the workspace.
#[derive(Debug, Clone)]
pub struct NewProjectMail {
    pub slug: String,
    pub name: String,
    /// The project's `state` column, shown through [`state_label`] as `Estado`.
    pub state: Option<String>,
    /// The name of who created it; `None` reads "Se ha creado un proyecto nuevo.".
    pub actor_name: Option<String>,
}

impl Mailable for NewProjectMail {
    fn build(&self) -> laravel::Result<Message> {
        let mut meta = Vec::new();
        if let Some(actor) = &self.actor_name {
            meta.push(MetaRow::new("Creado por", actor));
        }
        if let Some(state) = state_label(self.state.as_deref()) {
            meta.push(MetaRow::new("Estado", &state));
        }
        Layout {
            subject: format!("Nuevo proyecto: {}", self.name),
            heading: "Nuevo proyecto",
            intro: match &self.actor_name {
                Some(actor) => format!("{actor} ha creado un proyecto nuevo."),
                None => "Se ha creado un proyecto nuevo.".to_owned(),
            },
            badge: None,
            headline: &self.name,
            meta,
            status: None,
            action_url: app_link(&format!("/projects/{}", self.slug)),
            action_text: "Ver proyecto",
            footnote: None,
        }
        .message()
    }
}

/// `ProjectStatusChangedNotification`, to the project's creator.
#[derive(Debug, Clone)]
pub struct ProjectStatusChangedMail {
    pub slug: String,
    pub name: String,
    /// The `state` values before and after (labelled here); `None` prints PHP's `—`.
    pub from_state: Option<String>,
    pub to_state: Option<String>,
    /// The name of who changed it; `None` leaves out `Cambiado por`.
    pub actor_name: Option<String>,
}

impl Mailable for ProjectStatusChangedMail {
    fn build(&self) -> laravel::Result<Message> {
        let meta = self
            .actor_name
            .iter()
            .map(|actor| MetaRow::new("Cambiado por", actor))
            .collect();
        let from = state_label(self.from_state.as_deref());
        let to = state_label(self.to_state.as_deref());
        Layout {
            subject: format!("Cambio de estado: {}", self.name),
            heading: "Cambio de estado del proyecto",
            intro: "El estado de un proyecto del que eres responsable ha cambiado.".to_owned(),
            badge: None,
            headline: &self.name,
            meta,
            status: Some((from.as_deref(), to.as_deref())),
            action_url: app_link(&format!("/projects/{}", self.slug)),
            action_text: "Ver proyecto",
            footnote: None,
        }
        .message()
    }
}
