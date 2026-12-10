use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::workspaces::models::Workspace;

#[model]
pub struct Project {
    pub id: u64,
    pub workspace_id: u64,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    #[default]
    pub state: String,
    #[default]
    pub priority: u8,
    pub lead_user_id: Option<u64>,
    pub creator_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize_day")]
    pub start_date: Option<Date>,
    #[serde(serialize_with = "crate::models::php_date::serialize_day")]
    pub target_date: Option<Date>,
    #[default]
    pub color: String,
    pub icon: Option<String>,
    #[default]
    pub sort_order: u32,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub completed_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub deleted_at: Option<Timestamp>,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
}

impl WorkspaceOwned for Project {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(Project::workspace_id);
    const DELETED_AT: Option<Column<Self, Option<Timestamp>>> = Some(Project::deleted_at);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::member(Project::lead_user_id),
        Reference::member(Project::creator_user_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        Project::workspace_id.eq(workspace_id)
    }
}

#[factory(Project)]
pub struct ProjectFactory;

impl ProjectFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Project> {
        create!(Project {
            workspace: Workspace::factory(),
            name: fake.sentence(),
            slug: fake.unique().slug(),
        })
    }
}

/// Owned through its project: the table has no `workspace_id` (PHP does not scope it at all).
#[model]
pub struct ProjectMilestone {
    pub id: u64,
    pub project_id: u64,
    pub name: String,
    pub description: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize_day")]
    pub target_date: Option<Date>,
    #[default]
    pub sort_order: u32,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub completed_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub deleted_at: Option<Timestamp>,

    #[belongs_to]
    pub project: BelongsTo<Project>,
}

impl WorkspaceOwned for ProjectMilestone {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const DELETED_AT: Option<Column<Self, Option<Timestamp>>> = Some(ProjectMilestone::deleted_at);
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<Project, _>(ProjectMilestone::project_id)];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Project>(ProjectMilestone::project_id, workspace_id)
    }
}

#[factory(ProjectMilestone)]
pub struct ProjectMilestoneFactory;

impl ProjectMilestoneFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ProjectMilestone> {
        create!(ProjectMilestone {
            project: Project::factory(),
            name: fake.sentence(),
        })
    }
}
