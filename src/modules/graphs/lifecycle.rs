//! Deleting graphs: what an owner's hard delete needs before `ws.force_delete` will take the owner.
//!
//! Every path reaches `ws.force_delete_all`, whose filter is checked by its plain read only: a row
//! changed between that read and the lock is deleted all the same. So the public surface takes
//! typed owners and ids, never a free condition, and every filter it builds names only the key and
//! `IMMUTABLE` columns (Task 4.2, review M2 of Task 4.1; pinned by
//! `graph_deletes_filter_by_the_key_and_immutable_columns_only`).

use laravel::db;
use laravel::db::Condition;

use crate::actions::deadlocks::{outermost, retrying_deadlocks};
use crate::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use crate::modules::graphs::models::{Graph, OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT};
use crate::modules::projects::models::ProjectMilestone;

/// At most this many ids in one [`delete_graphs`] call (the cap every array argument has).
pub const MAX_GRAPH_IDS: usize = 100;

/// The owners whose graphs [`delete_graphs_of`] deletes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphOwners {
    /// The graphs of one issue.
    Issue(u64),
    /// The graphs of one project (not those of its milestones).
    Project(u64),
    /// The graphs of every milestone of the project, trashed milestones included. A milestone never
    /// changes project (`ProjectMilestone::project_id` is `IMMUTABLE`), so the subquery's answer for
    /// a graph cannot change between the read and the lock.
    MilestonesOfProject(u64),
}

/// Deletes the graphs `ids` names in this workspace, with their references and edges (the schema's
/// `ON DELETE CASCADE`, judged by the door's foreign-key walk), in the caller's transaction; nodes are
/// kept (they are the workspace's canonical nodes, shared by other graphs). Returns the graphs
/// deleted: an id of another workspace and one naming no graph both count 0. More than
/// [`MAX_GRAPH_IDS`] ids is an error and nothing is deleted.
///
/// One `ws.force_delete_all`: a constant number of statements however many graphs match. A graph
/// has no `deleting` hook and nothing listens for its `Deleted`. A graph is in the workspace by its
/// `workspace_id` alone (D81), so graphs of a trashed or deleted owner are reached too.
pub async fn delete_graphs(ws: &CurrentWorkspace, ids: &[u64]) -> laravel::Result<u64> {
    if ids.len() > MAX_GRAPH_IDS {
        return Err(laravel::Error::msg(format!(
            "delete_graphs takes at most {MAX_GRAPH_IDS} ids, not {}",
            ids.len()
        )));
    }
    if ids.is_empty() {
        return Ok(0);
    }
    delete_matching(ws, Graph::id.is_in(ids.to_vec())).await
}

/// [`delete_graphs`] for every graph of `owners` (graphs per owner are unbounded, D70: no id list is
/// built; the milestones are a subquery).
pub async fn delete_graphs_of(ws: &CurrentWorkspace, owners: GraphOwners) -> laravel::Result<u64> {
    let filter = match owners {
        GraphOwners::Issue(id) => Graph::owner_type.eq(OWNER_ISSUE) & Graph::owner_id.eq(id),
        GraphOwners::Project(id) => Graph::owner_type.eq(OWNER_PROJECT) & Graph::owner_id.eq(id),
        GraphOwners::MilestonesOfProject(project_id) => {
            let milestones = ws
                .query_with_trashed::<ProjectMilestone>()
                .filter(ProjectMilestone::project_id.eq(project_id))
                .select_column(ProjectMilestone::id);
            Graph::owner_type.eq(OWNER_MILESTONE) & Graph::owner_id.is_in(milestones)
        }
    };
    delete_matching(ws, filter).await
}

/// PHP's `GraphsDelete` write: in ONE root transaction, `graph` locked `FOR UPDATE` by key FIRST,
/// then [`delete_graphs`] (its references and edges with it; nodes stay). `false`, and nothing
/// written, when the graph is gone since it was read (deleted by another call meanwhile): the tool
/// answers its "not found" text. Rerun after a deadlock (the closure only re-reads). Must not run
/// inside another transaction.
pub async fn delete_graph(ws: &CurrentWorkspace, graph: &Graph) -> laravel::Result<bool> {
    retrying_deadlocks(|| async {
        db::transaction(async |transaction| {
            outermost(transaction.level())?;
            match ws.lock(graph).await {
                Ok(_) => {}
                Err(error)
                    if matches!(
                        error.downcast_ref::<WorkspaceViolation>(),
                        Some(WorkspaceViolation::OutsideWorkspace)
                    ) =>
                {
                    return Ok(false);
                }
                Err(error) => return Err(error),
            }
            Ok(delete_graphs(ws, &[graph.id]).await? == 1)
        })
        .await
    })
    .await
}

/// The one call into the door; private so that no caller passes a filter on a mutable column.
async fn delete_matching(ws: &CurrentWorkspace, filter: Condition) -> laravel::Result<u64> {
    ws.force_delete_all::<Graph>(filter).await
}
