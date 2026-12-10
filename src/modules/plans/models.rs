use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;

/// The `planable_type` PHP stores for a plan attached to an issue (no morph map: the class name).
pub const ISSUE_PLANABLE: &str = r"App\Modules\Issues\Models\Issue";
/// The `planable_type` PHP stores for a plan attached to a project.
pub const PROJECT_PLANABLE: &str = r"App\Modules\Projects\Models\Project";

/// A plan document attached to an issue or a project (PHP's `App\Models\Plan`, morph `planable`).
///
/// The table has no `workspace_id` and its parent is polymorphic, so no typed reference can be
/// declared: a plan is in a workspace when its planable is, and the planable types are listed one
/// by one in `in_workspace`. A plan of any other type matches nothing. A new planable model must
/// be added there.
#[model]
pub struct Plan {
    pub id: u64,
    pub planable_type: String,
    pub planable_id: u64,
    #[default]
    pub format: String,
    pub content: String,
    pub libs: Option<serde_json::Value>,
    #[default]
    pub version: u32,
    #[default]
    pub is_current: bool,
    pub created_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for Plan {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::member(Plan::created_by_user_id)];

    fn in_workspace(workspace_id: u64) -> Condition {
        (Plan::planable_type.eq(ISSUE_PLANABLE) & owned_through::<Self, Issue>(Plan::planable_id, workspace_id))
            | (Plan::planable_type.eq(PROJECT_PLANABLE)
                & owned_through::<Self, Project>(Plan::planable_id, workspace_id))
    }
}

/// The planable decides the workspace, so the definition sets neither `planable_type` nor
/// `planable_id`: pass both.
#[factory(Plan)]
pub struct PlanFactory;

impl PlanFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Plan> {
        create!(Plan {
            format: "md",
            content: fake.paragraph(),
            version: 1_u32,
            is_current: true,
            ..
        })
    }
}
