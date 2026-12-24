use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through, owned_through_nullable};
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;

/// The `linkable_type` PHP stores for a link to an issue (no morph map: the class name, byte for byte).
pub const LINKABLE_ISSUE: &str = r"App\Modules\Issues\Models\Issue";
/// The `linkable_type` PHP stores for a link to a project.
pub const LINKABLE_PROJECT: &str = r"App\Modules\Projects\Models\Project";
/// The linkable classes the door scopes. A new one must be added to `GithubLink::in_workspace` and
/// to the door's `refuse_polymorphic_dependants`.
pub const LINKABLES: [&str; 2] = [LINKABLE_ISSUE, LINKABLE_PROJECT];

/// The `source_type` of a link to a branch (`GithubLink::source()` in PHP).
pub const SOURCE_BRANCH: &str = "branch";
/// The `source_type` of a link to a pull request.
pub const SOURCE_PULL_REQUEST: &str = "pull_request";
/// The source types the door scopes; same rule as [`LINKABLES`].
pub const SOURCES: [&str; 2] = [SOURCE_BRANCH, SOURCE_PULL_REQUEST];

/// A random positive id, as GitHub's (the faker draws no integers).
fn random_id(fake: &mut Faker) -> u64 {
    fake.uuid().as_u64_pair().0 % 4_000_000_000 + 1
}

/// A random pull request number.
fn random_number(fake: &mut Faker) -> u32 {
    u32::try_from(random_id(fake) % 1_000_000).unwrap_or_default() + 1
}

/// A GitHub App installation attached to a workspace (PHP's `GithubInstallation`). `installation_id`
/// is GitHub's id, a string, unique across workspaces.
#[model]
pub struct GithubInstallation {
    pub id: u64,
    pub workspace_id: u64,
    pub installation_id: String,
    pub account_login: String,
    #[default]
    pub account_type: String,
    #[default]
    pub repository_selection: String,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub suspended_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl GithubInstallation {
    /// PHP's `isActive`.
    pub fn is_active(&self) -> bool {
        self.suspended_at.is_none()
    }
}

impl WorkspaceOwned for GithubInstallation {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(GithubInstallation::workspace_id);
    // GitHub's id is the installation's identity: PHP finds the row by it and never rewrites it.
    const IMMUTABLE: &'static [&'static str] = &[GithubInstallation::installation_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        GithubInstallation::workspace_id.eq(workspace_id)
    }
}

/// The workspace comes from the door.
#[factory(GithubInstallation)]
pub struct GithubInstallationFactory;

impl GithubInstallationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<GithubInstallation> {
        create!(GithubInstallation {
            installation_id: random_id(fake).to_string(),
            account_login: fake.unique().slug(),
            account_type: "Organization",
            repository_selection: "all",
            ..
        })
    }
}

/// A repository an installation reaches (PHP's `GithubRepo`). Owned through its installation.
#[model]
pub struct GithubRepo {
    pub id: u64,
    pub installation_id: u64,
    pub github_id: u64,
    pub node_id: Option<String>,
    pub full_name: String,
    #[default]
    pub default_branch: String,
    pub language: Option<String>,
    #[default]
    pub private: bool,
    #[default]
    pub archived: bool,
    pub html_url: Option<String>,
    pub description: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub last_pushed_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GithubRepo {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    // `installation_id` is not immutable: PHP re-points a repo to whichever installation reported it
    // last (inventory quirk 14); the door checks the new installation like any reference.
    const REFERENCES: &'static [Reference<Self>] =
        &[Reference::parent::<GithubInstallation, _>(GithubRepo::installation_id)];
    const IMMUTABLE: &'static [&'static str] = &[GithubRepo::github_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, GithubInstallation>(GithubRepo::installation_id, workspace_id)
    }
}

/// The installation decides the workspace: pass `installation_id`.
#[factory(GithubRepo)]
pub struct GithubRepoFactory;

impl GithubRepoFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<GithubRepo> {
        create!(GithubRepo {
            github_id: random_id(fake),
            full_name: format!("acme/{}", fake.unique().slug()),
            default_branch: "main",
            private: true,
            archived: false,
            ..
        })
    }
}

/// A branch of a repository (PHP's `GithubBranch`, `SoftDeletes`). Owned through its repository.
#[model]
pub struct GithubBranch {
    pub id: u64,
    pub repo_id: u64,
    pub name: String,
    pub head_sha: Option<String>,
    pub last_pusher_login: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub last_pushed_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub deleted_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GithubBranch {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const DELETED_AT: Option<Column<Self, Option<Timestamp>>> = Some(GithubBranch::deleted_at);
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<GithubRepo, _>(GithubBranch::repo_id)];
    // PHP finds a branch by `(repo_id, name)` and never moves or renames one.
    const IMMUTABLE: &'static [&'static str] = &[GithubBranch::repo_id.name(), GithubBranch::name.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, GithubRepo>(GithubBranch::repo_id, workspace_id)
    }
}

