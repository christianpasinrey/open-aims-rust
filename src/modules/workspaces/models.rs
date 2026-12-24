use laravel::auth::RememberToken;
use laravel::db::Condition;
use laravel::model::{BelongsTo, Changes, Column, Draft, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned};
use crate::models::User;

/// Not workspace-owned: it is the workspace. PHP's model has no `SoftDeletes`, so `deleted_at` is
/// a plain column here too.
#[model]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    pub slug: String,
    pub logo_url: Option<String>,
    pub owner_user_id: u64,
    #[default]
    pub join_policy: String,
    pub settings: Option<serde_json::Value>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub deleted_at: Option<Timestamp>,
    /// What every agent of the workspace reads with each task.
    #[serde(skip)]
    pub agent_instructions: Option<String>,

    #[belongs_to(foreign_key = "owner_user_id")]
    pub owner: BelongsTo<User>,
}

#[factory(Workspace)]
pub struct WorkspaceFactory;

impl WorkspaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Workspace> {
        create!(Workspace {
            name: fake.company(),
            slug: fake.unique().slug(),
            owner: User::factory(),
        })
    }
}

#[model]
pub struct WorkspaceMember {
    pub id: u64,
    pub workspace_id: u64,
    pub user_id: u64,
    #[default]
    pub role: String,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub joined_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl WorkspaceOwned for WorkspaceMember {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(WorkspaceMember::workspace_id);
    // A membership is never handed to another user, and its role never changes through a form:
    // PHP sets it when the membership is created and has no path that changes it.
    const IMMUTABLE: &'static [&'static str] = &[WorkspaceMember::user_id.name(), WorkspaceMember::role.name()];
    // Memberships come only from the door's named functions (creating a workspace, an invitation,
    // joining, a decision, a console operator), and nothing in PHP removes one.
    const CREATABLE: bool = false;
    const REMOVABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        WorkspaceMember::workspace_id.eq(workspace_id)
    }
}

#[factory(WorkspaceMember)]
pub struct WorkspaceMemberFactory;

impl WorkspaceMemberFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<WorkspaceMember> {
        create!(WorkspaceMember {
            workspace: Workspace::factory(),
            user: User::factory(),
            joined_at: laravel::now(),
        })
    }
}

/// PHP's `WorkspaceInvitation`: an email invited into a workspace with a role. The token is stored
/// as PHP stores it, in plain text (`Str::random(64)`, unique), in the framework's redacted text
/// type so `Debug` never prints it; the email is lowercased on every write (PHP's mutator,
/// `strtolower`). Owned by its workspace; written only by `CurrentWorkspace::invite` and by
/// accepting or declining.
#[model(hooks)]
pub struct WorkspaceInvitation {
    pub id: u64,
    pub workspace_id: u64,
    pub email: String,
    #[default]
    pub role: String,
    /// Never serialized nor printed: it is the credential the invitation link carries.
    #[serde(skip)]
    pub token: RememberToken,
    pub invited_by_user_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub expires_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub accepted_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub declined_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceInvitation {
    /// PHP's `isAcceptable`: not accepted, not declined, and not expired.
    pub fn is_acceptable(&self) -> bool {
        self.accepted_at.is_none() && self.declined_at.is_none() && self.expires_at > laravel::now().timestamp()
    }
}

impl Hooks for WorkspaceInvitation {
    async fn creating(invitation: &mut Draft<Self>) -> laravel::Result<()> {
        if let Some(email) = invitation
            .get(WorkspaceInvitation::email)
            .map(|email| email.to_ascii_lowercase())
        {
            invitation.set(WorkspaceInvitation::email, email);
        }
        Ok(())
    }

    async fn updating(&mut self, _changes: &Changes<Self>) -> laravel::Result<()> {
        self.email = self.email.to_ascii_lowercase();
        Ok(())
    }
}

impl WorkspaceOwned for WorkspaceInvitation {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(WorkspaceInvitation::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[Reference::member(WorkspaceInvitation::invited_by_user_id)];
    // Every column that matters (role, token, email, expiry, acceptance, inviter) is written only by
    // `CurrentWorkspace::invite` and by accepting or declining; PHP has no delete.
    const CREATABLE: bool = false;
    const UPDATABLE: bool = false;
    const REMOVABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        WorkspaceInvitation::workspace_id.eq(workspace_id)
    }
}

/// PHP's `WorkspaceJoinRequest`: a user asking to join a workspace whose `join_policy` is `request`.
/// Owned by its workspace. The requester is not a member (that is the point); whoever responds must be.
#[model]
pub struct WorkspaceJoinRequest {
    pub id: u64,
    pub workspace_id: u64,
    pub user_id: u64,
    #[default]
    pub status: String,
    pub message: Option<String>,
    pub responded_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub responded_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for WorkspaceJoinRequest {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(WorkspaceJoinRequest::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[Reference::member(WorkspaceJoinRequest::responded_by_user_id)];
    const IMMUTABLE: &'static [&'static str] = &[WorkspaceJoinRequest::user_id.name()];
    // Written only by `join_workspace` and `CurrentWorkspace::decide_join_request`; PHP has no delete.
    const CREATABLE: bool = false;
    const UPDATABLE: bool = false;
    const REMOVABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        WorkspaceJoinRequest::workspace_id.eq(workspace_id)
    }
}
