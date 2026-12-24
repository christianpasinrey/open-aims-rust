use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::core::workspace::{JoinRow, Reference, WorkspaceOwned, owned_through};
use crate::modules::clients::models::Client;
use crate::modules::teams::models::{Label, Team};
use crate::modules::workspaces::models::Workspace;

#[model]
pub struct Project {
    pub id: u64,
    pub workspace_id: u64,
    /// The client it is for, who sees it in their portal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<u64>,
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
    /// What agents are told when they take work of the project.
    #[serde(skip)]
    pub agent_instructions: Option<String>,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
}

impl WorkspaceOwned for Project {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(Project::workspace_id);
    const DELETED_AT: Option<Column<Self, Option<Timestamp>>> = Some(Project::deleted_at);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::member(Project::lead_user_id),
        Reference::member(Project::creator_user_id),
        Reference::parent::<Client, _>(Project::client_id),
    ];
    // PHP's edit paths (`ProjectWriteController::update`, `projects-update`) never change them.
    const IMMUTABLE: &'static [&'static str] = &[Project::slug.name(), Project::creator_user_id.name()];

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
    // A milestone never moves to another project (`updateMilestone` edits name, description,
    // target date and completion only).
    const IMMUTABLE: &'static [&'static str] = &[ProjectMilestone::project_id.name()];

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

/// The `project_labels` join table (PHP's `Project::labels` many-to-many), owned through its project;
/// its label must be in the workspace too.
#[model]
pub struct ProjectLabel {
    pub id: u64,
    pub project_id: u64,
    pub label_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for ProjectLabel {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Project, _>(ProjectLabel::project_id),
        Reference::parent::<Label, _>(ProjectLabel::label_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Project>(ProjectLabel::project_id, workspace_id)
    }
}

impl JoinRow for ProjectLabel {
    const JOINED: [&'static str; 2] = [ProjectLabel::project_id.name(), ProjectLabel::label_id.name()];
}

/// The `project_teams` join table (PHP's `Project::teams` many-to-many), owned through its project;
/// its team must be in the workspace too.
#[model]
pub struct ProjectTeam {
    pub id: u64,
    pub project_id: u64,
    pub team_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for ProjectTeam {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Project, _>(ProjectTeam::project_id),
        Reference::parent::<Team, _>(ProjectTeam::team_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Project>(ProjectTeam::project_id, workspace_id)
    }
}

impl JoinRow for ProjectTeam {
    const JOINED: [&'static str; 2] = [ProjectTeam::project_id.name(), ProjectTeam::team_id.name()];
}

/// The `project_members` join table (PHP's `ProjectMember`), owned through its project; its user
/// must be a member of the workspace. It has data of its own (`role`, `lead` or `contributor`), so a
/// row is created with `ws.create` (after PHP's `firstOrCreate` check) and removed with
/// `ws.pivot(..).detach`.
#[model]
pub struct ProjectMember {
    pub id: u64,
    pub project_id: u64,
    pub user_id: u64,
    #[default]
    pub role: String,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for ProjectMember {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Project, _>(ProjectMember::project_id),
        Reference::member(ProjectMember::user_id),
    ];
    // PHP adds (`firstOrCreate`) and removes members, never moves or edits one.
    const IMMUTABLE: &'static [&'static str] = &[ProjectMember::project_id.name(), ProjectMember::user_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Project>(ProjectMember::project_id, workspace_id)
    }
}

impl JoinRow for ProjectMember {
    const JOINED: [&'static str; 2] = [ProjectMember::project_id.name(), ProjectMember::user_id.name()];
}

/// The project and the user must share a workspace, so the definition sets neither: pass both.
#[factory(ProjectMember)]
pub struct ProjectMemberFactory;

impl ProjectMemberFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<ProjectMember> {
        create!(ProjectMember { .. })
    }
}

/// One entry of a project's history (PHP's `ProjectActivity`), owned through its project.
#[model]
pub struct ProjectActivity {
    pub id: u64,
    pub project_id: u64,
    pub actor_user_id: Option<u64>,
    pub kind: String,
    pub payload: Option<serde_json::Value>,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub occurred_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for ProjectActivity {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Project, _>(ProjectActivity::project_id),
        Reference::member(ProjectActivity::actor_user_id),
    ];
    // PHP only ever inserts activity.
    const IMMUTABLE: &'static [&'static str] = &[
        ProjectActivity::project_id.name(),
        ProjectActivity::actor_user_id.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Project>(ProjectActivity::project_id, workspace_id)
    }
}

/// The project decides the workspace, so the definition sets none: pass `project_id`.
#[factory(ProjectActivity)]
pub struct ProjectActivityFactory;

impl ProjectActivityFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<ProjectActivity> {
        create!(ProjectActivity {
            kind: "created",
            occurred_at: laravel::now(),
            ..
        })
    }
}

/// A project's resource (PHP's `ProjectResource`): an uploaded file (`type = file`, with a `Media`
/// row of type [`PROJECT_RESOURCE_MEDIA`](crate::modules::media::models::PROJECT_RESOURCE_MEDIA))
/// or a saved link. Owned through its project. PHP never writes `is_plan` (always `0`).
#[model]
pub struct ProjectResource {
    pub id: u64,
    pub project_id: u64,
    #[column("type")]
    #[serde(rename = "type")]
    pub kind: String,
    #[default]
    pub is_plan: bool,
    pub name: String,
    pub url: Option<String>,
    pub created_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for ProjectResource {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Project, _>(ProjectResource::project_id),
        Reference::member(ProjectResource::created_by_user_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[
        ProjectResource::project_id.name(),
        ProjectResource::created_by_user_id.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Project>(ProjectResource::project_id, workspace_id)
    }
}

/// The project decides the workspace, so the definition sets none: pass `project_id`.
#[factory(ProjectResource)]
pub struct ProjectResourceFactory;

impl ProjectResourceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<ProjectResource> {
        create!(ProjectResource {
            kind: "link",
            name: fake.word(),
            url: "https://example.com/doc",
            ..
        })
    }
}
