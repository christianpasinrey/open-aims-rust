use laravel::crypt::Encrypted;
use laravel::db::{Condition, Json};
use laravel::model::{Column, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::Team;

pub const INCIDENT: &str = "incidencia";
pub const QUESTION: &str = "duda";
pub const IMPROVEMENT: &str = "mejora";

/// The form of a project: where it may be embedded and which team gets what it sends.
#[model]
pub struct SupportWidget {
    pub id: u64,
    pub workspace_id: u64,
    pub project_id: u64,
    pub team_id: u64,
    /// Travels in the page that embeds the form: it names the form, it proves nothing.
    pub public_key: String,
    /// Signs who the client's user is ([`super::identity`]).
    #[serde(skip)]
    pub secret: Encrypted<String>,
    #[default]
    pub secret_revealed: bool,
    pub allowed_origins: Json<Vec<String>>,
    #[default]
    pub enabled: bool,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl SupportWidget {
    pub fn allows(&self, origin: &str) -> bool {
        self.allowed_origins.iter().any(|allowed| allowed == origin)
    }
}

impl WorkspaceOwned for SupportWidget {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(SupportWidget::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Project, _>(SupportWidget::project_id),
        Reference::parent::<Team, _>(SupportWidget::team_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[
        SupportWidget::project_id.name(),
        SupportWidget::public_key.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        SupportWidget::workspace_id.eq(workspace_id)
    }
}

/// Who sent an issue through the form, and from where. Owned through the issue.
#[model]
pub struct SupportTicket {
    pub id: u64,
    pub issue_id: u64,
    pub support_widget_id: Option<u64>,
    pub kind: String,
    pub reporter_name: Option<String>,
    pub reporter_email: Option<String>,
    pub reporter_external_id: Option<String>,
    /// The client's server signed who it is. An address typed in the form is never written to.
    #[default]
    pub verified: bool,
    pub page_url: Option<String>,
    pub user_agent: Option<String>,
    pub app_version: Option<String>,
    pub viewport: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for SupportTicket {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(SupportTicket::issue_id),
        Reference::parent::<SupportWidget, _>(SupportTicket::support_widget_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[SupportTicket::issue_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(SupportTicket::issue_id, workspace_id)
    }
}

/// A screenshot, owned through its ticket.
#[model]
pub struct SupportTicketFile {
    pub id: u64,
    pub support_ticket_id: u64,
    pub disk: String,
    pub path: String,
    pub original_name: String,
    pub mime: String,
    pub size: u32,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for SupportTicketFile {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] =
        &[Reference::parent::<SupportTicket, _>(SupportTicketFile::support_ticket_id)];
    const IMMUTABLE: &'static [&'static str] = &[SupportTicketFile::support_ticket_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, SupportTicket>(SupportTicketFile::support_ticket_id, workspace_id)
    }
}
