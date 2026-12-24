//! The work each teammate has, in the order they take it. `issues-next`, `agents-list` and the
//! page read it here, so they agree on what is queued, in progress and waiting.

use std::collections::{HashMap, HashSet};

use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::identifier::IssueNotFound;
use crate::modules::issues::mcp::issues_start::{STARTABLE, Start, write_start};
use crate::modules::issues::models::{Issue, IssueRelation};
use crate::modules::issues::states::first_state;
use crate::modules::offers::gate;
use crate::modules::teams::models::{Team, WorkflowState};

const CLOSED: [&str; 2] = ["completed", "canceled"];

/// How far down the queue `claim_next` looks for something ready.
const CANDIDATES: usize = 25;

#[derive(Default)]
pub struct Lane {
    pub working: Vec<Issue>,
    /// A question of theirs waits for an answer.
    pub waiting: Vec<Issue>,
    pub in_review: Vec<Issue>,
    pub queued: Vec<Issue>,
}

pub struct Queues {
    lanes: HashMap<u64, Lane>,
    states: HashMap<u64, WorkflowState>,
    team_keys: HashMap<u64, String>,
    none: Lane,
}

pub struct Claim {
    pub issue: Option<Issue>,
    /// What was ahead in the queue and is not ready, with why.
    pub skipped: Vec<String>,
}

impl Queues {
    pub async fn load(ws: &CurrentWorkspace, user_ids: Vec<u64>) -> laravel::Result<Self> {
        let states: HashMap<u64, WorkflowState> = ws
            .query::<WorkflowState>()
            .get()
            .await?
            .into_iter()
            .map(|state| (state.id, state))
            .collect();
        let team_keys = ws
            .query::<Team>()
            .get()
            .await?
            .into_iter()
            .map(|team| (team.id, team.key))
            .collect();
        let open: Vec<u64> = states
            .values()
            .filter(|state| !CLOSED.contains(&state.kind.as_str()))
            .map(|state| state.id)
            .collect();
        let issues = ws
            .query::<Issue>()
            .filter(Issue::assignee_user_id.is_in(user_ids) & Issue::archived_at.is_null())
            .filter(Issue::workflow_state_id.is_in(open))
            .get()
            .await?;
        // What is being tried as variants is worked on through them.
        let intents: HashSet<u64> = ws
            .query::<Issue>()
            .filter(Issue::parent_issue_id.is_in(issues.iter().map(|issue| issue.id).collect::<Vec<_>>()))
            .filter(Issue::variant_label.is_not_null())
            .pluck(Issue::parent_issue_id)
            .await?
            .into_iter()
            .flatten()
            .collect();

        let mut lanes: HashMap<u64, Lane> = HashMap::new();
        for issue in issues {
            let Some(user_id) = issue.assignee_user_id else {
                continue;
            };
            let lane = lanes.entry(user_id).or_default();
            let kind = states
                .get(&issue.workflow_state_id)
                .map_or("", |state| state.kind.as_str());
            if issue.in_review_since.is_some() {
                lane.in_review.push(issue);
            } else if issue.waiting_reply_since.is_some() {
                lane.waiting.push(issue);
            } else if kind == "started" {
                lane.working.push(issue);
            } else if !intents.contains(&issue.id) {
                lane.queued.push(issue);
            }
        }
        for lane in lanes.values_mut() {
            lane.working
                .sort_by_key(|issue| (urgency(issue), issue.started_at, issue.id));
            lane.waiting.sort_by_key(|issue| (issue.waiting_reply_since, issue.id));
            lane.in_review.sort_by_key(|issue| (issue.in_review_since, issue.id));
            lane.queued
                .sort_by_key(|issue| (urgency(issue), issue.sort_order, issue.id));
        }

        Ok(Self {
            lanes,
            states,
            team_keys,
            none: Lane::default(),
        })
    }

    pub fn lane(&self, user_id: u64) -> &Lane {
        self.lanes.get(&user_id).unwrap_or(&self.none)
    }

    pub fn identifier(&self, issue: &Issue) -> String {
        let key = self.team_keys.get(&issue.team_id).map_or("ISSUE", String::as_str);
        format!("{key}-{}", issue.number)
    }

    pub fn identifiers(&self, issues: &[Issue]) -> Vec<String> {
        issues.iter().map(|issue| self.identifier(issue)).collect()
    }

    pub fn state(&self, issue: &Issue) -> Option<&WorkflowState> {
        self.states.get(&issue.workflow_state_id)
    }

    /// `{name, type, color}` of its state.
    pub fn state_json(&self, issue: &Issue) -> Option<Value> {
        self.state(issue)
            .map(|state| json!({ "name": state.name, "type": state.kind, "color": state.color }))
    }

    /// Starts the first issue of the door's user that is ready. What another call takes first is
    /// passed over.
    pub async fn claim_next(&self, ws: &CurrentWorkspace) -> laravel::Result<Claim> {
        let user_id = ws.user_id();
        let mut skipped = Vec::new();
        for issue in self.lane(user_id).queued.iter().take(CANDIDATES) {
            let name = self.identifier(issue);
            let blockers = self.open_blockers(ws, issue).await?;
            if !blockers.is_empty() {
                skipped.push(laravel::lang::get!(
                    ":identifier (blocked by :blockers)",
                    identifier = name,
                    blockers = blockers.join(", ")
                ));
                continue;
            }
            let Some(started) = first_state(ws, issue.team_id, "started").await? else {
                skipped.push(laravel::lang::get!(
                    ":identifier (its team has no started state)",
                    identifier = name
                ));
                continue;
            };
            if let Some(reason) = gate::refusal(ws, issue, &Sometimes::Missing, Some(&started)).await? {
                skipped.push(format!("{name} ({reason})"));
                continue;
            }
            match write_start(ws, issue, Some(&started), &name, user_id).await {
                Ok(Start::Written { issue, changed: true }) => {
                    return Ok(Claim {
                        issue: Some(*issue),
                        skipped,
                    });
                }
                Ok(Start::Written { changed: false, .. } | Start::Archived) => {}
                Err(error) if error.downcast_ref::<IssueNotFound>().is_some() => {}
                Err(error) => return Err(error),
            }
        }
        Ok(Claim { issue: None, skipped })
    }

    async fn open_blockers(&self, ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<String>> {
        let sources = ws
            .query::<IssueRelation>()
            .filter(IssueRelation::target_issue_id.eq(issue.id) & IssueRelation::kind.eq("blocks"))
            .pluck(IssueRelation::source_issue_id)
            .await?;
        if sources.is_empty() {
            return Ok(Vec::new());
        }
        let blockers = ws
            .query::<Issue>()
            .filter(Issue::id.is_in(sources))
            .order_by(Issue::id)
            .get()
            .await?;
        Ok(blockers
            .iter()
            .filter(|blocker| {
                self.state(blocker)
                    .is_some_and(|state| !CLOSED.contains(&state.kind.as_str()))
            })
            .map(|blocker| self.identifier(blocker))
            .collect())
    }
}

/// Urgent first, and what has no priority last.
fn urgency(issue: &Issue) -> u8 {
    if issue.priority == 0 { u8::MAX } else { issue.priority }
}

pub fn is_startable(state: &WorkflowState) -> bool {
    STARTABLE.contains(&state.kind.as_str())
}

pub fn is_closed(state: &WorkflowState) -> bool {
    CLOSED.contains(&state.kind.as_str())
}