/// The repository decides the workspace: pass `repo_id`.
#[factory(GithubBranch)]
pub struct GithubBranchFactory;

impl GithubBranchFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<GithubBranch> {
        create!(GithubBranch {
            name: format!("feature/{}", fake.unique().slug()),
            ..
        })
    }
}

/// A pull request of a repository (PHP's `GithubPullRequest`). Owned through its repository; its head
/// branch, when known, is a branch of the workspace.
#[model]
pub struct GithubPullRequest {
    pub id: u64,
    pub repo_id: u64,
    pub github_id: u64,
    pub node_id: Option<String>,
    pub number: u32,
    pub title: String,
    pub body: Option<String>,
    #[default]
    pub state: String,
    #[default]
    pub merged: bool,
    #[default]
    pub draft: bool,
    pub author_login: Option<String>,
    pub author_id: Option<u64>,
    pub head_branch_name: Option<String>,
    pub head_branch_id: Option<u64>,
    pub head_sha: Option<String>,
    pub base_ref: Option<String>,
    pub merge_commit_sha: Option<String>,
    #[default]
    pub additions: u32,
    #[default]
    pub deletions: u32,
    #[default]
    pub changed_files: u32,
    #[default]
    pub commits_count: u32,
    pub html_url: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub opened_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub closed_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub merged_at: Option<Timestamp>,
    /// The commit its files were read at (`modules/changes`).
    pub files_synced_sha: Option<String>,
    #[default]
    pub files_synced_merged: bool,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub files_synced_at: Option<Timestamp>,
    /// GitHub lists 3000 files at most.
    #[default]
    pub files_truncated: bool,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GithubPullRequest {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<GithubRepo, _>(GithubPullRequest::repo_id),
        Reference::parent::<GithubBranch, _>(GithubPullRequest::head_branch_id),
    ];
    // PHP finds a pull request by GitHub's id. Its upsert (`upsertPullRequestFromApi`) writes `repo_id`
    // and `number` on every call, but with the values the row already has (a repository row is keyed
    // by GitHub's id, a number never changes), and the door compares values, so those writes pass.
    // Re-pointing a pull request to a rebuilt repository row is a ruling for Task 5.5, not done here.
    const IMMUTABLE: &'static [&'static str] = &[
        GithubPullRequest::repo_id.name(),
        GithubPullRequest::github_id.name(),
        GithubPullRequest::number.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, GithubRepo>(GithubPullRequest::repo_id, workspace_id)
    }
}

/// The repository decides the workspace: pass `repo_id`.
#[factory(GithubPullRequest)]
pub struct GithubPullRequestFactory;

impl GithubPullRequestFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<GithubPullRequest> {
        create!(GithubPullRequest {
            github_id: random_id(fake),
            number: random_number(fake),
            title: fake.sentence(),
            state: "open",
            merged: false,
            draft: false,
            ..
        })
    }
}

