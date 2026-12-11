//! The timestamps a move to a workflow state sets, shared by `IssueWriteController@update`
//! (`:119-133`), `IssuesUpdate`, `IssuesTransition` and `IssuesStart`.
//!
//! The web path tests `started`, then `completed` / `canceled` with separate `if`s and the MCP paths
//! chain them with `elseif`; one state has one type, so the effect is the same.

use laravel::time::Timestamp;

use crate::modules::issues::models::Issue;

/// The columns to stamp with `now()`; `None` leaves a column as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateStamps {
    pub started_at: Option<Timestamp>,
    pub completed_at: Option<Timestamp>,
    pub canceled_at: Option<Timestamp>,
}

/// What moving `issue` into a state of type `state_type` stamps: `started` only the first time
/// (`started_at` still null), `completed` and `canceled` on every move. A `completed_at` set by an
/// earlier move is never cleared, as in PHP.
pub fn stamps(state_type: &str, issue: &Issue) -> StateStamps {
    let now: Timestamp = laravel::now().into();
    match state_type {
        "started" if issue.started_at.is_none() => StateStamps {
            started_at: Some(now),
            ..StateStamps::default()
        },
        "completed" => StateStamps {
            completed_at: Some(now),
            ..StateStamps::default()
        },
        "canceled" => StateStamps {
            canceled_at: Some(now),
            ..StateStamps::default()
        },
        _ => StateStamps::default(),
    }
}
