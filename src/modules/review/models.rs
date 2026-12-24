use laravel::db::{Condition, Json};
use laravel::model::{Column, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::issues::models::Issue;

/// One line of how we will know the work is right.
#[model]
pub struct IssueCriterion {
    pub id: u64,
    pub issue_id: u64,
    #[default]
    pub position: u16,
    pub text: String,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for IssueCriterion {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<Issue, _>(IssueCriterion::issue_id)];
    const IMMUTABLE: &'static [&'static str] = &[IssueCriterion::issue_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(IssueCriterion::issue_id, workspace_id)
    }
}

/// The `status` of a delivery that waits for a person.
pub const SUBMITTED: &str = "submitted";
pub const APPROVED: &str = "approved";
pub const RETURNED: &str = "returned";
/// Another delivery took its place, or its variant was not chosen.
pub const SUPERSEDED: &str = "superseded";

/// Whether a criterion is met, and the proof.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub criterion_id: u64,
    pub met: bool,
    pub note: String,
}

/// Work handed in for a person to approve or return.
#[model]
pub struct Delivery {
    pub id: u64,
    pub issue_id: u64,
    pub submitted_by_user_id: Option<u64>,
    pub summary: String,
    pub preview_url: Option<String>,
    pub evidence: Option<Json<Vec<Evidence>>>,
    #[default]
    pub status: String,
    pub decided_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub decided_at: Option<Timestamp>,
    pub feedback: Option<String>,
    #[default]
    pub shared_with_client: bool,
    pub client_verdict: Option<String>,
    pub client_note: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub client_verdict_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for Delivery {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(Delivery::issue_id),
        Reference::member(Delivery::submitted_by_user_id),
        Reference::member(Delivery::decided_by_user_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[Delivery::issue_id.name(), Delivery::submitted_by_user_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(Delivery::issue_id, workspace_id)
    }
}

/// Which variant of an issue won, and why.
#[model]
pub struct Decision {
    pub id: u64,
    pub issue_id: u64,
    pub chosen_issue_id: Option<u64>,
    pub chosen_delivery_id: Option<u64>,
    pub rationale: String,
    pub decided_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for Decision {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(Decision::issue_id),
        Reference::parent::<Issue, _>(Decision::chosen_issue_id),
        Reference::parent::<Delivery, _>(Decision::chosen_delivery_id),
        Reference::member(Decision::decided_by_user_id),
    ];
    // A record: it is never edited.
    const UPDATABLE: bool = false;

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(Decision::issue_id, workspace_id)
    }
}

/// A question about an issue that a person has to answer.
#[model]
pub struct IssueQuestion {
    pub id: u64,
    pub issue_id: u64,
    #[default]
    pub position: u16,
    pub body: String,
    pub options: Option<Json<Vec<String>>>,
    pub asked_by_user_id: Option<u64>,
    pub answer: Option<String>,
    pub answered_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub answered_at: Option<Timestamp>,
    /// When its answer went back to the issue as a comment.
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub reported_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for IssueQuestion {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Issue, _>(IssueQuestion::issue_id),
        Reference::member(IssueQuestion::asked_by_user_id),
        Reference::member(IssueQuestion::answered_by_user_id),
    ];
    const IMMUTABLE: &'static [&'static str] =
        &[IssueQuestion::issue_id.name(), IssueQuestion::asked_by_user_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Issue>(IssueQuestion::issue_id, workspace_id)
    }
}
