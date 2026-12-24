//! Sprint planning (HaTRuM's `SprintPlanner`): the dates of a team's next sprint, from its cadence,
//! and closing a sprint with what is left in it.

use std::collections::HashSet;

use laravel::db;
use laravel::model::Fill;
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};

use crate::actions::deadlocks::{outermost, retrying_deadlocks};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::cycles::models::Cycle;
use crate::modules::cycles::write::{NewCycleError, NewCycleInput, create_cycle, in_range};
use crate::modules::issues::models::Issue;
use crate::modules::offers::plan::DevelopmentPlan;
use crate::modules::teams::models::{Team, WorkflowState};

/// The first and last day of the sprint after the one that ended on `last_end`, or of the first
/// sprint: it starts on the ISO weekday `start_weekday` (1 = Monday) and lasts `weeks`. Whole sprints
/// are skipped until one is not over yet, so a team that stopped planning for months does not get a
/// sprint in the past (the fork gives it one). `None` past the last day the columns hold.
pub fn next_dates(last_end: Option<Date>, today: Date, weeks: u8, start_weekday: u8) -> Option<(Date, Date)> {
    let from = match last_end {
        Some(day) => day.tomorrow().ok()?,
        None => today,
    };
    let weekday = i64::from(start_weekday.clamp(1, 7));
    let wait = (weekday - i64::from(from.weekday().to_monday_one_offset())).rem_euclid(7);
    let length = i64::from(weeks.max(1)) * 7;

    let mut start = from.checked_add(wait.days()).ok()?;
    loop {
        let end = start.checked_add((length - 1).days()).ok()?;
        if !in_range(end) {
            return None;
        }
        if end >= today {
            return Some((start, end));
        }
        start = start.checked_add(length.days()).ok()?;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarryTo {
    /// The team's next open sprint, created if there is none.
    Next,
    Backlog,
}

#[derive(Debug)]
pub struct Closed {
    pub moved: usize,
    pub to_backlog: usize,
    /// The sprint the unfinished issues went to.
    pub next: Option<Cycle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseError {
    AlreadyClosed,
    /// The next sprint could not be created; nothing changed.
    NoNextSprint(NewCycleError),
}

#[derive(Fill)]
#[fills(Issue)]
struct MovedIssue {
    cycle_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Cycle)]
struct ClosedCycle {
    completed_at: Option<Timestamp>,
}

/// Closes `cycle` of `team`: what is not completed or canceled goes to `carry_to`, the rest stays.
/// Like the fork, it records no activity on the issues.
///
/// An outermost transaction, run again after a deadlock: it holds the cycle and then takes its
/// issues, and an edit that moves an issue to this cycle takes them the other way round.
pub async fn close(
    ws: &CurrentWorkspace,
    team: &Team,
    cycle: &Cycle,
    carry_to: CarryTo,
) -> laravel::Result<Result<Closed, CloseError>> {
    retrying_deadlocks(|| async move {
        db::transaction(async |transaction| {
            outermost(transaction.level())?;
            // The team first, as `create_cycle` does.
            ws.lock(team).await?;
            let cycle = ws.lock(cycle).await?;
            if cycle.completed_at.is_some() {
                return Ok(Err(CloseError::AlreadyClosed));
            }

            let unfinished = unfinished_issues(ws, &cycle).await?;

            // Work of a blocked package cannot enter a sprint, the next one either.
            let movable = if carry_to == CarryTo::Next {
                unblocked(ws, &unfinished).await?
            } else {
                HashSet::new()
            };
            let next = if movable.is_empty() {
                None
            } else {
                match next_open(ws, &cycle).await? {
                    Some(next) => Some(next),
                    None => match create_cycle(ws, team, NewCycleInput::default()).await? {
                        Ok(next) => Some(next),
                        Err(error) => return Ok(Err(CloseError::NoNextSprint(error))),
                    },
                }
            };

            for issue in &unfinished {
                let cycle_id = next
                    .as_ref()
                    .filter(|_| movable.contains(&issue.id))
                    .map(|next| next.id);
                ws.update(issue, MovedIssue { cycle_id }).await?;
            }
            ws.update(
                &cycle,
                ClosedCycle {
                    completed_at: Some(laravel::now().into()),
                },
            )
            .await?;

            Ok(Ok(Closed {
                moved: movable.len(),
                to_backlog: unfinished.len() - movable.len(),
                next,
            }))
        })
        .await
    })
    .await
}

/// The issues of `cycle` that are not completed or canceled: what a close moves.
pub(crate) async fn unfinished_issues(ws: &CurrentWorkspace, cycle: &Cycle) -> laravel::Result<Vec<Issue>> {
    let open_states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(cycle.team_id) & WorkflowState::kind.is_not_in(["completed", "canceled"]))
        .pluck(WorkflowState::id)
        .await?;
    ws.query::<Issue>()
        .filter(Issue::cycle_id.eq(cycle.id) & Issue::workflow_state_id.is_in(open_states))
        .order_by(Issue::id)
        .get()
        .await
}

/// The issues of `unfinished` that may go to another sprint: no offer's dependency blocks them.
pub(crate) async fn unblocked(ws: &CurrentWorkspace, unfinished: &[Issue]) -> laravel::Result<HashSet<u64>> {
    let plan = DevelopmentPlan::load(ws, unfinished).await?;
    Ok(unfinished
        .iter()
        .filter(|issue| plan.as_ref().is_none_or(|plan| plan.blocker_of(issue).is_none()))
        .map(|issue| issue.id)
        .collect())
}

/// The team's first open sprint that starts after `cycle` does.
pub(crate) async fn next_open(ws: &CurrentWorkspace, cycle: &Cycle) -> laravel::Result<Option<Cycle>> {
    ws.query::<Cycle>()
        .filter(Cycle::team_id.eq(cycle.team_id) & Cycle::starts_at.gt(cycle.starts_at) & Cycle::completed_at.is_null())
        .order_by(Cycle::starts_at)
        .first()
        .await
}

#[cfg(test)]
mod tests {
    use laravel::time::civil::Date;

    use super::next_dates;

    fn day(text: &str) -> Date {
        text.parse().unwrap()
    }

    fn dates(last_end: Option<&str>, today: &str, weeks: u8, weekday: u8) -> Option<(String, String)> {
        next_dates(last_end.map(day), day(today), weeks, weekday).map(|(a, b)| (a.to_string(), b.to_string()))
    }

    fn some(start: &str, end: &str) -> Option<(String, String)> {
        Some((start.to_owned(), end.to_owned()))
    }

    #[test]
    fn the_first_sprint_waits_for_the_teams_weekday() {
        // 2026-12-02 is a Wednesday.
        assert_eq!(dates(None, "2026-12-02", 2, 1), some("2026-12-07", "2026-12-20"));
        assert_eq!(dates(None, "2026-12-02", 1, 3), some("2026-12-02", "2026-12-08"));
        assert_eq!(dates(None, "2026-12-02", 1, 7), some("2026-12-06", "2026-12-12"));
    }

    #[test]
    fn the_next_one_follows_the_last() {
        assert_eq!(
            dates(Some("2026-12-13"), "2026-12-10", 1, 1),
            some("2026-12-14", "2026-12-20")
        );
        // Closed late: the sprint already running, not a week without one.
        assert_eq!(
            dates(Some("2026-12-13"), "2026-12-16", 2, 1),
            some("2026-12-14", "2026-12-27")
        );
    }

    #[test]
    fn a_sprint_that_is_already_over_is_skipped() {
        assert_eq!(
            dates(Some("2026-06-14"), "2026-12-16", 2, 1),
            some("2026-12-14", "2026-12-27")
        );
    }

    #[test]
    fn there_is_no_sprint_past_the_last_day_of_the_column() {
        assert_eq!(dates(Some("2038-01-17"), "2026-12-16", 2, 1), None);
    }
}
