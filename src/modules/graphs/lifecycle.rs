//! Deleting graphs: what an owner's hard delete needs before `ws.force_delete` will take the owner.

use laravel::db::{self, Condition};

use crate::core::workspace::CurrentWorkspace;
use crate::modules::graphs::models::Graph;

/// Deletes the graphs `graphs` (a condition on [`Graph`]) matches in this workspace, with their
/// references and edges (the schema's `ON DELETE CASCADE`, judged row by row by the door's
/// `force_delete` walk), in the caller's transaction; nodes are kept (they are the workspace's
/// canonical nodes, shared by other graphs). Returns the graphs deleted.
///
/// Graphs of a trashed owner are included: the caller deletes the graphs of an owner it is about to
/// hard-delete, and that owner is in the trash (`force_delete_project`), so `ws.query` no longer
/// sees them. The condition only narrows the door's scope: a graph of another workspace, or of an
/// owner the door cannot see at all, is never reached.
pub async fn delete_graphs(ws: &CurrentWorkspace, graphs: Condition) -> laravel::Result<u64> {
    db::transaction(async |_| {
        // With trashed parents: the owners of these graphs may be in the trash (see above).
        let found = ws
            .query_with_trashed::<Graph>()
            .filter(graphs)
            .order_by(Graph::id)
            .get()
            .await?;
        for graph in &found {
            ws.force_delete(graph).await?;
        }
        Ok(found.len() as u64)
    })
    .await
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
