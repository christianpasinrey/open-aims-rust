//! The review loop. Handing work in puts the issue in review and takes it out of its queue; a person
//! approves it, which completes the issue, or returns it with what to change.

use laravel::db::{self, Json};
use laravel::event::Event;
use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use super::criteria;
use super::evidence;
use super::models::{APPROVED, Delivery, Evidence, IssueCriterion, RETURNED, SUBMITTED, SUPERSEDED};
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::models::php_date::iso8601;
use crate::modules::agents::who_answers;
use crate::modules::issues::comments;
use crate::modules::issues::identifier::{IssueCall, gone_since_read};
use crate::modules::issues::models::{Issue, IssueResource};
use crate::modules::issues::resources::{TRY, save_link};
use crate::modules::issues::states::move_to;
use crate::modules::media::forms::LinkForm;
use crate::modules::teams::models::WorkflowState;
use crate::modules::workspaces::members::member_users;

const LONGEST_NOTE: usize = 4000;

/// A person sent the work of `issue` back.
#[derive(Clone, Debug, Event)]
pub struct DeliveryReturned {
    pub issue: Issue,
    pub by: u64,
    pub feedback: String,
}

/// What an agent says of one criterion, named by its id or by its exact text.
#[derive(Default)]
pub struct Claim {
    pub criterion_id: Option<u64>,
    pub criterion: Option<String>,
    pub met: Option<bool>,
    pub note: Option<String>,
}

pub struct Submission {
    pub summary: String,
    pub preview_url: Option<String>,
    pub evidence: Vec<Claim>,
    pub share_with_client: bool,
}

#[derive(Fill)]
#[fills(Delivery)]
struct NewDelivery {
    issue_id: u64,
    submitted_by_user_id: Option<u64>,
    summary: String,
    preview_url: Option<String>,
    evidence: Option<Json<Vec<Evidence>>>,
    status: String,
    shared_with_client: bool,
}

#[derive(Fill)]
#[fills(Delivery)]
struct Superseded {
    status: String,
    decided_by_user_id: Sometimes<Option<u64>>,
    decided_at: Sometimes<Option<Timestamp>>,
}

#[derive(Fill)]
#[fills(Issue)]
struct Review {
    in_review_since: Option<Timestamp>,
    waiting_reply_since: Sometimes<Option<Timestamp>>,
}

