use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{JoinRow, Reference, WorkspaceOwned, owned_through};
use crate::modules::issues::models::Issue;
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
    /// The sprint cadence: 1 to 8 weeks, starting on an ISO weekday (1 = Monday).
    #[default]
    pub sprint_length_weeks: u8,
    #[default]
    pub sprint_start_weekday: u8,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub deleted_at: Option<Timestamp>,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    /// Read only, to load one cycle and the first states of every team in one query each (`board-overview`); no
    /// write goes through these two relations.
    #[has_many]
    pub cycles: HasMany<crate::modules::cycles::models::Cycle>,
    #[has_many]
    pub states: HasMany<WorkflowState>,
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

/// Owned through its team: the table has no `workspace_id` (PHP does not scope it at all).
#[model]
pub struct Label {
    pub id: u64,
    pub team_id: u64,
    pub name: String,
    #[default]
    pub color: String,
    pub description: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,

    #[belongs_to]
    pub team: BelongsTo<Team>,
}

impl WorkspaceOwned for Label {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<Team, _>(Label::team_id)];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Team>(Label::team_id, workspace_id)
    }
}

#[factory(Label)]
pub struct LabelFactory;

impl LabelFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Label> {
        create!(Label {
            team: Team::factory(),
            name: fake.unique().word(),
        })
    }
}

/// The `issue_labels` pivot (PHP's `Issue::labels` / `Label::issues` many-to-many), read through
/// the door like any other row: owned through its issue, and its label must be in the workspace too.
#[model]
pub struct IssueLabel {
    pub id: u64,
    pub issue_id: u64,
    pub label_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for IssueLabel {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(IssueLabel::issue_id),
        Reference::parent::<Label, _>(IssueLabel::label_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(IssueLabel::issue_id, workspace_id)
    }
}

impl JoinRow for IssueLabel {
    const JOINED: [&'static str; 2] = [IssueLabel::issue_id.name(), IssueLabel::label_id.name()];
}

/// The issue and the label must share a workspace, so the definition sets neither: pass both.
#[factory(IssueLabel)]
pub struct IssueLabelFactory;

impl IssueLabelFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<IssueLabel> {
        create!(IssueLabel { .. })
    }
}

/// `team_members`: owned through its team, and its user must be a member of the workspace. The
/// table has data of its own (`role`), so a row is created with `ws.create` (after PHP's
/// `firstOrCreate` check) and removed with `ws.pivot(..).detach`.
#[model]
pub struct TeamMember {
    pub id: u64,
    pub team_id: u64,
    pub user_id: u64,
    #[default]
    pub role: String,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for TeamMember {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Team, _>(TeamMember::team_id),
        Reference::member(TeamMember::user_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Team>(TeamMember::team_id, workspace_id)
    }
}

impl JoinRow for TeamMember {
    const JOINED: [&'static str; 2] = [TeamMember::team_id.name(), TeamMember::user_id.name()];
}

/// The team and the user must share a workspace, so the definition sets neither: pass both.
#[factory(TeamMember)]
pub struct TeamMemberFactory;

impl TeamMemberFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<TeamMember> {
        create!(TeamMember { .. })
    }
}
