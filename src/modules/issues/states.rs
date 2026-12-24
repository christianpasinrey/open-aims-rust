//! Moving an issue to a kind of state, whichever name its team gave it.

use laravel::validation::Sometimes;

use super::models::Issue;
use super::write::{IssueEdit, save_update};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::teams::models::WorkflowState;

/// The team's first state of type `kind`.
pub async fn first_state(ws: &CurrentWorkspace, team_id: u64, kind: &str) -> laravel::Result<Option<WorkflowState>> {
    ws.query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team_id) & WorkflowState::kind.eq(kind))
        .order_by(WorkflowState::position)
        .order_by(WorkflowState::id)
        .first()
        .await
}

/// Moves the issue there with its history; nothing when the team has no such state.
pub async fn move_to(ws: &CurrentWorkspace, issue: &Issue, kind: &str) -> laravel::Result<()> {
    let Some(state) = first_state(ws, issue.team_id, kind).await? else {
        return Ok(());
    };
    if issue.workflow_state_id == state.id {
        return Ok(());
    }
    let edit = IssueEdit {
        workflow_state_id: Sometimes::Present(state.id),
        ..IssueEdit::default()
    };
    save_update(ws, issue, edit, Some(&state), None).await
}
