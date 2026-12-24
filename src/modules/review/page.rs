//! `/decide`: everything that waits for a person's judgement, in one place, and how the reviews go.

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};

use super::metrics::Metrics;
use super::models::{Delivery, IssueQuestion};
use super::{criteria, deliveries, ideas, questions, variants};
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::changes::queries::{Touched, touched_by_each};
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::issues::resources::links_of;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::members::member_users;

const SHOWN: usize = 50;
const METRICS_DAYS: i64 = 30;

pub async fn index(ws: CurrentWorkspace) -> laravel::Result<Page> {
    let keys = team_keys(&ws).await?;
    let pending = deliveries::pending(&ws).await?;
    let (of_variants, alone): (Vec<_>, Vec<_>) = pending
        .into_iter()
        .partition(|(_, issue)| issue.variant_label.is_some());
    let ideas: Vec<Value> = {
        let mut waiting = ideas::shown(&ws, ideas::all(&ws, None).await?).await?;
        waiting.retain(ideas::Idea::is_pending);
        // The oldest first: they have waited longest.
        waiting
            .iter()
            .rev()
            .take(SHOWN)
            .map(|idea| idea.json(usize::MAX))
            .collect()
    };

    Ok(inertia::render(
        "decide/Index",
        props! {
            questions => questions_of(&ws, &keys).await?,
            ideas => ideas,
            reviews => reviews(&ws, &keys, &alone).await?,
            comparisons => comparisons(&ws, &keys, &of_variants).await?,
            metrics => Metrics::of(&ws, METRICS_DAYS).await?.json(),
            can_decide => ws.is_editor(),
        },
    ))
}

async fn team_keys(ws: &CurrentWorkspace) -> laravel::Result<HashMap<u64, String>> {
    Ok(ws
        .query::<Team>()
        .get()
        .await?
        .into_iter()
        .map(|team| (team.id, team.key))
        .collect())
}

fn identifier(keys: &HashMap<u64, String>, issue: &Issue) -> String {
    format!(
        "{}-{}",
        keys.get(&issue.team_id).map_or("ISSUE", String::as_str),
        issue.number
    )
}

/// The issues with something to answer, what waits longest first. One asked with a plain comment
/// has no questions of its own and shows that comment.
async fn questions_of(ws: &CurrentWorkspace, keys: &HashMap<u64, String>) -> laravel::Result<Vec<Value>> {
    let open = ws
        .query::<IssueQuestion>()
        .filter(IssueQuestion::answered_at.is_null())
        .order_by(IssueQuestion::issue_id)
        .order_by(IssueQuestion::position)
        .get()
        .await?;
    let mut issues = ws
        .query::<Issue>()
        .filter(
            Issue::waiting_reply_since.is_not_null()
                | Issue::id.is_in(open.iter().map(|question| question.issue_id).collect::<Vec<_>>()),
        )
        .get()
        .await?;
    issues.sort_by_key(|issue| (issue.waiting_reply_since.is_none(), issue.waiting_reply_since, issue.id));
    issues.truncate(SHOWN);

    let shown = questions::json(ws, &open).await?;
    let mut items: HashMap<u64, Vec<Value>> = HashMap::new();
    for (question, json) in open.iter().zip(shown) {
        items.entry(question.issue_id).or_default().push(json);
    }
    let alone: Vec<u64> = issues
        .iter()
        .map(|issue| issue.id)
        .filter(|id| !items.contains_key(id))
        .collect();
    let comments: HashMap<u64, Comment> = ws
        .query::<Comment>()
        .filter(Comment::issue_id.is_in(alone) & Comment::is_question.eq(true))
        .order_by(Comment::id)
        .get()
        .await?
        .into_iter()
        .map(|comment| (comment.issue_id, comment))
        .collect();
    let people: HashMap<u64, User> = member_users(
        ws,
        issues
            .iter()
            .filter_map(|issue| issue.assignee_user_id)
            .chain(comments.values().map(|comment| comment.user_id)),
    )
    .await?;

    Ok(issues
        .iter()
        .map(|issue| {
            let items = items.remove(&issue.id).unwrap_or_default();
            let comment = comments.get(&issue.id);
            let author = comment.map(|comment| comment.user_id).or(issue.assignee_user_id);
            let asked_by = match items.first() {
                Some(item) => item["asked_by"].clone(),
                None => json!(author.and_then(|id| people.get(&id)).map(|user| &user.name)),
            };
            json!({
                "identifier": identifier(keys, issue),
                "title": issue.title,
                "asked_by": asked_by,
                "question": comment.map(|comment| &comment.body),
                "items": items,
                "since": issue.waiting_reply_since.as_ref().map(iso8601),
            })
        })
        .collect())
}

async fn reviews(
    ws: &CurrentWorkspace,
    keys: &HashMap<u64, String>,
    pending: &[(Delivery, Issue)],
) -> laravel::Result<Vec<Value>> {
    let waiting: Vec<&Delivery> = pending.iter().map(|(delivery, _)| delivery).collect();
    let shown = deliveries::json(ws, waiting).await?;
    let issues: Vec<&Issue> = pending.iter().map(|(_, issue)| issue).collect();
    let touched = touched_by_each(ws, &issues).await?;
    let mut rows = Vec::new();
    for ((delivery, issue), mut row) in pending.iter().zip(shown) {
        // The card has a button of its own for the preview.
        let links = links_of(ws, issue)
            .await?
            .into_iter()
            .filter(|link| !link["kind"].is_null() && link["url"].as_str() != delivery.preview_url.as_deref());
        row["issue"] = json!({
            "identifier": identifier(keys, issue), "title": issue.title, "appetite": issue.appetite,
        });
        row["links"] = links.collect();
        row["changes"] = json!(touched.get(&issue.id).map(Touched::line));
        rows.push(row);
    }
    Ok(rows)
}

/// Variants are compared together, under the issue they come from.
async fn comparisons(
    ws: &CurrentWorkspace,
    keys: &HashMap<u64, String>,
    pending: &[(Delivery, Issue)],
) -> laravel::Result<Vec<Value>> {
    let intents = ws
        .query::<Issue>()
        .filter(
            Issue::id.is_in(
                pending
                    .iter()
                    .filter_map(|(_, issue)| issue.parent_issue_id)
                    .collect::<Vec<_>>(),
            ),
        )
        .order_by(Issue::id)
        .get()
        .await?;
    let mut rows = Vec::new();
    for intent in &intents {
        let Some(mut row) = variants::comparison(ws, intent).await? else {
            continue;
        };
        row["identifier"] = json!(identifier(keys, intent));
        row["title"] = json!(intent.title);
        row["criteria"] = criteria::json(&criteria::of(ws, intent).await?);
        rows.push(row);
    }
    Ok(rows)
}
