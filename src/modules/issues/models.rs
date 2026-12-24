use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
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
    /// What the client reads of it; the description is internal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_summary: Option<String>,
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

    /// Since when an agent waits for a person of the team to answer it here.
    #[serde(skip)]
    pub waiting_reply_since: Option<Timestamp>,
    /// Since when its last delivery waits for a person to approve or return it.
    #[serde(skip)]
    pub in_review_since: Option<Timestamp>,
    /// How much time it is worth, not how long it takes: one of [`APPETITES`].
    #[serde(skip)]
    pub appetite: Option<String>,
    /// `A`, `B`… for one of the versions built of its parent.
    #[serde(skip)]
    pub variant_label: Option<String>,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[belongs_to]
    pub team: BelongsTo<Team>,
    #[belongs_to]
    pub workflow_state: BelongsTo<WorkflowState>,
    #[belongs_to(foreign_key = "creator_user_id")]
    pub creator: BelongsTo<User>,
}

/// `issues.appetite`: an afternoon, a day, a week.
pub const APPETITES: [&str; 3] = ["tarde", "dia", "semana"];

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
    // PHP has no path that moves an issue to another team, renumbers it or changes its creator: the
    // mass-assignment guard for every write of Phase 2.
    const IMMUTABLE: &'static [&'static str] = &[
        Issue::team_id.name(),
        Issue::number.name(),
        Issue::creator_user_id.name(),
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

/// `comments.visibility`: only the team reads it.
pub const INTERNAL: &str = "internal";
/// `comments.visibility`: the project's client reads it too.
pub const FOR_CLIENT: &str = "client";

/// A comment on an issue (PHP's `Comment`). Owned through its issue. The table has `deleted_at`, but
/// PHP's model has no `SoftDeletes`, so it is a plain column here too (comments are deleted for good).
///
/// The author is a member when the comment is written (`Reference::member`); a comment whose author
/// later left the workspace stays readable and editable, because the door checks references on
/// create and only re-checks the ones an update changes, and `user_id` never changes.
#[model]
pub struct Comment {
    pub id: u64,
    pub issue_id: u64,
    pub user_id: u64,
    pub parent_comment_id: Option<u64>,
    pub body: String,
    /// `internal`, or `client` when the project's client reads it too.
    #[default]
    pub visibility: String,
    /// Asked by an agent, which waits for the answer.
    #[default]
    #[serde(skip)]
    pub is_question: bool,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub edited_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub deleted_at: Option<Timestamp>,
}

impl WorkspaceOwned for Comment {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(Comment::issue_id),
        Reference::parent::<Comment, _>(Comment::parent_comment_id),
        Reference::member(Comment::user_id),
    ];
    // PHP edits a comment's body only.
    const IMMUTABLE: &'static [&'static str] = &[Comment::issue_id.name(), Comment::user_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(Comment::issue_id, workspace_id)
    }
}

/// The issue and the author decide the workspace, so the definition sets neither: pass both.
#[factory(Comment)]
pub struct CommentFactory;

impl CommentFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Comment> {
        create!(Comment {
            body: fake.paragraph(),
            ..
        })
    }
}

/// The values of `issue_relations.type` (PHP's `enum('blocks','related','duplicate')`).
pub const RELATION_TYPES: [&str; 3] = ["blocks", "related", "duplicate"];

/// A link between two issues (PHP's `IssueRelation`). Owned when both issues are in the workspace. Not a join row: the unique key spans source, target and type.
#[model]
pub struct IssueRelation {
    pub id: u64,
    pub source_issue_id: u64,
    pub target_issue_id: u64,
    #[column("type")]
    #[serde(rename = "type")]
    pub kind: String,
    pub created_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for IssueRelation {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(IssueRelation::source_issue_id),
        Reference::parent::<Issue, _>(IssueRelation::target_issue_id),
        Reference::member(IssueRelation::created_by_user_id),
    ];
    // PHP replaces a relation (delete, then create), never repoints one or changes its creator.
    const IMMUTABLE: &'static [&'static str] = &[
        IssueRelation::source_issue_id.name(),
        IssueRelation::target_issue_id.name(),
        IssueRelation::created_by_user_id.name(),
    ];

    /// Both ends in the workspace: a corrupt row whose other end is elsewhere is invisible from
    /// either side (and still refuses `force_delete` of its issue, as a row outside).
    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(IssueRelation::source_issue_id, workspace_id)
            & owned_through::<Self, Issue>(IssueRelation::target_issue_id, workspace_id)
    }
}

/// Both issues decide the workspace, so the definition sets neither: pass `source_issue_id` and
/// `target_issue_id`.
#[factory(IssueRelation)]
pub struct IssueRelationFactory;

impl IssueRelationFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<IssueRelation> {
        create!(IssueRelation { kind: "related", .. })
    }
}

