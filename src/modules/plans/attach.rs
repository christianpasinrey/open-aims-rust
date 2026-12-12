//! PHP: `App\Core\Mcp\AttachesPlan::attachPlan`, for an issue or a project. At most one current plan
//! per planable; the previous ones stay as history (`is_current = false`) and versions count up.

use laravel::model::Fill;
use serde_json::{Value, json};

use super::models::{ISSUE_PLANABLE, PROJECT_PLANABLE, Plan};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;

/// What a tool hands over to be stored as the current plan.
#[derive(Clone)]
pub struct PlanDraft {
    pub content: String,
    /// `"html"` or anything else, which is stored as `"md"` (PHP's `$format === 'html' ? 'html' : 'md'`).
    pub format: String,
    /// The libraries to inject; an empty list is stored as `null`.
    pub libs: Vec<String>,
    pub created_by_user_id: Option<u64>,
}

/// The model a plan hangs from (PHP's `planable` morph).
#[derive(Clone, Copy)]
pub enum Planable<'a> {
    Issue(&'a Issue),
    Project(&'a Project),
}

impl Planable<'_> {
    /// The `planable_type` PHP stores (no morph map: the class name).
    pub fn morph_class(self) -> &'static str {
        match self {
            Planable::Issue(_) => ISSUE_PLANABLE,
            Planable::Project(_) => PROJECT_PLANABLE,
        }
    }

    pub fn id(self) -> u64 {
        match self {
            Planable::Issue(issue) => issue.id,
            Planable::Project(project) => project.id,
        }
    }

    /// The planable's row read again `FOR UPDATE` through the door: another workspace's row, or a
    /// trashed one, is `OutsideWorkspace`.
    async fn lock(self, ws: &CurrentWorkspace) -> laravel::Result<u64> {
        Ok(match self {
            Planable::Issue(issue) => ws.lock(issue).await?.id,
            Planable::Project(project) => ws.lock(project).await?.id,
        })
    }
}

#[derive(Fill)]
#[fills(Plan)]
struct NewPlan {
    planable_type: String,
    planable_id: u64,
    format: String,
    content: String,
    libs: Option<Value>,
    version: u32,
    is_current: bool,
    created_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Plan)]
struct Demotion {
    is_current: bool,
}

/// Stores `draft` as the current plan of `planable`: the next version number after every plan it
/// ever had, the previous current plans demoted. Call inside the caller's transaction, which this
/// joins: the planable's row is locked first, so two concurrent attaches take turns and there is one
/// current plan whatever the interleaving (PHP's `lockForUpdate()->max('version')`).
///
/// **Precondition: the caller's transaction must have locked the planable's row (`FOR UPDATE`) as
/// its first statement, with no plain (consistent) read before it, or have created that row itself**
/// (no other transaction can see it, so none can attach to it first). The plans are read with a
/// plain read, whose REPEATABLE READ snapshot is taken at the transaction's first consistent read;
/// only when that comes after the lock does it see the plan a competing call committed. Break it and
/// two calls get the same version and two current plans, which no unique key catches. The callers:
/// `save_edit` (`lock_for_edit` first; `tests/mcp_issues_write_locks.rs` checks the order),
/// `issues-create` (a new issue), `projects-create` (a new project) and `projects-update`
/// (`save_project_edit` takes `lock_project` first; `tests/projects_write_locks.rs`).
pub async fn attach_plan(ws: &CurrentWorkspace, planable: Planable<'_>, draft: PlanDraft) -> laravel::Result<Plan> {
    // A plan's parent is polymorphic, so the door cannot check it on insert: the lock reads the
    // planable through the door.
    let planable_id = planable.lock(ws).await?;

    let plans = ws
        .query::<Plan>()
        .filter(Plan::planable_type.eq(planable.morph_class()) & Plan::planable_id.eq(planable_id))
        .order_by(Plan::id)
        // A plain read, unlike PHP's `lockForUpdate()->max('version')`: under REPEATABLE READ a
        // locking read of this range takes next-key locks up to the index's supremum, which every
        // attach to a planable without later plans shares, and two such attaches deadlock on insert
        // intention often enough to exhaust the retries (task 2.9, `plan_updates_on_different_issues_never_fail`).
        // It is still current: every caller takes the planable's row lock as its transaction's first
        // statement, so the snapshot this read opens is taken after the previous attach committed.
        .get()
        .await?;
    let next_version = plans.iter().map(|plan| plan.version).max().unwrap_or(0) + 1;
    for plan in plans.iter().filter(|plan| plan.is_current) {
        ws.update(plan, Demotion { is_current: false }).await?;
    }

    ws.create(NewPlan {
        planable_type: planable.morph_class().to_owned(),
        planable_id,
        format: if draft.format == "html" { "html" } else { "md" }.to_owned(),
        content: draft.content,
        libs: (!draft.libs.is_empty()).then(|| json!(draft.libs)),
        version: next_version,
        is_current: true,
        created_by_user_id: draft.created_by_user_id,
    })
    .await
}

/// [`attach_plan`] for an issue. Public also for the real-server lock probe (`tests/real_server.rs`).
pub async fn attach_issue_plan(ws: &CurrentWorkspace, issue: &Issue, draft: PlanDraft) -> laravel::Result<Plan> {
    attach_plan(ws, Planable::Issue(issue), draft).await
}

/// The planable's current plan (PHP's `plans()->where('is_current', true)->latest('id')->first()`).
pub async fn current_plan(ws: &CurrentWorkspace, planable: Planable<'_>) -> laravel::Result<Option<Plan>> {
    ws.query::<Plan>()
        .filter(
            Plan::planable_type.eq(planable.morph_class())
                & Plan::planable_id.eq(planable.id())
                & Plan::is_current.eq(true),
        )
        .order_by(Plan::id.desc())
        .first()
        .await
}
