use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned};
use crate::models::User;
use crate::modules::workspaces::models::Workspace;

/// A user's starred item in one workspace. `target_type`/`target_id` are PHP's polymorphic target
/// (an issue, project, cycle, view…), not a foreign key; `NULL` for page favourites like Inbox.
#[model]
pub struct UserFavourite {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: u64,
    pub kind: String,
    pub target_type: Option<String>,
    pub target_id: Option<u64>,
    pub label: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub href: String,
    #[default]
    pub sort_order: u32,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl WorkspaceOwned for UserFavourite {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(UserFavourite::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[Reference::member(UserFavourite::user_id)];
    // PHP's `FavouriteController::update` changes `sort_order` only; a toggle deletes and creates.
    const IMMUTABLE: &'static [&'static str] = &[
        UserFavourite::user_id.name(),
        UserFavourite::kind.name(),
        UserFavourite::target_type.name(),
        UserFavourite::target_id.name(),
        UserFavourite::href.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        UserFavourite::workspace_id.eq(workspace_id)
    }
}

/// A page favourite (Inbox). The user must be a member of the workspace: pass both.
#[factory(UserFavourite)]
pub struct UserFavouriteFactory;

impl UserFavouriteFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<UserFavourite> {
        create!(UserFavourite {
            kind: "page",
            label: "Inbox",
            icon: "inbox",
            href: "/inbox",
            ..
        })
    }
}
