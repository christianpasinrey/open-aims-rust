use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::core::workspace::{Reference, WorkspaceOwned};
use crate::models::User;
use crate::modules::cycles::models::Cycle;
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::models::Workspace;

#[model]
pub struct Issue {
    pub id: u64,
    pub workspace_id: u64,
    pub team_id: u64,
    pub project_id: Option<u64>,
    pub project_milestone_id: Option<u64>,
    pub cycle_id: Option<u64>,
    pub parent_issue_id: Option<u64>,
    pub number: u64,
    pub title: String,
    pub description: Option<String>,
    pub git_branch_name: Option<String>,
    pub workflow_state_id: u64,
    #[default]
    pub priority: u8,
    pub assignee_user_id: Option<u64>,
    pub creator_user_id: u64,
    pub estimate: Option<f64>,
    #[serde(serialize_with = "crate::models::php_date::serialize_day")]
    pub due_date: Option<Date>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub started_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub completed_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub canceled_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub archived_at: Option<Timestamp>,
    #[default]
    pub sort_order: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub deleted_at: Option<Timestamp>,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[belongs_to]
    pub team: BelongsTo<Team>,
    #[belongs_to]
    pub workflow_state: BelongsTo<WorkflowState>,
    #[belongs_to(foreign_key = "creator_user_id")]
    pub creator: BelongsTo<User>,
}

impl WorkspaceOwned for Issue {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(Issue::workspace_id);
    const DELETED_AT: Option<Column<Self, Option<Timestamp>>> = Some(Issue::deleted_at);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Team, _>(Issue::team_id),
        Reference::parent::<Cycle, _>(Issue::cycle_id),
        Reference::parent::<WorkflowState, _>(Issue::workflow_state_id),
        Reference::parent::<Project, _>(Issue::project_id),
        Reference::parent::<ProjectMilestone, _>(Issue::project_milestone_id),
        Reference::parent::<Issue, _>(Issue::parent_issue_id),
        Reference::member(Issue::assignee_user_id),
        Reference::member(Issue::creator_user_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        Issue::workspace_id.eq(workspace_id)
    }
}

/// An issue's workspace, team, state and creator must agree, and separate parent factories would
/// each invent a workspace of their own. So the definition sets none of them: place the issue with
/// [`IssueFactory::in_team`] or pass all four as overrides (a missing one fails the create).
#[factory(Issue)]
pub struct IssueFactory;

impl IssueFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Issue> {
        create!(Issue {
            number: fake.unique().number(1..=1_000_000_u64),
            title: fake.sentence(),
            ..
        })
    }

    /// In `team`'s workspace, in `state` (one of the team's states), created by `creator`.
    ///
    /// # Panics
    ///
    /// When `state` is not one of `team`'s states: a fixture must not build a leaky row by accident.
    pub fn in_team(self, team: &Team, state: &WorkflowState, creator: &User) -> Self {
        assert_eq!(
            state.team_id, team.id,
            "IssueFactory::in_team: state {} belongs to team {}, not team {}",
            state.id, state.team_id, team.id
        );
        let (workspace_id, team_id, state_id, creator_id) = (team.workspace_id, team.id, state.id, creator.id);
        self.state(move |issue, _| {
            issue
                .workspace_id(workspace_id)
                .team_id(team_id)
                .workflow_state_id(state_id)
                .creator_user_id(creator_id)
        })
    }
}

/// One entry of an issue's history (PHP's `IssueActivity`). Owned through its issue: the table has
/// no `workspace_id`.
#[model]
pub struct IssueActivity {
    pub id: u64,
    pub issue_id: u64,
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

impl WorkspaceOwned for IssueActivity {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(IssueActivity::issue_id),
        Reference::member(IssueActivity::actor_user_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        crate::core::workspace::owned_through::<Self, Issue>(IssueActivity::issue_id, workspace_id)
    }
}

/// The issue decides the workspace, so the definition sets none: pass `issue`.
#[factory(IssueActivity)]
pub struct IssueActivityFactory;

impl IssueActivityFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<IssueActivity> {
        create!(IssueActivity {
            kind: "created",
            occurred_at: laravel::now(),
            ..
        })
    }
}
