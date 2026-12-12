//! The burndown series of PHP's `CycleListController::burndownSeries`, for the current cycle only.
//!
//! One point per UTC day from the cycle's first day to its last, counted at the end of that day
//! (`23:59:59.999999`). A point is `projected` once its day ends after `min(now, ends_at)`. The
//! ideal line goes from the final scope down to zero in equal steps; PHP writes its floats with
//! `json_encode` (`php_number`). A cycle longer than 366 days is shown by its first 366 days.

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

/// The series never has more points than this: a cycle longer than a year (PHP lets a member save
/// one of any length) is shown by its first 366 days, so the work per page view is bounded. A
/// cycle of up to 366 days is PHP's series, point for point (deliberate deviation, Task 3.6).
const MAX_POINTS: usize = 366;

pub fn series(entries: &[Entry<'_>], starts_at: Timestamp, ends_at: Timestamp, now: Timestamp) -> Value {
    let first_day = starts_at.as_second().div_euclid(DAY_SECONDS);
    let last_day = ends_at.as_second().div_euclid(DAY_SECONDS);
    let up_to = now.as_microsecond().min(ends_at.as_microsecond());
    let days = usize::try_from((last_day - first_day + 1).clamp(0, MAX_POINTS as i64)).unwrap_or(0);

    // Counting by days instead of looking at every issue on every day: an issue counts from the day
    // it was created, and from then on it is completed once its `completed_at` day is reached, else
    // started once its `started_at` day is, else by its state. Each stretch is added to a difference
    // array, so the work is O(days + issues).
    let mut scope_delta = vec![0_i64; days + 1];
    let mut started_delta = vec![0_i64; days + 1];
    let mut completed_delta = vec![0_i64; days + 1];
    // The first day (as an index into the series) from which a moment counts; `days` when never.
    let reached_from = |at: &Option<Timestamp>| match at {
        Some(at) => {
            usize::try_from((at.as_second().div_euclid(DAY_SECONDS) - first_day).clamp(0, days as i64)).unwrap_or(days)
        }
        None => days,
    };
    fn add(delta: &mut [i64], from: usize, to: usize) {
        if from < to {
            delta[from] += 1;
            delta[to] -= 1;
        }
    }
    for entry in entries {
        let created = reached_from(&entry.created_at);
        let (completed, started) = (reached_from(&entry.completed_at), reached_from(&entry.started_at));
        add(&mut scope_delta, created, days);
        add(&mut completed_delta, created.max(completed), days);
        add(&mut started_delta, created.max(started), completed);
        let by_state = match entry.state_kind {
            Some("completed") => Some(&mut completed_delta),
            Some("started") => Some(&mut started_delta),
            _ => None,
        };
        if let Some(delta) = by_state {
            add(delta, created, completed.min(started));
        }
    }

    let mut points = Vec::new();
    let (mut scope, mut started, mut completed) = (0_i64, 0_i64, 0_i64);
    for index in 0..days {
        scope += scope_delta[index];
        started += started_delta[index];
        completed += completed_delta[index];
        let day = first_day + index as i64;
        let cursor = (day * DAY_SECONDS + DAY_SECONDS - 1) * MICROS + (MICROS - 1);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        format!("{}Z", text.replace(' ', "T")).parse().unwrap()
    }

    #[test]
    fn a_cycle_of_thousands_of_years_has_at_most_one_year_of_points() {
        let entries: Vec<Entry<'_>> = (0..200)
            .map(|day| Entry {
                created_at: Some(Timestamp::from_second(day * 86_400 * 3).unwrap()),
                started_at: None,
                completed_at: None,
                state_kind: Some("started"),
            })
            .collect();
        let started = std::time::Instant::now();
        let value = series(
            &entries,
            at("0001-01-02 00:00:00"),
            at("9999-12-30 00:00:00"),
            at("2026-03-04 12:00:00"),
        );
        assert!(
            started.elapsed().as_secs() < 2,
            "unbounded work: {:?}",
            started.elapsed()
        );
        let points = value["points"].as_array().unwrap();
        assert_eq!(points.len(), MAX_POINTS);
        assert_eq!(value["ideal"].as_array().unwrap().len(), MAX_POINTS);
        assert_eq!(points[0]["date"], "0001-01-02", "the first days are kept");
    }

    /// PHP's loop, as written, for comparison.
    fn brute(entries: &[Entry<'_>], starts_at: Timestamp, ends_at: Timestamp, now: Timestamp) -> Value {
        let first = starts_at.as_second().div_euclid(DAY_SECONDS);
        let last = ends_at.as_second().div_euclid(DAY_SECONDS);
        let up_to = now.as_microsecond().min(ends_at.as_microsecond());
        let mut points = Vec::new();
        for day in first..=last {
            let cursor = (day * DAY_SECONDS + DAY_SECONDS - 1) * MICROS + (MICROS - 1);
            let (mut scope, mut started, mut completed) = (0, 0, 0);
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
            points.push(json!({
                "date": date_of(day), "scope": scope, "started": started, "completed": completed,
                "projected": cursor > up_to,
            }));
        }
        Value::Array(points)
    }

    #[test]
    fn the_counting_by_days_equals_the_loop_over_entries() {
        let day = |n: i64, secs: i64| Some(Timestamp::from_second(1_772_000_000 + n * 86_400 + secs).unwrap());
        let kinds = [None, Some("started"), Some("completed"), Some("backlog")];
        let mut entries = Vec::new();
        for i in 0..60_i64 {
            entries.push(Entry {
                created_at: if i % 11 == 0 {
                    None
                } else {
                    day(i % 17 - 3, i * 977 % 86_400)
                },
                started_at: if i % 3 == 0 {
                    day(i % 13 - 2, i * 31 % 86_400)
                } else {
                    None
                },
                completed_at: if i % 4 == 0 {
                    day(i % 19 - 5, i * 53 % 86_400)
                } else {
                    None
                },
                state_kind: kinds[usize::try_from(i).unwrap() % 4],
            });
        }
        let (from, to, now) = (
            at("2026-02-23 00:00:00"),
            at("2026-03-16 00:00:00"),
            at("2026-03-04 12:00:00"),
        );
        assert_eq!(
            series(&entries, from, to, now)["points"],
            brute(&entries, from, to, now)
        );
    }
}
