//! PHP: `App\Core\Mcp\AttachesPlan::attachPlan`, for an issue. At most one current plan per issue;
//! the previous ones stay as history (`is_current = false`) and versions count up.

use laravel::model::Fill;
use serde_json::{Value, json};

use super::models::{ISSUE_PLANABLE, Plan};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;

/// What a tool hands over to be stored as the issue's current plan.
#[derive(Clone)]
pub struct PlanDraft {
    pub content: String,
    /// `"html"` or anything else, which is stored as `"md"` (PHP's `$format === 'html' ? 'html' : 'md'`).
    pub format: String,
    /// The libraries to inject; an empty list is stored as `null`.
    pub libs: Vec<String>,
    pub created_by_user_id: Option<u64>,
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

/// Stores `draft` as the current plan of `issue`: the next version number after every plan the issue
/// ever had, the previous current plans demoted. Call inside the caller's transaction, which this
/// joins: the issue row is locked first, so two concurrent attaches take turns and there is one
/// current plan whatever the interleaving (PHP's `lockForUpdate()->max('version')`).
///
/// **Precondition: the caller's transaction must have locked this issue's row (`FOR UPDATE`) as its
/// first statement, with no plain (consistent) read before it.** The plans are read with a plain
/// read, whose REPEATABLE READ snapshot is taken at the transaction's first consistent read; only
/// when that comes after the issue lock does it see the plan a competing call committed. Break it
/// and two calls get the same version and two current plans, which no unique key catches.
/// `save_edit` (`lock_for_edit` first) is the only caller; `tests/mcp_issues_write_locks.rs` checks
/// the order. Public only for the real-server lock probe (`tests/real_server.rs`).
pub async fn attach_issue_plan(ws: &CurrentWorkspace, issue: &Issue, draft: PlanDraft) -> laravel::Result<Plan> {
    // A plan's parent is polymorphic, so the door cannot check it on insert: the lock reads the
    // issue through the door (another workspace's issue, or a trashed one, is `OutsideWorkspace`).
    let issue = ws.lock(issue).await?;

    let plans = ws
        .query::<Plan>()
        .filter(Plan::planable_type.eq(ISSUE_PLANABLE) & Plan::planable_id.eq(issue.id))
        .order_by(Plan::id)
        // A plain read, unlike PHP's `lockForUpdate()->max('version')`: under REPEATABLE READ a
        // locking read of this range takes next-key locks up to the index's supremum, which every
        // attach to an issue without later plans shares, and two such attaches deadlock on insert
        // intention often enough to exhaust the retries (task 2.9, `plan_updates_on_different_issues_never_fail`).
        // It is still current: every caller takes the issue's row lock as its transaction's first
        // statement, so the snapshot this read opens is taken after the previous attach committed.
        .get()
        .await?;
    let next_version = plans.iter().map(|plan| plan.version).max().unwrap_or(0) + 1;
    for plan in plans.iter().filter(|plan| plan.is_current) {
        ws.update(plan, Demotion { is_current: false }).await?;
    }

    ws.create(NewPlan {
        planable_type: ISSUE_PLANABLE.to_owned(),
        planable_id: issue.id,
        format: if draft.format == "html" { "html" } else { "md" }.to_owned(),
        content: draft.content,
        libs: (!draft.libs.is_empty()).then(|| json!(draft.libs)),
        version: next_version,
        is_current: true,
        created_by_user_id: draft.created_by_user_id,
    })
    .await
}
