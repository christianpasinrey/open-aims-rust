use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::core::workspace::{JoinRow, Reference, WorkspaceOwned, owned_through};
use crate::modules::projects::models::Project;

/// PHP's `Initiative`: a group of projects, optionally under a parent initiative. No soft deletes.
#[model]
pub struct Initiative {
    pub id: u64,
    pub workspace_id: u64,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    #[default]
    pub color: String,
    pub icon: Option<String>,
    #[default]
    pub state: String,
    pub owner_user_id: Option<u64>,
    pub parent_initiative_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize_day")]
    pub start_date: Option<Date>,
    #[serde(serialize_with = "crate::models::php_date::serialize_day")]
    pub target_date: Option<Date>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub completed_at: Option<Timestamp>,
    #[default]
    pub sort_order: u32,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for Initiative {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(Initiative::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::member(Initiative::owner_user_id),
        Reference::parent::<Initiative, _>(Initiative::parent_initiative_id),
    ];
    // No PHP path changes a slug (`InitiativeWriteController::update` does not validate it).
    const IMMUTABLE: &'static [&'static str] = &[Initiative::slug.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        Initiative::workspace_id.eq(workspace_id)
    }
}

/// The workspace decides everything else, so the definition sets none: pass `workspace_id`.
#[factory(Initiative)]
pub struct InitiativeFactory;

impl InitiativeFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Initiative> {
        create!(Initiative {
            name: fake.sentence(),
            slug: fake.unique().slug(),
            ..
        })
    }
}

/// `initiative_members` (PHP's `InitiativeMember`): read by `initiatives/Show`, written by nothing in
/// PHP (decision D44). Declared so the door can read it and judge it when an initiative is deleted;
/// the generic door writes none of it.
#[model]
pub struct InitiativeMember {
    pub id: u64,
    pub initiative_id: u64,
    pub user_id: u64,
    #[default]
    pub role: String,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub joined_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for InitiativeMember {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Initiative, _>(InitiativeMember::initiative_id),
        Reference::member(InitiativeMember::user_id),
    ];
    const CREATABLE: bool = false;
    const UPDATABLE: bool = false;
    const REMOVABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Initiative>(InitiativeMember::initiative_id, workspace_id)
    }
}

impl JoinRow for InitiativeMember {
    const JOINED: [&'static str; 2] = [InitiativeMember::initiative_id.name(), InitiativeMember::user_id.name()];
}

/// Pass `initiative_id` and `user_id`.
#[factory(InitiativeMember)]
pub struct InitiativeMemberFactory;

impl InitiativeMemberFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<InitiativeMember> {
        create!(InitiativeMember { .. })
    }
}

/// The `initiative_projects` join table (PHP's `Initiative::projects` many-to-many, with
/// `sort_order`), owned through its initiative; its project must be in the workspace too. Created
/// with `ws.create`, re-ordered with `ws.update`, removed with `ws.pivot(..).detach`.
#[model]
pub struct InitiativeProject {
    pub id: u64,
    pub initiative_id: u64,
    pub project_id: u64,
    #[default]
    pub sort_order: u32,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for InitiativeProject {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Initiative, _>(InitiativeProject::initiative_id),
        Reference::parent::<Project, _>(InitiativeProject::project_id),
    ];
    // PHP attaches (`syncWithoutDetaching`, which may rewrite `sort_order`) and detaches; a link is
    // never repointed.
    const IMMUTABLE: &'static [&'static str] = &[
        InitiativeProject::initiative_id.name(),
        InitiativeProject::project_id.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Initiative>(InitiativeProject::initiative_id, workspace_id)
    }
}

impl JoinRow for InitiativeProject {
    const JOINED: [&'static str; 2] = [
        InitiativeProject::initiative_id.name(),
        InitiativeProject::project_id.name(),
    ];
}

/// The initiative and the project must share a workspace, so the definition sets neither: pass both.
#[factory(InitiativeProject)]
pub struct InitiativeProjectFactory;

impl InitiativeProjectFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<InitiativeProject> {
        create!(InitiativeProject { .. })
    }
}
