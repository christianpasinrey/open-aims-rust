//! What matters when building is cheap: how soon an intent becomes a decision, how often the work is
//! right the first time and what comes back after being done. No velocity and no points.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::deliveries::pending;
use super::models::{APPROVED, Delivery, RETURNED};
use crate::core::text::php_number;
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::{Issue, IssueActivity};

/// A median of fewer decisions says nothing.
const FEWEST_FOR_MEDIAN: usize = 3;

pub struct Metrics {
    days: i64,
    approved: usize,
    first_pass_rate: Option<f64>,
    avg_rounds: Option<f64>,
    median_hours: Option<f64>,
    reopened: usize,
    pending_review: usize,
}

impl Metrics {
    pub async fn of(ws: &CurrentWorkspace, days: i64) -> laravel::Result<Self> {
        let since = laravel::now().timestamp() - (days * 24).hours();
        let decided = ws
            .query::<Delivery>()
            .filter(Delivery::status.is_in([APPROVED, RETURNED]) & Delivery::decided_at.ge(since))
            .order_by(Delivery::decided_at)
            .order_by(Delivery::id)
            .get()
            .await?;
        let mut by_issue: BTreeMap<u64, Vec<Delivery>> = BTreeMap::new();
        for delivery in decided {
            by_issue.entry(delivery.issue_id).or_default().push(delivery);
        }
        by_issue.retain(|_, deliveries| deliveries.iter().any(|delivery| delivery.status == APPROVED));

        let created: HashMap<u64, _> = ws
            .query::<Issue>()
            .filter(Issue::id.is_in(by_issue.keys().copied().collect::<Vec<_>>()))
            .get()
            .await?
            .into_iter()
            .filter_map(|issue| Some((issue.id, issue.created_at?)))
            .collect();
        let mut hours: Vec<f64> = by_issue
            .iter()
            .filter_map(|(issue_id, deliveries)| {
                let approved = deliveries.iter().find(|delivery| delivery.status == APPROVED)?;
                let took = approved.decided_at?.duration_since(*created.get(issue_id)?);
                Some(took.as_secs_f64() / 3600.0)
            })
            .collect();
        hours.sort_by(f64::total_cmp);

        let reopened: HashSet<u64> = ws
            .query::<IssueActivity>()
            .filter(IssueActivity::kind.eq("status_changed") & IssueActivity::occurred_at.ge(since))
            .get()
            .await?
            .into_iter()
            .filter(|activity| {
                activity.payload.as_ref().is_some_and(|payload| {
                    payload["from"]["type"] == "completed"
                        && !matches!(payload["to"]["type"].as_str(), Some("completed" | "canceled"))
                })
            })
            .map(|activity| activity.issue_id)
            .collect();

        let approved = by_issue.len();
        let share = |count: usize| (approved > 0).then(|| count as f64 / approved as f64);
        let first_time = by_issue
            .values()
            .filter(|deliveries| deliveries[0].status == APPROVED)
            .count();
        let returns = by_issue
            .values()
            .flatten()
            .filter(|delivery| delivery.status == RETURNED)
            .count();
        Ok(Self {
            days,
            approved,
            first_pass_rate: share(first_time).map(|share| (share * 100.0).round()),
            avg_rounds: share(returns).map(|average| tenths(average + 1.0)),
            median_hours: (hours.len() >= FEWEST_FOR_MEDIAN).then(|| tenths(hours[hours.len() / 2])),
            reopened: reopened.len(),
            pending_review: pending(ws).await?.len(),
        })
    }

    pub fn json(&self) -> Value {
        json!({
            "days": self.days,
            "approved": self.approved,
            "first_pass_rate": self.first_pass_rate.map(php_number),
            "avg_rounds": self.avg_rounds.map(php_number),
            "median_hours_to_decision": self.median_hours.map(php_number),
            "reopened_after_done": self.reopened,
            "pending_review": self.pending_review,
        })
    }

    pub fn sentence(&self) -> String {
        let waiting = laravel::lang::get!("Waiting for review: :count.", count = self.pending_review);
        let (Some(first), Some(rounds)) = (self.first_pass_rate, self.avg_rounds) else {
            let nothing = laravel::lang::get!(
                "No delivery has been approved in the last :days days.",
                days = self.days
            );
            return format!("{nothing} {waiting}");
        };
        let mut parts = vec![laravel::lang::get!(
            "Last :days days: :approved deliveries approved, :first% the first time, :rounds rounds on average.",
            days = self.days,
            approved = self.approved,
            first = first,
            rounds = rounds
        )];
        if let Some(hours) = self.median_hours {
            parts.push(laravel::lang::get!(
                "Median of :hours h from the intent to the decision.",
                hours = hours
            ));
        }
        parts.push(laravel::lang::get!(
            "Reopened after being done: :count.",
            count = self.reopened
        ));
        parts.push(waiting);
        parts.join(" ")
    }
}

fn tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}