/// Hands the work in, or answers why the evidence cannot be read.
pub async fn submit(
    ws: &CurrentWorkspace,
    issue: &Issue,
    submission: &Submission,
) -> laravel::Result<Result<Delivery, String>> {
    let evidence = match matched(&criteria::of(ws, issue).await?, &submission.evidence) {
        Ok(evidence) => evidence,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let delivery = db::transaction(async |_| {
        let issue = ws
            .lock(issue)
            .await
            .map_err(|error| gone_since_read(IssueCall::Row, error))?;
        supersede(ws, &issue, None).await?;
        let delivery = ws
            .create(NewDelivery {
                issue_id: issue.id,
                submitted_by_user_id: Some(ws.user_id()),
                summary: submission.summary.clone(),
                preview_url: submission.preview_url.clone(),
                evidence: Some(Json(evidence.clone())),
                status: SUBMITTED.to_owned(),
                shared_with_client: submission.share_with_client,
            })
            .await?;
        let review = Review {
            in_review_since: Some(laravel::now().timestamp()),
            waiting_reply_since: Sometimes::Present(None),
        };
        let issue = ws.update(&issue, review).await?;
        if let Some(url) = &submission.preview_url {
            keep_preview(ws, &issue, url).await?;
        }
        // A comment, so whoever reviews it finds it in the inbox and in Telegram.
        comments::internal(ws, issue.id, announcement(submission, &evidence)).await?;
        who_answers::subscribe(ws, &issue).await?;
        Ok(delivery)
    })
    .await?;
    Ok(Ok(delivery))
}

/// Each criterion once; what is said last of it stands.
fn matched(criteria: &[IssueCriterion], claims: &[Claim]) -> Result<Vec<Evidence>, String> {
    let mut evidence: Vec<Evidence> = Vec::new();
    for claim in claims {
        let named = |criterion: &&IssueCriterion| match (claim.criterion_id, &claim.criterion) {
            (Some(id), _) => criterion.id == id,
            (None, Some(text)) => criterion.text.to_lowercase() == text.trim().to_lowercase(),
            (None, None) => false,
        };
        let Some(criterion) = criteria.iter().find(named) else {
            return Err(laravel::lang::get!(
                "A piece of evidence matches no criterion of the issue. Criteria: :criteria",
                criteria = criteria::listed(criteria)
            ));
        };
        let said = Evidence {
            criterion_id: criterion.id,
            met: claim.met.unwrap_or(true),
            note: claim
                .note
                .as_deref()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(LONGEST_NOTE)
                .collect(),
        };
        match evidence.iter_mut().find(|other| other.criterion_id == criterion.id) {
            Some(other) => *other = said,
            None => evidence.push(said),
        }
    }
    Ok(evidence)
}

fn announcement(submission: &Submission, evidence: &[Evidence]) -> String {
    let mut parts = vec![laravel::lang::get!(
        "Handed in for review: :summary",
        summary = submission.summary
    )];
    if let Some(url) = &submission.preview_url {
        parts.push(laravel::lang::get!("Try it: :url", url = url));
    }
    if !evidence.is_empty() {
        parts.push(laravel::lang::get!(
            "Criteria met: :met of :total.",
            met = evidence.iter().filter(|said| said.met).count(),
            total = evidence.len()
        ));
    }
    parts.push(laravel::lang::get!("It is approved or returned in “To decide”."));
    parts.join("\n\n")
}

/// The preview stays among the issue's links, under the name and kind it already had there.
async fn keep_preview(ws: &CurrentWorkspace, issue: &Issue, url: &str) -> laravel::Result<()> {
    let links = ws
        .query::<IssueResource>()
        .filter(IssueResource::issue_id.eq(issue.id) & IssueResource::kind.eq("link"))
        .get()
        .await?;
    let known = links.into_iter().find(|link| link.url.as_deref() == Some(url));
    let (name, purpose) = known.map_or((None, None), |link| (Some(link.name), link.purpose));
    let form = LinkForm {
        name: name.unwrap_or_else(|| laravel::lang::get!("Try it")),
        url: url.to_owned(),
    };
    save_link(ws, issue, form, purpose.or_else(|| Some(TRY.to_owned()))).await?;
    Ok(())
}

/// Puts aside the deliveries of the issue still waiting; `by` when a person decided against them.
pub(super) async fn supersede(ws: &CurrentWorkspace, issue: &Issue, by: Option<u64>) -> laravel::Result<()> {
    let waiting = ws
        .query::<Delivery>()
        .filter(Delivery::issue_id.eq(issue.id) & Delivery::status.eq(SUBMITTED))
        .get()
        .await?;
    for delivery in &waiting {
        let superseded = Superseded {
            status: SUPERSEDED.to_owned(),
            decided_by_user_id: by.map_or(Sometimes::Missing, |by| Sometimes::Present(Some(by))),
            decided_at: by.map_or(Sometimes::Missing, |_| {
                Sometimes::Present(Some(laravel::now().timestamp()))
            }),
        };
        ws.update(delivery, superseded).await?;
    }
    Ok(())
}

#[derive(Fill)]
#[fills(Delivery)]
struct Decided {
    status: String,
    decided_by_user_id: Option<u64>,
    decided_at: Option<Timestamp>,
    feedback: Option<String>,
}

/// What a decision needs of the delivery it finds.
#[derive(Debug, thiserror::Error)]
#[error("the delivery is no longer waiting for review")]
pub struct NotPending;

impl NotPending {
    pub fn message() -> String {
        laravel::lang::get!("This delivery is no longer waiting for review.")
    }

    /// For the tools: told when it is this, a failure when it is anything else.
    pub fn or_failure(error: laravel::Error) -> ToolError {
        match error.downcast_ref::<Self>() {
            Some(_) => ToolError::Message(Self::message()),
            None => error.into(),
        }
    }
}

/// Approves it and completes its issue. [`NotPending`] when somebody decided first.
pub async fn approve(ws: &CurrentWorkspace, delivery: &Delivery, note: Option<String>) -> laravel::Result<()> {
    db::transaction(async |_| {
        let issue = decide(ws, delivery, APPROVED, note.clone()).await?;
        move_to(ws, &issue, "completed").await?;
        if let Some(note) = &note {
            let body = laravel::lang::get!("✅ Delivery approved. :note", note = note);
            comments::internal(ws, issue.id, body).await?;
        }
        Ok(())
    })
    .await
}

/// Sends it back with what to change. [`NotPending`] when somebody decided first.
pub async fn send_back(ws: &CurrentWorkspace, delivery: &Delivery, feedback: &str) -> laravel::Result<()> {
    let issue = db::transaction(async |_| {
        let issue = decide(ws, delivery, RETURNED, Some(feedback.to_owned())).await?;
        let body = laravel::lang::get!("↩️ Delivery returned: :feedback", feedback = feedback);
        comments::internal(ws, issue.id, body).await?;
        Ok(issue)
    })
    .await?;
    DeliveryReturned {
        issue,
        by: ws.user_id(),
        feedback: feedback.to_owned(),
    }
    .dispatch()
    .await
}

async fn decide(
    ws: &CurrentWorkspace,
    delivery: &Delivery,
    status: &str,
    feedback: Option<String>,
) -> laravel::Result<Issue> {
    let issue = ws
        .query::<Issue>()
        .filter(Issue::id.eq(delivery.issue_id))
        .first_or_fail()
        .await?;
    let issue = ws
        .lock(&issue)
        .await
        .map_err(|error| gone_since_read(IssueCall::Row, error))?;
    let delivery = ws.lock(delivery).await?;
    if delivery.status != SUBMITTED {
        return Err(NotPending.into());
    }
    let decided = Decided {
        status: status.to_owned(),
        decided_by_user_id: Some(ws.user_id()),
        decided_at: Some(laravel::now().timestamp()),
        feedback,
    };
    ws.update(&delivery, decided).await?;
    let out_of_review = Review {
        in_review_since: None,
        waiting_reply_since: Sometimes::Missing,
    };
    ws.update(&issue, out_of_review).await
}

/// The delivery of the issue that waits for a decision.
pub async fn waiting_for(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Option<Delivery>> {
    ws.query::<Delivery>()
        .filter(Delivery::issue_id.eq(issue.id) & Delivery::status.eq(SUBMITTED))
        .order_by(Delivery::id.desc())
        .first()
        .await
}

/// Every delivery waiting in the workspace on an issue still open, oldest first, with its issue.
pub async fn pending(ws: &CurrentWorkspace) -> laravel::Result<Vec<(Delivery, Issue)>> {
    let deliveries = ws
        .query::<Delivery>()
        .filter(Delivery::status.eq(SUBMITTED))
        .order_by(Delivery::created_at)
        .order_by(Delivery::id)
        .get()
        .await?;
    let closed = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::kind.is_in(["completed", "canceled"]))
        .pluck(WorkflowState::id)
        .await?;
    let issues = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(deliveries.iter().map(|delivery| delivery.issue_id).collect::<Vec<_>>()))
        .filter(Issue::workflow_state_id.is_not_in(closed))
        .get()
        .await?;
    Ok(deliveries
        .into_iter()
        .filter_map(|delivery| {
            let issue = issues.iter().find(|issue| issue.id == delivery.issue_id)?.clone();
            Some((delivery, issue))
        })
        .collect())
}

