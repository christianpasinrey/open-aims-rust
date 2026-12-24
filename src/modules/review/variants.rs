//! Several versions of one thing, to decide with them working in front of you. Each variant is a
//! sub-issue of the intent (A, B, C…) with its criteria, handed in like any other. The decision
//! says which one won and why; the others are cancelled and what they handed in is kept.

use std::collections::HashMap;

use laravel::db;
use laravel::model::Fill;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use super::criteria;
use super::deliveries::{self, approve, supersede};
use super::models::{APPROVED, Decision, Delivery, RETURNED, SUBMITTED};
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::issues::activity;
use crate::modules::issues::identifier::{IssueCall, gone_since_read};
use crate::modules::issues::models::Issue;
use crate::modules::issues::states::{first_state, move_to};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::members::member_users;

pub const FEWEST: usize = 2;
pub const MOST: usize = 5;

#[derive(Fill)]
#[fills(Issue)]
struct NewVariant {
    team_id: u64,
    project_id: Option<u64>,
    parent_issue_id: Option<u64>,
    variant_label: Option<String>,
    number: u64,
    title: String,
    description: Option<String>,
    workflow_state_id: u64,
    priority: u8,
    appetite: Option<String>,
    assignee_user_id: Option<u64>,
    creator_user_id: u64,
    sort_order: u64,
}

/// Why an issue takes no more variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    IsVariant,
    NoLettersLeft,
}

impl Refusal {
    pub fn message(self) -> String {
        match self {
            Self::IsVariant => {
                laravel::lang::get!("A variant cannot have variants; create them on the issue it comes from.")
            }
            Self::NoLettersLeft => laravel::lang::get!("This issue already has too many variants."),
        }
    }
}

/// Creates `count` variants; `assignees` go one to each, in order.
pub async fn create(
    ws: &CurrentWorkspace,
    team: &Team,
    intent: &Issue,
    count: usize,
    assignees: &[Option<u64>],
    brief: Option<&str>,
) -> laravel::Result<Result<Vec<Issue>, Refusal>> {
    if intent.variant_label.is_some() {
        return Ok(Err(Refusal::IsVariant));
    }
    let count = count.clamp(FEWEST, MOST);
    let texts: Vec<String> = criteria::of(ws, intent)
        .await?
        .into_iter()
        .map(|criterion| criterion.text)
        .collect();
    let state = match first_state(ws, team.id, "unstarted").await? {
        Some(state) => state,
        None => {
            ws.query::<WorkflowState>()
                .filter(WorkflowState::team_id.eq(team.id))
                .order_by(WorkflowState::position)
                .first_or_fail()
                .await?
        }
    };
    db::transaction_with_attempts(3, async |_| {
        // Two calls at once would pick the same letters.
        let intent = ws
            .lock(intent)
            .await
            .map_err(|error| gone_since_read(IssueCall::Row, error))?;
        let taken = of(ws, &intent).await?;
        let letters: Vec<String> = ('A'..='Z')
            .map(String::from)
            .filter(|letter| !taken.iter().any(|issue| issue.variant_label.as_ref() == Some(letter)))
            .take(count)
            .collect();
        if letters.len() < count {
            return Ok(Err(Refusal::NoLettersLeft));
        }
        let mut made = Vec::new();
        for (index, letter) in letters.into_iter().enumerate() {
            let number = ws.increment(&*team, Team::issue_counter).await?;
            let variant = ws
                .create(NewVariant {
                    team_id: team.id,
                    project_id: intent.project_id,
                    parent_issue_id: Some(intent.id),
                    number,
                    title: title(&intent.title, &letter),
                    description: Some(description(team, &intent, &letter, brief)),
                    variant_label: Some(letter),
                    workflow_state_id: state.id,
                    priority: intent.priority,
                    appetite: intent.appetite.clone(),
                    assignee_user_id: assignees.get(index).copied().flatten(),
                    creator_user_id: ws.user_id(),
                    sort_order: index as u64,
                })
                .await?;
            criteria::replace(ws, &variant, &texts).await?;
            activity::created(ws, &variant, Some(ws.user_id())).await?;
            made.push(variant);
        }
        Ok(Ok(made))
    })
    .await
}

/// Within the 500 characters of the column.
fn title(intent: &str, letter: &str) -> String {
    let intent: String = intent.chars().take(480).collect();
    laravel::lang::get!(":title · variant :letter", title = intent, letter = letter)
}

fn description(team: &Team, intent: &Issue, letter: &str, brief: Option<&str>) -> String {
    let mut text = laravel::lang::get!(
        "Variant :letter of :identifier. Make your own version, different from the others; one will be chosen by seeing them work.",
        letter = letter,
        identifier = format!("{}-{}", team.key, intent.number)
    );
    if let Some(brief) = brief.map(str::trim).filter(|brief| !brief.is_empty()) {
        text.push_str("\n\n");
        text.push_str(brief);
    }
    if let Some(original) = &intent.description {
        text.push_str("\n\n---\n\n");
        text.push_str(original);
    }
    text
}