/// An issue's resource (PHP's `IssueResource`): an uploaded file (`type = file`, with a `Media` row
/// in the `attachment` collection) or a saved link (`type = link`, the URL in `url`). Owned
/// through its issue.
#[model]
pub struct IssueResource {
    pub id: u64,
    pub issue_id: u64,
    #[column("type")]
    #[serde(rename = "type")]
    pub kind: String,
    /// What a link is for: `probar` (try the work), `diseno` or `documento`. The column is the fork's `kind`.
    #[column("kind")]
    #[serde(rename = "kind")]
    pub purpose: Option<String>,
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

impl WorkspaceOwned for IssueResource {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(IssueResource::issue_id),
        Reference::member(IssueResource::created_by_user_id),
    ];
    const IMMUTABLE: &'static [&'static str] =
        &[IssueResource::issue_id.name(), IssueResource::created_by_user_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(IssueResource::issue_id, workspace_id)
    }
}

/// The issue decides the workspace, so the definition sets none: pass `issue_id`.
#[factory(IssueResource)]
pub struct IssueResourceFactory;

impl IssueResourceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<IssueResource> {
        create!(IssueResource {
            kind: "link",
            name: fake.word(),
            url: "https://example.com/doc",
            ..
        })
    }
}

/// Who follows an issue without being part of it: whoever an agent asks or hands work to.
#[model]
pub struct IssueSubscription {
    pub id: u64,
    pub issue_id: u64,
    pub user_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for IssueSubscription {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(IssueSubscription::issue_id),
        Reference::member(IssueSubscription::user_id),
    ];
    const UPDATABLE: bool = false;
    const REMOVABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(IssueSubscription::issue_id, workspace_id)
    }
}

/// Pass `issue_id` and `user_id`.
#[factory(IssueSubscription)]
pub struct IssueSubscriptionFactory;

impl IssueSubscriptionFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<IssueSubscription> {
        create!(IssueSubscription { .. })
    }
}

/// What a user has read of their inbox: the issue they opened from it, or everything up to `read_at`
/// when there is no issue. Not in PHP; the table is ours.
#[model]
pub struct InboxRead {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: u64,
    pub issue_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub read_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for InboxRead {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(InboxRead::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(InboxRead::issue_id),
        Reference::member(InboxRead::user_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[InboxRead::user_id.name(), InboxRead::issue_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        InboxRead::workspace_id.eq(workspace_id)
    }
}

/// Pass `workspace_id` and `user_id`; without `issue_id` it reads everything.
#[factory(InboxRead)]
pub struct InboxReadFactory;

impl InboxReadFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<InboxRead> {
        create!(InboxRead {
            read_at: laravel::now(),
            ..
        })
    }
}

/// PHP's `Attachment`: a dead legacy table (no reader or writer; files live in `media`). Declared
/// only so `force_delete` can judge the table (decision D16); nothing writes it through the
/// generic door.
#[model]
pub struct Attachment {
    pub id: u64,
    pub issue_id: u64,
    pub comment_id: Option<u64>,
    pub filename: String,
    #[default]
    pub disk: String,
    pub path: String,
    pub size_bytes: u64,
    pub mime_type: String,
    pub uploaded_by_user_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for Attachment {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(Attachment::issue_id),
        Reference::parent::<Comment, _>(Attachment::comment_id),
        Reference::member(Attachment::uploaded_by_user_id),
    ];
    const CREATABLE: bool = false;
    const UPDATABLE: bool = false;
    const REMOVABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(Attachment::issue_id, workspace_id)
    }
}

/// Pass `issue_id` and `uploaded_by_user_id`.
#[factory(Attachment)]
pub struct AttachmentFactory;

impl AttachmentFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Attachment> {
        create!(Attachment {
            filename: fake.word(),
            path: "attachments/file",
            size_bytes: 1_u64,
            mime_type: "text/plain",
            ..
        })
    }
}

/// PHP's `Reaction`: dead (no reader or writer). Owned through its comment. Declared only so
/// `force_delete` can judge the table (decision D16); nothing writes it through the generic door.
#[model]
pub struct Reaction {
    pub id: u64,
    pub comment_id: u64,
    pub user_id: u64,
    pub emoji: String,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for Reaction {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Comment, _>(Reaction::comment_id),
        Reference::member(Reaction::user_id),
    ];
    const CREATABLE: bool = false;
    const UPDATABLE: bool = false;
    const REMOVABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Comment>(Reaction::comment_id, workspace_id)
    }
}

/// Pass `comment_id` and `user_id`.
#[factory(Reaction)]
pub struct ReactionFactory;

impl ReactionFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Reaction> {
        create!(Reaction { emoji: "+1", .. })
    }
}