/// The deliveries as the pages and the tools show them, in the order given.
pub async fn json<'a>(
    ws: &CurrentWorkspace,
    deliveries: impl IntoIterator<Item = &'a Delivery>,
) -> laravel::Result<Vec<Value>> {
    let deliveries: Vec<&Delivery> = deliveries.into_iter().collect();
    let criteria = criteria::of_all(ws, deliveries.iter().map(|delivery| delivery.issue_id).collect()).await?;
    let people: Vec<u64> = deliveries
        .iter()
        .flat_map(|delivery| [delivery.submitted_by_user_id, delivery.decided_by_user_id])
        .flatten()
        .collect();
    let people = member_users(ws, people).await?;
    let media = evidence::media_of(&ws.reads(), deliveries.iter().map(|delivery| delivery.id).collect()).await?;
    let person = |id: Option<u64>| id.and_then(|id| people.get(&id));

    Ok(deliveries
        .into_iter()
        .map(|delivery| {
            let criteria = criteria.get(&delivery.issue_id).map_or(&[][..], Vec::as_slice);
            let said = delivery.evidence.as_ref().map_or(&[][..], |said| said.0.as_slice());
            json!({
                "id": delivery.id,
                "status": delivery.status,
                "summary": delivery.summary,
                "preview_url": delivery.preview_url,
                "submitted_by": person(delivery.submitted_by_user_id).map(|user| json!({
                    "id": user.id, "name": user.name, "is_agent": user.is_agent,
                })),
                "submitted_at": delivery.created_at.as_ref().map(iso8601),
                "evidence": said.iter().map(|said| json!({
                    "criterion_id": said.criterion_id,
                    "met": said.met,
                    "note": said.note,
                    "criterion": criteria
                        .iter()
                        .find(|criterion| criterion.id == said.criterion_id)
                        .map_or_else(|| laravel::lang::get!("(deleted criterion)"), |criterion| criterion.text.clone()),
                })).collect::<Vec<_>>(),
                "decided_by": person(delivery.decided_by_user_id).map(|user| &user.name),
                "decided_at": delivery.decided_at.as_ref().map(iso8601),
                "feedback": delivery.feedback,
                "shared_with_client": delivery.shared_with_client,
                "client_verdict": delivery.client_verdict,
                "client_note": delivery.client_note,
                "media": media.get(&delivery.id).map_or(&[][..], Vec::as_slice),
            })
        })
        .collect())
}
