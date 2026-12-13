//! Issue counts per project (and per milestone) without a `COUNT` per row (decision D48): two
//! `pluck` queries through the door, tallied in memory, so the number of queries does not depend on
//! how many projects are counted. PHP's `withCount` runs under the `Issue` scope: trashed issues are
//! never counted; whether archived ones are depends on the page (D49).

use std::collections::HashMap;

use laravel::model::Column;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::WorkflowState;

/// Whether archived issues are counted: `projects/Index`, `projects-list` and the board overview
/// count them; the project page, the milestone page and `issue_breakdown` do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Archived {
    Included,
    Excluded,
}

/// `(total, completed)` per project id, where completed means the issue's state is of type
/// `completed`. A project without issues has no entry.
pub async fn issue_counts(
    ws: &CurrentWorkspace,
    project_ids: &[u64],
    archived: Archived,
) -> laravel::Result<HashMap<u64, (u64, u64)>> {
    count_by(ws, Issue::project_id, project_ids, archived).await
}

/// [`issue_counts`] for milestones (PHP's `issues as total_issues` on `ProjectMilestone`, always
/// without archived issues).
pub async fn milestone_counts(
    ws: &CurrentWorkspace,
    milestone_ids: &[u64],
) -> laravel::Result<HashMap<u64, (u64, u64)>> {
    count_by(ws, Issue::project_milestone_id, milestone_ids, Archived::Excluded).await
}

/// [`milestone_counts`] with the archived issues counted too, as `projects-get` shows them (PHP's
/// `withCount` on the milestones has no `archived_at` filter, unlike the milestone page).
pub async fn milestone_counts_including_archived(
    ws: &CurrentWorkspace,
    milestone_ids: &[u64],
) -> laravel::Result<HashMap<u64, (u64, u64)>> {
    count_by(ws, Issue::project_milestone_id, milestone_ids, Archived::Included).await
}

async fn count_by(
    ws: &CurrentWorkspace,
    column: Column<Issue, Option<u64>>,
    ids: &[u64],
    archived: Archived,
) -> laravel::Result<HashMap<u64, (u64, u64)>> {
    let mut counts: HashMap<u64, (u64, u64)> = HashMap::new();
    if ids.is_empty() {
        return Ok(counts);
    }
    let scope = |query: laravel::db::Builder<Issue>| {
        let query = query.filter(column.is_in(ids.to_vec()));
        match archived {
            Archived::Included => query,
            Archived::Excluded => query.filter(Issue::archived_at.is_null()),
        }
    };
    let all = scope(ws.query::<Issue>()).pluck(column).await?;
    let completed_states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::kind.eq("completed"))
        .select_column(WorkflowState::id);
    let completed = scope(ws.query::<Issue>())
        .filter(Issue::workflow_state_id.is_in(completed_states))
        .pluck(column)
        .await?;
    for id in all.into_iter().flatten() {
        counts.entry(id).or_default().0 += 1;
    }
    for id in completed.into_iter().flatten() {
        counts.entry(id).or_default().1 += 1;
    }
    Ok(counts)
}
