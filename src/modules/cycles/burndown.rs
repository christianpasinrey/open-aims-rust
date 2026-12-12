//! The burndown series of PHP's `CycleListController::burndownSeries`, for the current cycle only.
//!
//! One point per UTC day from the cycle's first day to its last, counted at the end of that day
//! (`23:59:59.999999`). A point is `projected` once its day ends after `min(now, ends_at)`. The
//! ideal line goes from the final scope down to zero in equal steps; PHP writes its floats with
//! `json_encode` (`php_number`).

use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::core::text::php_number;

const DAY_SECONDS: i64 = 86_400;
const MICROS: i64 = 1_000_000;

/// What the series reads of an issue of the cycle.
pub struct Entry<'a> {
    pub created_at: Option<Timestamp>,
    pub started_at: Option<Timestamp>,
    pub completed_at: Option<Timestamp>,
    /// The `type` of the state in the cycle's team's workflow, when the issue's state is one of them.
    pub state_kind: Option<&'a str>,
}

pub fn series(entries: &[Entry<'_>], starts_at: Timestamp, ends_at: Timestamp, now: Timestamp) -> Value {
    let first_day = starts_at.as_second().div_euclid(DAY_SECONDS);
    let last_day = ends_at.as_second().div_euclid(DAY_SECONDS);
    let up_to = now.as_microsecond().min(ends_at.as_microsecond());

    let mut points = Vec::new();
    for day in first_day..=last_day {
        let cursor = (day * DAY_SECONDS + DAY_SECONDS - 1) * MICROS + (MICROS - 1);
        let (mut scope, mut started, mut completed) = (0_u64, 0_u64, 0_u64);
        for entry in entries {
            let reached = |at: &Option<Timestamp>| at.as_ref().is_some_and(|at| at.as_microsecond() <= cursor);
            if !reached(&entry.created_at) {
                continue;
            }
            scope += 1;
            if reached(&entry.completed_at) {
                completed += 1;
            } else if reached(&entry.started_at) {
                started += 1;
            } else {
                match entry.state_kind {
                    Some("completed") => completed += 1,
                    Some("started") => started += 1,
                    _ => {}
                }
            }
        }
        points.push((date_of(day), scope, started, completed, cursor > up_to));
    }

    let final_scope = points.iter().map(|point| point.1).max().unwrap_or(0);
    let total_days = (points.len().max(1) - 1).max(1) as f64;
    let ideal: Vec<Value> = points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let scope = final_scope as f64;
            let value = (scope - scope * (index as f64 / total_days)).max(0.0);
            json!({ "date": point.0, "value": php_number(value) })
        })
        .collect();
    let points: Vec<Value> = points
        .iter()
        .map(|(date, scope, started, completed, projected)| {
            json!({ "date": date, "scope": scope, "started": started, "completed": completed, "projected": projected })
        })
        .collect();

    json!({ "points": points, "ideal": ideal, "finalScope": final_scope })
}

fn date_of(day: i64) -> String {
    Timestamp::from_second(day * DAY_SECONDS)
        .expect("a day of a stored cycle is inside the timestamp range")
        .strftime("%Y-%m-%d")
        .to_string()
}
