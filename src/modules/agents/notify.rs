//! Wakes an agent through its webhook: when an issue is given to it, when a person answers its
//! question and when a delivery of its work comes back.

use hmac::{Hmac, KeyInit, Mac};
use laravel::event::{Event, listener};
use laravel::http::client::{self, reqwest::redirect::Policy};
use laravel::model::{Created, Fill};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use serde_json::{Value, json};
use sha2::Sha256;

use super::models::AgentProfile;
use super::webhook_target;
use crate::core::workspace::{CurrentWorkspace, EventScope};
use crate::mail::layout::app_link;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::{Comment, Issue, IssueActivity};
use crate::modules::issues::notify::{error_kind, identifier};
use crate::modules::review::deliveries::DeliveryReturned;
use crate::modules::workspaces::models::WorkspaceMember;

const TIMEOUT_SECONDS: i64 = 8;
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);
/// What of an answer or a feedback travels; the agent reads the rest over MCP.
const EXCERPT: usize = 2000;

#[listener]
pub async fn wake_the_assignee(event: Event<Created<IssueActivity>>) {
    let activity = &event.model;
    if let Err(error) = assigned(activity).await {
        warn("issue activity", activity.id, &error);
    }
}

#[listener]
pub async fn hand_back_the_answer(event: Event<Created<Comment>>) {
    let comment = &event.model;
    if let Err(error) = answered(comment).await {
        warn("comment", comment.id, &error);
    }
}

#[listener]
pub async fn tell_of_the_return(event: Event<DeliveryReturned>) {
    let issue = &event.issue;
    if let Err(error) = returned(issue, event.by, &event.feedback).await {
        warn("returned delivery", issue.id, &error);
    }
}

fn warn(what: &'static str, id: u64, error: &laravel::Error) {
    tracing::warn!(event = what, id, error_kind = error_kind(error), "agent not told");
}

async fn assigned(activity: &IssueActivity) -> laravel::Result<()> {
    if !matches!(activity.kind.as_str(), "assigned" | "created") {
        return Ok(());
    }
    let Some(scope) = EventScope::for_row(activity).await? else {
        return Ok(());
    };
    let Some(issue) = issue_of(&scope, activity.issue_id).await? else {
        return Ok(());
    };
    let assignee = if activity.kind == "created" {
        issue.assignee_user_id
    } else {
        activity
            .payload
            .as_ref()
            .and_then(|payload| payload["user_id"].as_u64())
    };
    // Taking work itself, it knows already.
    if assignee.is_none() || assignee == activity.actor_user_id {
        return Ok(());
    }
    wake(
        &scope,
        assignee,
        "issue.assigned",
        &issue,
        activity.actor_user_id,
        json!({}),
    )
    .await
}

#[derive(Fill)]
#[fills(Issue)]
struct Waiting {
    waiting_reply_since: Option<Timestamp>,
}

/// Any comment of a person of the team on an issue whose agent waits is the answer it waits for.
async fn answered(comment: &Comment) -> laravel::Result<()> {
    if comment.is_question {
        return Ok(());
    }
    let Some(scope) = EventScope::for_row(comment).await? else {
        return Ok(());
    };
    let Some(issue) = issue_of(&scope, comment.issue_id)
        .await?
        .filter(|issue| issue.waiting_reply_since.is_some())
    else {
        return Ok(());
    };
    let on_the_team = scope
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(comment.user_id))
        .filter(WorkspaceMember::role.ne("guest"))
        .exists()
        .await?;
    let author = User::find(comment.user_id).await?;
    if !on_the_team || author.is_none_or(|author| author.is_agent) {
        return Ok(());
    }
    let answer = json!({ "answer": excerpt(&comment.body) });
    wake(
        &scope,
        issue.assignee_user_id,
        "question.answered",
        &issue,
        Some(comment.user_id),
        answer,
    )
    .await?;
    let answered = Waiting {
        waiting_reply_since: None,
    };
    CurrentWorkspace::for_system(scope).update(&issue, answered).await?;
    Ok(())
}

async fn returned(issue: &Issue, by: u64, feedback: &str) -> laravel::Result<()> {
    let Some(scope) = EventScope::for_row(issue).await? else {
        return Ok(());
    };
    let feedback = json!({ "feedback": excerpt(feedback) });
    wake(
        &scope,
        issue.assignee_user_id,
        "delivery.returned",
        issue,
        Some(by),
        feedback,
    )
    .await
}

async fn issue_of(scope: &EventScope, id: u64) -> laravel::Result<Option<Issue>> {
    scope.query::<Issue>().filter(Issue::id.eq(id)).first().await
}

fn excerpt(text: &str) -> String {
    text.chars().take(EXCERPT).collect()
}

