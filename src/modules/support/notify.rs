//! Tells the team that a ticket came in, and whoever sent it that the team answered or solved it. Only
//! a signed identity is written to: an address typed in a public form may be anybody's.

use laravel::event::{Event, listener};
use laravel::mail;
use laravel::model::Created;

use super::mails::{TicketReceivedMail, TicketReplyMail};
use super::models::SupportTicket;
use crate::core::workspace::EventScope;
use crate::models::User;
use crate::modules::clients::notify::responsible;
use crate::modules::issues::models::{Comment, FOR_CLIENT, Issue, IssueActivity};
use crate::modules::issues::notify::{error_kind, identifier, send};
use crate::modules::projects::models::Project;

#[listener]
pub async fn mail_new_ticket(event: Event<Created<SupportTicket>>) {
    let ticket = &event.model;
    if let Err(error) = mail_the_team(ticket).await {
        tracing::warn!(
            ticket_id = ticket.id,
            error_kind = error_kind(&error),
            "support ticket mail not sent"
        );
    }
}

#[listener]
pub async fn mail_ticket_answer(event: Event<Created<Comment>>) {
    let comment = &event.model;
    if let Err(error) = mail_answer(comment).await {
        tracing::warn!(
            comment_id = comment.id,
            error_kind = error_kind(&error),
            "support answer mail not sent"
        );
    }
}

#[listener]
pub async fn mail_ticket_solved(event: Event<Created<IssueActivity>>) {
    let activity = &event.model;
    if let Err(error) = mail_solved(activity).await {
        tracing::warn!(
            activity_id = activity.id,
            error_kind = error_kind(&error),
            "support solved mail not sent"
        );
    }
}

/// A ticket with its issue and project.
pub struct Received {
    pub issue: Issue,
    pub identifier: String,
    pub project: Project,
}

pub async fn received(scope: &EventScope, ticket: &SupportTicket) -> laravel::Result<Option<Received>> {
    let Some(issue) = scope
        .query::<Issue>()
        .filter(Issue::id.eq(ticket.issue_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let Some(project_id) = issue.project_id else {
        return Ok(None);
    };
    let Some(project) = scope
        .query::<Project>()
        .filter(Project::id.eq(project_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    Ok(Some(Received {
        identifier: identifier(scope, &issue).await?,
        issue,
        project,
    }))
}

async fn mail_the_team(ticket: &SupportTicket) -> laravel::Result<()> {
    let Some(scope) = EventScope::for_row(ticket).await? else {
        return Ok(());
    };
    let Some(received) = received(&scope, ticket).await? else {
        return Ok(());
    };
    let mail = TicketReceivedMail {
        identifier: received.identifier,
        title: received.issue.title,
        project_name: received.project.name,
    };
    for recipient in responsible(&scope, [received.project.lead_user_id, None]).await? {
        send(&recipient, mail.clone()).await?;
    }
    Ok(())
}

async fn mail_answer(comment: &Comment) -> laravel::Result<()> {
    if comment.visibility != FOR_CLIENT {
        return Ok(());
    }
    let Some(scope) = EventScope::for_row(comment).await? else {
        return Ok(());
    };
    let Some(ticket) = verified_ticket(&scope, comment.issue_id).await? else {
        return Ok(());
    };
    let by_a_contact = User::find(comment.user_id)
        .await?
        .is_none_or(|author| author.client_id.is_some());
    if by_a_contact {
        return Ok(());
    }
    mail_reporter(&scope, &ticket, Some(comment.body.clone())).await
}

async fn mail_solved(activity: &IssueActivity) -> laravel::Result<()> {
    let completed = activity.kind == "status_changed"
        && activity
            .payload
            .as_ref()
            .is_some_and(|payload| payload["to"]["type"] == "completed" && payload["from"]["type"] != "completed");
    if !completed {
        return Ok(());
    }
    let Some(scope) = EventScope::for_row(activity).await? else {
        return Ok(());
    };
    match verified_ticket(&scope, activity.issue_id).await? {
        Some(ticket) => mail_reporter(&scope, &ticket, None).await,
        None => Ok(()),
    }
}

async fn verified_ticket(scope: &EventScope, issue_id: u64) -> laravel::Result<Option<SupportTicket>> {
    scope
        .query::<SupportTicket>()
        .filter(SupportTicket::issue_id.eq(issue_id) & SupportTicket::verified.eq(true))
        .first()
        .await
}

async fn mail_reporter(scope: &EventScope, ticket: &SupportTicket, reply: Option<String>) -> laravel::Result<()> {
    let (Some(email), Some(received)) = (&ticket.reporter_email, received(scope, ticket).await?) else {
        return Ok(());
    };
    mail::to(email.as_str())
        .queue(TicketReplyMail {
            title: received.issue.title,
            project_name: received.project.name,
            reply,
        })
        .await?;
    Ok(())
}
