//! Passing work from one teammate to another, agent or person, and the order of a queue.

use laravel::db;
use laravel::model::Fill;
use laravel::validation::Sometimes;

use super::queue::{is_closed, is_startable};
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::issues::comments;
use crate::modules::issues::identifier::{IssueCall, gone_since_read};
use crate::modules::issues::models::Issue;
use crate::modules::issues::states::first_state;
use crate::modules::issues::write::{IssueEdit, save_update};
use crate::modules::teams::models::WorkflowState;

#[derive(Fill)]
#[fills(Issue)]
struct Place {
    sort_order: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Top,
    Bottom,
}

/// Why the issue cannot change hands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Closed,
    InReview,
}

impl Refusal {
    pub fn message(self, identifier: &str) -> String {
        match self {
            Self::Closed => laravel::lang::get!(
                ":identifier is already closed; create a new task with issues-create.",
                identifier = identifier
            ),
            Self::InReview => laravel::lang::get!(
                ":identifier is in review: wait for a person to approve or return it.",
                identifier = identifier
            ),
        }
    }
}

/// Gives the issue to `to`, not started again, with the note as an internal comment.
pub async fn pass(
    ws: &CurrentWorkspace,
    issue: &Issue,
    from: &User,
    to: &User,
    note: &str,
    position: Position,
) -> laravel::Result<Result<(), Refusal>> {
    db::transaction_with_attempts(3, async |_| {
        let issue = ws
            .lock(issue)
            .await
            .map_err(|error| gone_since_read(IssueCall::Row, error))?;
        let state = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::id.eq(issue.workflow_state_id))
            .first_or_fail()
            .await?;
        if is_closed(&state) {
            return Ok(Err(Refusal::Closed));
        }
        if issue.in_review_since.is_some() {
            return Ok(Err(Refusal::InReview));
        }
        let sort_order = place(ws, &issue, to.id, position).await?;
        let issue = ws.update(&issue, Place { sort_order }).await?;
        let todo = if is_startable(&state) {
            None
        } else {
            first_state(ws, issue.team_id, "unstarted").await?
        };
        let edit = IssueEdit {
            assignee_user_id: Sometimes::Present(Some(to.id)),
            workflow_state_id: todo
                .as_ref()
                .map_or(Sometimes::Missing, |state| Sometimes::Present(state.id)),
            ..IssueEdit::default()
        };
        save_update(ws, &issue, edit, todo.as_ref(), None).await?;
        let body = laravel::lang::get!(
            ":from passes this task to :to.\n\n:note",
            from = from.name,
            to = to.name,
            note = note
        );
        comments::internal(ws, issue.id, body).await?;
        Ok(Ok(()))
    })
    .await
}

/// The `sort_order` of the first or last place of the queue of `user_id`. The column holds no
/// number below zero, so a first place there makes room by moving the others one down.
async fn place(ws: &CurrentWorkspace, issue: &Issue, user_id: u64, position: Position) -> laravel::Result<u64> {
    let others = not_started(ws, user_id)
        .await?
        .into_iter()
        .filter(|other| other.id != issue.id)
        .collect::<Vec<_>>();
    if position == Position::Bottom {
        return Ok(others
            .iter()
            .map(|other| other.sort_order)
            .max()
            .map_or(1, |last| last + 1));
    }
    match others.iter().map(|other| other.sort_order).min() {
        Some(0) => {
            for other in &others {
                let sort_order = other.sort_order + 1;
                ws.update(other, Place { sort_order }).await?;
            }
            Ok(0)
        }
        Some(first) => Ok(first - 1),
        None => Ok(0),
    }
}

async fn not_started(ws: &CurrentWorkspace, user_id: u64) -> laravel::Result<Vec<Issue>> {
    let states = ws
        .query::<WorkflowState>()
        .get()
        .await?
        .iter()
        .filter(|state| is_startable(state))
        .map(|state| state.id)
        .collect::<Vec<_>>();
    ws.query::<Issue>()
        .filter(Issue::assignee_user_id.eq(user_id) & Issue::workflow_state_id.is_in(states))
        .order_by(Issue::id)
        .get()
        .await
}

/// Puts the queue of `owner_id` in this order; the ids of `issues` that are not in it are answered
/// and left as they are.
pub async fn order(ws: &CurrentWorkspace, owner_id: u64, issues: &[Issue]) -> laravel::Result<Vec<u64>> {
    db::transaction(async |_| {
        let queue = not_started(ws, owner_id).await?;
        let mut skipped = Vec::new();
        for (sort_order, issue) in (1..).zip(issues) {
            match queue.iter().find(|queued| queued.id == issue.id) {
                Some(queued) => {
                    ws.update(queued, Place { sort_order }).await?;
                }
                None => skipped.push(issue.id),
            }
        }
        Ok(skipped)
    })
    .await
}
