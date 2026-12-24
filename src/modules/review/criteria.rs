use std::collections::HashMap;
use std::sync::LazyLock;

use laravel::db;
use laravel::model::Fill;
use regex::Regex;
use serde_json::{Value, json};

use super::models::IssueCriterion;
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::identifier::{IssueCall, gone_since_read};
use crate::modules::issues::models::Issue;

pub const MOST: usize = 30;

/// What a person types in front of a line of a list.
static BULLET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:[-*•]|\d+[.)]|\[[ x]\])\s*").expect("a valid pattern"));

#[derive(Fill)]
#[fills(IssueCriterion)]
struct NewCriterion {
    issue_id: u64,
    position: u16,
    text: String,
}

#[derive(Fill)]
#[fills(IssueCriterion)]
struct Moved {
    position: u16,
}

/// Replaces the issue's criteria. A line that stays keeps its id: deliveries refer to it.
pub async fn replace(ws: &CurrentWorkspace, issue: &Issue, lines: &[String]) -> laravel::Result<Vec<IssueCriterion>> {
    let mut wanted: Vec<String> = Vec::new();
    for line in lines {
        let text = BULLET.replace(line, "").trim().to_owned();
        if !text.is_empty() && !wanted.contains(&text) && wanted.len() < MOST {
            wanted.push(text);
        }
    }
    db::transaction(async |_| {
        ws.lock(issue)
            .await
            .map_err(|error| gone_since_read(IssueCall::Row, error))?;
        let mut had = of(ws, issue).await?;
        let mut now = Vec::new();
        for (position, text) in (0..).zip(&wanted) {
            let row = match had.iter().position(|row| row.text == *text) {
                Some(index) => {
                    let row = had.swap_remove(index);
                    ws.update(&row, Moved { position }).await?
                }
                None => {
                    ws.create(NewCriterion {
                        issue_id: issue.id,
                        position,
                        text: text.clone(),
                    })
                    .await?
                }
            };
            now.push(row);
        }
        for gone in &had {
            ws.force_delete(gone).await?;
        }
        Ok(now)
    })
    .await
}

pub async fn of(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<IssueCriterion>> {
    Ok(of_all(ws, vec![issue.id]).await?.remove(&issue.id).unwrap_or_default())
}

/// The criteria of several issues, each list in order.
pub async fn of_all(ws: &CurrentWorkspace, issue_ids: Vec<u64>) -> laravel::Result<HashMap<u64, Vec<IssueCriterion>>> {
    let rows = ws
        .query::<IssueCriterion>()
        .filter(IssueCriterion::issue_id.is_in(issue_ids))
        .order_by(IssueCriterion::position)
        .order_by(IssueCriterion::id)
        .get()
        .await?;
    let mut by_issue: HashMap<u64, Vec<IssueCriterion>> = HashMap::new();
    for row in rows {
        by_issue.entry(row.issue_id).or_default().push(row);
    }
    Ok(by_issue)
}

pub fn json(criteria: &[IssueCriterion]) -> Value {
    criteria
        .iter()
        .map(|criterion| json!({ "id": criterion.id, "text": criterion.text }))
        .collect()
}

/// `#4 It opens; #5 It closes`, for the errors that name them.
pub fn listed(criteria: &[IssueCriterion]) -> String {
    criteria
        .iter()
        .map(|criterion| format!("#{} {}", criterion.id, criterion.text))
        .collect::<Vec<_>>()
        .join("; ")
}
