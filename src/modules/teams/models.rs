use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::workspaces::models::Workspace;

/// PHP's `Team` has no `SoftDeletes`: its `deleted_at` column is never filtered, so it is not here either.
#[model]
pub struct Team {
    pub id: u64,
    pub workspace_id: u64,
    pub name: String,
    pub key: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    #[default]
    pub color: String,
    #[default]
    pub issue_counter: u64,
    #[default]
    pub private: bool,
    pub github_repo_full_name: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub deleted_at: Option<Timestamp>,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
}

impl WorkspaceOwned for Team {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(Team::workspace_id);
    const COUNTERS: &'static [Column<Self, u64>] = &[Team::issue_counter];

    fn in_workspace(workspace_id: u64) -> Condition {
        Team::workspace_id.eq(workspace_id)
    }
}

#[factory(Team)]
pub struct TeamFactory;

impl TeamFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Team> {
        create!(Team {
            workspace: Workspace::factory(),
            name: fake.word(),
            key: fake.unique().alphanumeric(6).to_uppercase(),
        })
    }
}

/// Owned through its team: the table has no `workspace_id` (PHP does not scope it at all).
#[model]
pub struct WorkflowState {
    pub id: u64,
    pub team_id: u64,
    pub name: String,
    #[column("type")]
    #[serde(rename = "type")]
    #[default]
    pub kind: String,
    #[default]
    pub color: String,
    #[default]
    pub position: u16,
    pub description: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,

    #[belongs_to]
    pub team: BelongsTo<Team>,
}

impl WorkspaceOwned for WorkflowState {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<Team, _>(WorkflowState::team_id)];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Team>(WorkflowState::team_id, workspace_id)
    }
}

#[factory(WorkflowState)]
pub struct WorkflowStateFactory;

impl WorkflowStateFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<WorkflowState> {
        create!(WorkflowState {
            team: Team::factory(),
            name: fake.word(),
        })
    }
}
