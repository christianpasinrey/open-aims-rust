use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{JoinRow, Reference, WorkspaceOwned, owned_through};
use crate::modules::teams::models::Team;

pub const PERSON: &str = "persona";
pub const COMPANY: &str = "empresa";

/// A client of the workspace: a person or a company, with projects and contacts who sign in to the
/// portal (`users.client_id`).
#[model]
pub struct Client {
    pub id: u64,
    pub workspace_id: u64,
    #[column("type")]
    #[serde(rename = "type")]
    pub kind: String,
    /// `lead` or `cliente`.
    #[default]
    pub status: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub company_name: Option<String>,
    /// Whom to ask for in a company.
    pub contact_name: Option<String>,
    pub tax_id: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub archived_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl Client {
    pub fn display_name(&self) -> String {
        let part = |name: &Option<String>| name.clone().unwrap_or_default();
        if self.kind == COMPANY {
            return part(&self.company_name);
        }
        format!("{} {}", part(&self.first_name), part(&self.last_name))
            .trim()
            .to_owned()
    }
}

impl WorkspaceOwned for Client {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(Client::workspace_id);
    /// Clients are archived: their contacts are accounts that point at them.
    const REMOVABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        Client::workspace_id.eq(workspace_id)
    }
}

/// A company.
#[factory(Client)]
pub struct ClientFactory;

impl ClientFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Client> {
        create!(Client {
            kind: COMPANY,
            company_name: fake.name(),
            email: fake.unique().email(),
            ..
        })
    }
}

/// The `client_team` join table: the teams that work for a client.
#[model(table = "client_team")]
pub struct ClientTeam {
    pub id: u64,
    pub client_id: u64,
    pub team_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for ClientTeam {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Client, _>(ClientTeam::client_id),
        Reference::parent::<Team, _>(ClientTeam::team_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Client>(ClientTeam::client_id, workspace_id)
    }
}

impl JoinRow for ClientTeam {
    const JOINED: [&'static str; 2] = [ClientTeam::client_id.name(), ClientTeam::team_id.name()];
}

/// An invitation to a client's portal, owned through its client.
#[model]
pub struct ClientInvitation {
    pub id: u64,
    pub client_id: u64,
    pub email: String,
    #[serde(skip)]
    pub token_hash: String,
    pub invited_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub expires_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub accepted_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for ClientInvitation {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Client, _>(ClientInvitation::client_id),
        Reference::member(ClientInvitation::invited_by_user_id),
    ];
    // Accepting is the only change, and the portal's own function writes it.
    const UPDATABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Client>(ClientInvitation::client_id, workspace_id)
    }
}
