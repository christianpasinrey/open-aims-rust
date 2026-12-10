use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::core::workspace::{Reference, WorkspaceOwned};
use crate::models::User;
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
    // `cycle_id` joins this list when `Cycle` is ported; the architecture test then demands it...
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Team, _>(Issue::team_id),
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

/// The defaults build their own workspace, team and state; pass all three (and `creator`) to place
/// the issue in an existing workspace consistently.
#[factory(Issue)]
pub struct IssueFactory;

impl IssueFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Issue> {
        create!(Issue {
            workspace: Workspace::factory(),
            team: Team::factory(),
            workflow_state: WorkflowState::factory(),
            creator: User::factory(),
            number: fake.unique().number(1..=1_000_000_u64),
            title: fake.sentence(),
        })
    }
}
