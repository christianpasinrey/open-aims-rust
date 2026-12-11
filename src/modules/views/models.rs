use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned};
use crate::modules::teams::models::Team;

/// PHP's `IssueView`: a saved issue filter, personal, of a team or of the whole workspace.
/// `filters` is free JSON.
#[model]
pub struct IssueView {
    pub id: u64,
    pub workspace_id: u64,
    pub name: String,
    pub description: Option<String>,
    pub owner_user_id: u64,
    #[default]
    pub scope: String,
    pub team_id: Option<u64>,
    pub filters: serde_json::Value,
    #[default]
    pub grouping: String,
    #[default]
    pub sorting: String,
    #[default]
    pub is_favorite: bool,
    #[default]
    pub sort_order: u32,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for IssueView {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(IssueView::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::member(IssueView::owner_user_id),
        Reference::parent::<Team, _>(IssueView::team_id),
    ];
    // No PHP path hands a view to another user (`IssueViewWriteController::update` does not
    // validate the owner).
    const IMMUTABLE: &'static [&'static str] = &[IssueView::owner_user_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        IssueView::workspace_id.eq(workspace_id)
    }
}

/// The workspace and the owner decide where it lives, so the definition sets neither: pass
/// `workspace_id` and `owner_user_id`.
#[factory(IssueView)]
pub struct IssueViewFactory;

impl IssueViewFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<IssueView> {
        create!(IssueView {
            name: fake.word(),
            filters: serde_json::json!({}),
            ..
        })
    }
}
