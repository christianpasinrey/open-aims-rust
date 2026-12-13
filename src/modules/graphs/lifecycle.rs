//! Deleting graphs: what an owner's hard delete needs before `ws.force_delete` will take the owner.

use laravel::db::Condition;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::graphs::models::Graph;

/// Deletes the graphs `graphs` (a condition on [`Graph`]) matches in this workspace, with their
/// references and edges (the schema's `ON DELETE CASCADE`, judged by the door's foreign-key walk), in
/// the caller's transaction; nodes are kept (they are the workspace's canonical nodes, shared by other
/// graphs). Returns the graphs deleted.
///
/// One `ws.force_delete_all`: a constant number of statements however many graphs match (graphs per
/// owner are unbounded, D70). A graph has no `deleting` hook and nothing listens for its `Deleted`.
///
/// A graph is in the workspace by its `workspace_id` alone (D81), so graphs of a trashed or deleted
/// owner are reached too. The condition only narrows the door's scope: a graph of another workspace
/// is never reached.
pub async fn delete_graphs(ws: &CurrentWorkspace, graphs: Condition) -> laravel::Result<u64> {
    ws.force_delete_all::<Graph>(graphs).await
}

/// [`delete_graphs`] for the graphs whose `owner_type` is `owner_type` and whose `owner_id` matches
/// `owner_ids` (a condition on [`Graph::owner_id`], such as `Graph::owner_id.eq(project.id)` or
/// `Graph::owner_id.is_in(milestones)` with a subquery: no list sized by data).
pub async fn delete_graphs_of_owners(
    ws: &CurrentWorkspace,
    owner_type: &str,
    owner_ids: Condition,
) -> laravel::Result<u64> {
    delete_graphs(ws, Graph::owner_type.eq(owner_type) & owner_ids).await
}
