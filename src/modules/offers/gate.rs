//! What an offer's dependencies allow day to day: a task of an accepted package cannot enter a sprint
//! nor start while a package it needs is not accepted and done.

use laravel::validation::Sometimes;

use super::models::{ACCEPTED, OfferPackage};
use super::plan::DevelopmentPlan;
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::WorkflowState;

/// Why `issue` cannot take the sprint or the state an edit gives it; `None` when it can.
pub async fn refusal(
    ws: &CurrentWorkspace,
    issue: &Issue,
    cycle: &Sometimes<Option<u64>>,
    new_state: Option<&WorkflowState>,
) -> laravel::Result<Option<String>> {
    let enters = matches!(cycle, Sometimes::Present(Some(id)) if issue.cycle_id != Some(*id));
    let starts = match new_state {
        Some(state) if state.kind == "started" => !is_started(ws, issue).await?,
        _ => false,
    };
    if !enters && !starts {
        return Ok(None);
    }
    let plan = DevelopmentPlan::load(ws, std::slice::from_ref(issue)).await?;
    Ok(plan.as_ref().and_then(|plan| plan.blocker_of(issue)).map(why))
}

async fn is_started(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<bool> {
    ws.query::<WorkflowState>()
        .filter(WorkflowState::id.eq(issue.workflow_state_id) & WorkflowState::kind.eq("started"))
        .exists()
        .await
}

fn why(blocker: &OfferPackage) -> String {
    if blocker.status == ACCEPTED {
        laravel::lang::get!(
            "Blocked task: its package depends on “:package”, which is not finished yet.",
            package = blocker.title
        )
    } else {
        laravel::lang::get!(
            "Blocked task: its package depends on “:package”, which the client has not accepted yet.",
            package = blocker.title
        )
    }
}