/// Queues the webhook when `assignee` is an agent that has one.
async fn wake(
    scope: &EventScope,
    assignee: Option<u64>,
    event: &str,
    issue: &Issue,
    by: Option<u64>,
    more: Value,
) -> laravel::Result<()> {
    let Some(assignee) = assignee else {
        return Ok(());
    };
    let profile = scope
        .query::<AgentProfile>()
        .filter(AgentProfile::user_id.eq(assignee))
        .first()
        .await?;
    let Some(profile) = profile.filter(|profile| profile.webhook_url.is_some()) else {
        return Ok(());
    };
    let by = match by {
        Some(id) => User::find(id).await?,
        None => None,
    };
    let name = identifier(scope, issue).await?;
    let mut payload = json!({
        "issue": {
            "identifier": name,
            "title": issue.title,
            "url": app_link(&format!("/issues/{name}")),
        },
        "by": by.map(|by| json!({ "id": by.id, "name": by.name, "is_agent": by.is_agent })),
        "next_step": laravel::lang::get!("Call issues-next over MCP to get the task with its instructions."),
    });
    if let (Some(payload), Value::Object(more)) = (payload.as_object_mut(), more) {
        payload.extend(more);
    }
    DeliverAgentWebhook {
        profile_id: profile.id,
        event: event.to_owned(),
        payload,
    }
    .dispatch()
    .await?;
    Ok(())
}

/// One event to an agent's webhook, signed as Stripe does:
/// `X-AIMS-Signature: t=<unix>,v1=<hex hmac-sha256 of "<t>.<body>">`. It carries no token.
#[derive(Queueable)]
pub struct DeliverAgentWebhook {
    pub profile_id: u64,
    pub event: String,
    pub payload: Value,
}

#[job(tries = 4, backoff = [10.seconds(), 1.minutes(), 5.minutes()])]
impl DeliverAgentWebhook {
    async fn handle(self) -> laravel::Result<()> {
        let Some(scope) = EventScope::for_key::<AgentProfile>(self.profile_id).await? else {
            return Ok(());
        };
        let profile = scope
            .query::<AgentProfile>()
            .filter(AgentProfile::id.eq(self.profile_id))
            .first()
            .await?;
        let Some((agent_id, url, secret)) =
            profile.and_then(|profile| Some((profile.user_id, profile.webhook_url?, profile.webhook_secret?)))
        else {
            return Ok(());
        };
        let Some(agent) = User::find(agent_id).await?.filter(|agent| agent.disabled_at.is_none()) else {
            return Ok(());
        };
        // Checked again: the name may point elsewhere by now.
        let target = match webhook_target::check(&url).await {
            Ok(target) => target,
            Err(problem) => {
                tracing::warn!(agent_id, ?problem, "agent webhook refused");
                return Ok(());
            }
        };

        let now = laravel::now().timestamp();
        let mut body = json!({
            "event": self.event,
            "agent": { "id": agent.id, "name": agent.name },
            "sent_at": iso8601(&now),
        });
        if let (Some(body), Value::Object(payload)) = (body.as_object_mut(), self.payload) {
            body.extend(payload);
        }
        let body = body.to_string();
        let signature = sign(&secret, now.as_second(), &body)?;
        let (host, addresses) = (target.host, target.addresses);
        client::post(target.url.as_str())
            .header("User-Agent", "AIMS-Webhooks/1")
            .header("X-AIMS-Event", &self.event)
            .header("X-AIMS-Delivery", laravel::str::uuid().to_string())
            .header("X-AIMS-Signature", signature)
            .body(body, "application/json")
            .timeout(TIMEOUT_SECONDS.seconds())
            .configure_transport(move |transport| {
                transport
                    .redirect(Policy::none())
                    .no_proxy()
                    .connect_timeout(CONNECT_TIMEOUT)
                    .resolve_to_addrs(&host, &addresses)
            })
            .await?
            .ensure_successful()?;
        Ok(())
    }
}

fn sign(secret: &str, at: i64, body: &str) -> laravel::Result<String> {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|error| laravel::Error::msg(error.to_string()))?;
    mac.update(format!("{at}.{body}").as_bytes());
    Ok(format!("t={at},v1={}", hex::encode(mac.finalize().into_bytes())))
}

#[cfg(test)]
mod tests {
    use super::sign;

    #[test]
    fn a_body_is_signed_with_its_time() {
        assert_eq!(
            sign("whsec_x", 1_700_000_000, "{}").unwrap(),
            "t=1700000000,v1=be8cb8325f2202445260a855532f967e30ad2a9394ce28da66ee02880ddcb661"
        );
    }
}