/// The variants of the intent, by letter.
pub async fn of(ws: &CurrentWorkspace, intent: &Issue) -> laravel::Result<Vec<Issue>> {
    ws.query::<Issue>()
        .filter(Issue::parent_issue_id.eq(intent.id) & Issue::variant_label.is_not_null())
        .order_by(Issue::variant_label)
        .get()
        .await
}

#[derive(Fill)]
#[fills(Decision)]
struct NewDecision {
    issue_id: u64,
    chosen_issue_id: Option<u64>,
    chosen_delivery_id: Option<u64>,
    rationale: String,
    decided_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Issue)]
struct OutOfReview {
    in_review_since: Option<Timestamp>,
}

/// `winner`, one of [`of`] the intent, wins; the others are cancelled and the intent is done.
pub async fn decide(ws: &CurrentWorkspace, intent: &Issue, winner: &Issue, rationale: &str) -> laravel::Result<()> {
    db::transaction(async |_| {
        ws.lock(intent)
            .await
            .map_err(|error| gone_since_read(IssueCall::Row, error))?;
        let delivery = ws
            .query::<Delivery>()
            .filter(Delivery::issue_id.eq(winner.id) & Delivery::status.is_in([SUBMITTED, APPROVED]))
            .order_by(Delivery::id.desc())
            .first()
            .await?;
        match &delivery {
            Some(delivery) if delivery.status == SUBMITTED => {
                let note = laravel::lang::get!("Chosen as the winning variant: :why", why = rationale);
                approve(ws, delivery, Some(note)).await?;
            }
            _ => move_to(ws, winner, "completed").await?,
        }
        for loser in of(ws, intent).await?.iter().filter(|issue| issue.id != winner.id) {
            supersede(ws, loser, Some(ws.user_id())).await?;
            let out = OutOfReview { in_review_since: None };
            let loser = ws.update(loser, out).await?;
            move_to(ws, &loser, "canceled").await?;
        }
        ws.create(NewDecision {
            issue_id: intent.id,
            chosen_issue_id: Some(winner.id),
            chosen_delivery_id: delivery.map(|delivery| delivery.id),
            rationale: rationale.to_owned(),
            decided_by_user_id: Some(ws.user_id()),
        })
        .await?;
        move_to(ws, intent, "completed").await
    })
    .await
}

/// The variants side by side, with what each handed in last and the decision; `None` without any.
pub async fn comparison(ws: &CurrentWorkspace, intent: &Issue) -> laravel::Result<Option<Value>> {
    let variants = of(ws, intent).await?;
    if variants.is_empty() {
        return Ok(None);
    }
    let ids: Vec<u64> = variants.iter().map(|variant| variant.id).collect();
    let mut latest: HashMap<u64, Delivery> = HashMap::new();
    for delivery in ws
        .query::<Delivery>()
        .filter(Delivery::issue_id.is_in(ids) & Delivery::status.ne(RETURNED))
        .order_by(Delivery::id)
        .get()
        .await?
    {
        latest.insert(delivery.issue_id, delivery);
    }
    let shown: HashMap<u64, Value> = latest
        .keys()
        .copied()
        .zip(deliveries::json(ws, latest.values()).await?)
        .collect();
    let decision = ws
        .query::<Decision>()
        .filter(Decision::issue_id.eq(intent.id))
        .order_by(Decision::id.desc())
        .first()
        .await?;
    let people = member_users(
        ws,
        variants
            .iter()
            .filter_map(|variant| variant.assignee_user_id)
            .chain(decision.as_ref().and_then(|decision| decision.decided_by_user_id)),
    )
    .await?;
    let person = |id: Option<u64>| id.and_then(|id| people.get(&id));
    let states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(intent.team_id))
        .get()
        .await?;
    let team = ws
        .query::<Team>()
        .filter(Team::id.eq(intent.team_id))
        .first_or_fail()
        .await?;

    Ok(Some(json!({
        "decision": decision.map(|decision| json!({
            "chosen": variants
                .iter()
                .find(|variant| Some(variant.id) == decision.chosen_issue_id)
                .and_then(|variant| variant.variant_label.as_ref()),
            "rationale": decision.rationale,
            "by": person(decision.decided_by_user_id).map(|user| &user.name),
            "at": decision.created_at.as_ref().map(iso8601),
        })),
        "variants": variants.iter().map(|variant| json!({
            "label": variant.variant_label,
            "identifier": format!("{}-{}", team.key, variant.number),
            "state": states
                .iter()
                .find(|state| state.id == variant.workflow_state_id)
                .map(|state| json!({ "name": state.name, "type": state.kind, "color": state.color })),
            "assignee": person(variant.assignee_user_id)
                .map(|user| json!({ "name": user.name, "is_agent": user.is_agent })),
            "delivery": shown.get(&variant.id),
        })).collect::<Vec<_>>(),
    })))
}
