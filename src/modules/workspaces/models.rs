use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::WorkspaceOwned;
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
    // A membership is never handed to another user...
    const IMMUTABLE: &'static [&'static str] = &[WorkspaceMember::user_id.name()];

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