/// The legacy link of a pull request to an issue (PHP's `GithubLinkedPullRequest`). It has two
/// owners, the issue and the installation, both with a foreign key: a row is in the workspace only
/// when both are (a row whose owners disagree is never returned, and a force delete that reaches it
/// is refused). `insert_all` cannot prove such a row's workspace from one reference, so it refuses
/// the model: rows go through `ws.create`.
#[model]
pub struct GithubLinkedPullRequest {
    pub id: u64,
    pub issue_id: u64,
    pub installation_id: u64,
    pub pr_number: u32,
    pub pr_node_id: Option<String>,
    pub pr_title: String,
    #[default]
    pub pr_state: String,
    pub pr_url: String,
    pub branch_name: String,
    pub author_login: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub opened_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub closed_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub merged_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GithubLinkedPullRequest {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    // `issue_id` is not immutable: PHP's upsert on `(installation_id, pr_node_id)` rewrites it
    // (inventory quirk 8); the door checks the new issue like any reference.
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(GithubLinkedPullRequest::issue_id),
        Reference::parent::<GithubInstallation, _>(GithubLinkedPullRequest::installation_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[GithubLinkedPullRequest::installation_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(GithubLinkedPullRequest::issue_id, workspace_id)
            & owned_through::<Self, GithubInstallation>(GithubLinkedPullRequest::installation_id, workspace_id)
    }
}

/// The issue and the installation decide the workspace: pass both.
#[factory(GithubLinkedPullRequest)]
pub struct GithubLinkedPullRequestFactory;

impl GithubLinkedPullRequestFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<GithubLinkedPullRequest> {
        let number = random_number(fake);
        create!(GithubLinkedPullRequest {
            pr_number: number,
            pr_node_id: format!("PR_{number}"),
            pr_title: fake.sentence(),
            pr_state: "open",
            pr_url: format!("https://github.com/acme/app/pull/{number}"),
            branch_name: format!("feature/{}", fake.unique().slug()),
            ..
        })
    }
}

/// A link between a branch or a pull request and an issue or a project (PHP's `GithubLink`). Both
/// ends are polymorphic and neither has a foreign key, so no reference can be declared: a link is in
/// the workspace only when its linkable ([`LINKABLES`]) AND its source ([`SOURCES`]) are, each
/// listed type by type. A link whose two ends disagree, or of any other type, matches nothing (fail
/// closed): it is invisible, cannot be created, and a force delete never reaches it through the
/// door (D102). A link to a trashed branch, issue or project is invisible too, as PHP's
/// `SoftDeletes` relations hide it.
#[model]
pub struct GithubLink {
    pub id: u64,
    pub source_type: String,
    pub source_id: u64,
    pub linkable_type: String,
    pub linkable_id: u64,
    pub linked_by_user_id: Option<u64>,
    #[default]
    pub auto: bool,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GithubLink {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::member(GithubLink::linked_by_user_id)];
    // A link never moves: PHP creates it on its unique key and deletes it.
    const IMMUTABLE: &'static [&'static str] = &[
        GithubLink::source_type.name(),
        GithubLink::source_id.name(),
        GithubLink::linkable_type.name(),
        GithubLink::linkable_id.name(),
        GithubLink::linked_by_user_id.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        let linkable = (GithubLink::linkable_type.eq(LINKABLE_ISSUE)
            & owned_through::<Self, Issue>(GithubLink::linkable_id, workspace_id))
            | (GithubLink::linkable_type.eq(LINKABLE_PROJECT)
                & owned_through::<Self, Project>(GithubLink::linkable_id, workspace_id));
        let source = (GithubLink::source_type.eq(SOURCE_BRANCH)
            & owned_through::<Self, GithubBranch>(GithubLink::source_id, workspace_id))
            | (GithubLink::source_type.eq(SOURCE_PULL_REQUEST)
                & owned_through::<Self, GithubPullRequest>(GithubLink::source_id, workspace_id));
        linkable & source
    }
}

/// Both ends decide the workspace: pass `source_type`, `source_id`, `linkable_type` and
/// `linkable_id`.
#[factory(GithubLink)]
pub struct GithubLinkFactory;

impl GithubLinkFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<GithubLink> {
        create!(GithubLink { auto: true, .. })
    }
}

/// A webhook delivery GitHub sent (PHP's `GithubWebhookEvent`). Owned through its installation,
/// which is NULL for a delivery of an installation no workspace has: such a row belongs to no
/// workspace and the door never reads, writes nor deletes it ([`owned_through_nullable`]).
#[model]
pub struct GithubWebhookEvent {
    pub id: u64,
    pub delivery_id: String,
    pub installation_id: Option<u64>,
    pub installation_external_id: Option<String>,
    pub event_type: String,
    pub action: Option<String>,
    pub repository_full_name: Option<String>,
    pub sender_login: Option<String>,
    #[default]
    pub signature_ok: bool,
    pub payload: serde_json::Value,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub processed_at: Option<Timestamp>,
    pub processing_error: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub received_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GithubWebhookEvent {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<GithubInstallation, _>(
        GithubWebhookEvent::installation_id,
    )];
    // A delivery is a record of what GitHub sent: only its processing columns change.
    const IMMUTABLE: &'static [&'static str] = &[
        GithubWebhookEvent::delivery_id.name(),
        GithubWebhookEvent::installation_id.name(),
        GithubWebhookEvent::payload.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through_nullable::<Self, GithubInstallation>(GithubWebhookEvent::installation_id, workspace_id)
    }
}

/// The installation decides the workspace: pass `installation_id`.
#[factory(GithubWebhookEvent)]
pub struct GithubWebhookEventFactory;

impl GithubWebhookEventFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<GithubWebhookEvent> {
        create!(GithubWebhookEvent {
            delivery_id: fake.uuid().to_string(),
            event_type: "ping",
            signature_ok: true,
            payload: serde_json::json!({}),
            received_at: laravel::now(),
            ..
        })
    }
}
