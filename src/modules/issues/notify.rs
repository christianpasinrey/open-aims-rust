//! PHP's `IssueObserver` mails (inventory chains C1–C3), hung on the door's after-commit
//! `Created<IssueActivity>` (D90): the activity row carries the actor, every write path (web, MCP,
//! the webhook's auto-transition) writes it, and `Updated<Issue>` carries no actor.
//!
//! - `created` of an issue with an assignee, and `assigned`: `IssueAssignedMail` to the assignee,
//!   unless the actor is the assignee.
//! - `status_changed`: `IssueStatusChangedMail` to the creator, unless the creator is the actor. A
//!   NULL actor (an automatic transition) still mails the creator, with no `Cambiado por`.
//!
//! Recipients are users who are members of the activity's workspace now (D95); one without an
//! e-mail is skipped. The workspace comes from the row (`EventScope`, D105). A failure is logged by
//! the activity's id and kind only and never reaches the write, which has committed: a listener
//! error would fail the request after the fact and skip the listeners after this one.

use std::collections::HashMap;

use laravel::event::{Event, listener};
use laravel::mail;
use laravel::model::Created;

use crate::core::workspace::EventScope;
use crate::models::User;
use crate::modules::issues::mails::{IssueAssignedMail, IssueStatusChangedMail};
use crate::modules::issues::models::{Issue, IssueActivity};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::models::WorkspaceMember;

#[listener]
pub async fn mail_issue_activity(event: Event<Created<IssueActivity>>) {
    let activity = &event.model;
    if let Err(error) = mails_for(activity).await {
        tracing::warn!(
            activity_id = activity.id,
            kind = activity.kind.as_str(),
            error_kind = error_kind(&error),
            "issue activity mail not sent"
        );
    }
}

/// What failed, without the message (it may quote a title or an address).
pub(crate) fn error_kind(error: &laravel::Error) -> &'static str {
    if error.downcast_ref::<laravel::db::DatabaseError>().is_some() {
        "database"
    } else {
        "other"
    }
}

async fn mails_for(activity: &IssueActivity) -> laravel::Result<()> {
    let kind = activity.kind.as_str();
    if !matches!(kind, "created" | "assigned" | "status_changed") {
        return Ok(());
    }
    let Some(scope) = EventScope::for_row(activity).await? else {
        return Ok(());
    };
    let Some(issue) = scope
        .query::<Issue>()
        .filter(Issue::id.eq(activity.issue_id))
        .first()
        .await?
    else {
        return Ok(());
    };
    let actor = activity.actor_user_id;

    match kind {
        "status_changed" => {
            let creator = issue.creator_user_id;
            if actor == Some(creator) {
                return Ok(());
            }
            let users = members(&scope, [Some(creator), actor]).await?;
            let Some(recipient) = users.get(&creator) else {
                return Ok(());
            };
            let state_name = |side: &str| {
                activity
                    .payload
                    .as_ref()
                    .and_then(|payload| payload[side]["name"].as_str())
                    .map(str::to_owned)
            };
            let mail = IssueStatusChangedMail {
                identifier: identifier(&scope, &issue).await?,
                title: issue.title.clone(),
                from_state: state_name("from"),
                to_state: state_name("to"),
                actor_name: actor.and_then(|id| users.get(&id)).map(|user| user.name.clone()),
            };
            send(recipient, mail).await
        }
        _ => {
            let assignee = if kind == "created" {
                issue.assignee_user_id
            } else {
                activity
                    .payload
                    .as_ref()
                    .and_then(|payload| payload["user_id"].as_u64())
            };
            let Some(assignee) = assignee else {
                return Ok(());
            };
            if actor == Some(assignee) {
                return Ok(());
            }
            let users = members(&scope, [Some(assignee), actor]).await?;
            let Some(recipient) = users.get(&assignee) else {
                return Ok(());
            };
            let state_name = scope
                .query::<WorkflowState>()
                .filter(WorkflowState::id.eq(issue.workflow_state_id))
                .value(WorkflowState::name)
                .await?;
            let mail = IssueAssignedMail {
                identifier: identifier(&scope, &issue).await?,
                title: issue.title.clone(),
                actor_name: actor.and_then(|id| users.get(&id)).map(|user| user.name.clone()),
                state_name,
            };
            send(recipient, mail).await
        }
    }
}

/// PHP's `Issue::identifier()`: `KEY-N`, or `ISSUE-N` when the team cannot be read.
pub(crate) async fn identifier(scope: &EventScope, issue: &Issue) -> laravel::Result<String> {
    let key = scope
        .query::<Team>()
        .filter(Team::id.eq(issue.team_id))
        .value(Team::key)
        .await?;
    Ok(format!("{}-{}", key.as_deref().unwrap_or("ISSUE"), issue.number))
}

/// The users among `ids` who are members of the scope's workspace now, by id: one query for the
/// memberships, one for the users.
pub(crate) async fn members(scope: &EventScope, ids: [Option<u64>; 2]) -> laravel::Result<HashMap<u64, User>> {
    let ids: Vec<u64> = ids.into_iter().flatten().collect();
    let member_ids = scope
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.is_in(ids))
        .pluck(WorkspaceMember::user_id)
        .await?;
    if member_ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(User::query()
        .filter(User::id.is_in(member_ids))
        .get()
        .await?
        .into_iter()
        .map(|user| (user.id, user))
        .collect())
}

/// Queues `mail` to the recipient's bare address (PHP's `routeNotificationForMail`), unless they
/// have none.
pub(crate) async fn send(recipient: &User, mail: impl laravel::mail::Mailable + 'static) -> laravel::Result<()> {
    if recipient.email.trim().is_empty() {
        return Ok(());
    }
    mail::to(recipient.email.as_str()).queue(mail).await?;
    Ok(())
}
