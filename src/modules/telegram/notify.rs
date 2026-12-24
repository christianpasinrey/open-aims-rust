//! The Telegram feed's delivery: PHP's three `*TelegramObserver`s, `TelegramBatcher`,
//! `FlushTelegramBatchJob` and `SendTelegramMessage`.
//!
//! - The listeners hang on the door's after-commit `Created<IssueActivity>`, `Created<Comment>` and
//!   `Created<ProjectActivity>`. PHP's observers run inside the caller's transaction, so a failure
//!   there fails the user's write; here the write has committed and a failure is logged by id and
//!   kind only.
//! - [`enqueue`] appends the message to the workspace's batch and queues [`FlushTelegramBatch`] for
//!   the batch's `flush_at`; the flush deletes the batch and queues one [`SendTelegramMessage`] per
//!   message.
//! - Without a bot token nothing here reads or writes anything.
//!
//! The workspace comes from the event's row or the batch's (`EventScope`, D105); the batch rows are
//! written through the door with no member behind it (`CurrentWorkspace::for_system`, D106). Both
//! roots lock the workspace row first and run again after a deadlock.

use laravel::db;
use laravel::event::{Event, listener};
use laravel::http::client;
use laravel::model::{Created, Fill};
use laravel::prelude::*;
use laravel::queue::{Attempt, Queueable, job};
use laravel::time::Timestamp;
use laravel::validation::Sometimes;

use super::batch_message::{self, Block};
use super::chat::chat_id;
use super::format::{self, IssueRef, ProjectRef};
use super::mentions;
use super::models::{TelegramBatch, TelegramPendingEvent};
use crate::actions::deadlocks::{outermost, retrying_conflicts, retrying_deadlocks};
use crate::config::services::Telegram;
use crate::core::workspace::{CurrentWorkspace, EventScope, WorkspaceViolation};
use crate::mail::layout::app_link;
use crate::models::User;
use crate::modules::issues::models::{Comment, Issue, IssueActivity};
use crate::modules::issues::notify::{error_kind, identifier};
use crate::modules::offers::models::{ACCEPTED, OfferPackage};
use crate::modules::offers::money::format_euros;
use crate::modules::offers::notify::{Decided, PackageDecided, decided};
use crate::modules::projects::models::{Project, ProjectActivity};
use crate::modules::support::models::SupportTicket;
use crate::modules::support::notify::received;
use crate::modules::workspaces::models::WorkspaceMember;

/// The most pending events one flush reads. A batch lives five minutes at most; past this many the
/// rest are deleted with the batch, unsent.
const EVENTS_PER_FLUSH: u64 = 500;

/// Telegram's answer must arrive within this many seconds (PHP's `timeout(15)`).
const SEND_TIMEOUT_SECONDS: i64 = 15;

/// The wait before a failed send is tried again (PHP's `backoff`).
const SEND_RETRY_SECONDS: i64 = 10;

/// The bot token, unless PHP's `empty()` would call it unset.
fn token() -> Option<String> {
    laravel::config()
        .section::<Telegram>()
        .token
        .clone()
        .filter(|token| !matches!(token.as_str(), "" | "0"))
}

#[listener]
pub async fn feed_issue_activity(event: Event<Created<IssueActivity>>) {
    let activity = &event.model;
    if let Err(error) = issue_activity_message(activity).await {
        warn("issue activity", activity.id, &error);
    }
}

#[listener]
pub async fn feed_comment(event: Event<Created<Comment>>) {
    let comment = &event.model;
    if let Err(error) = comment_message(comment).await {
        warn("comment", comment.id, &error);
    }
}

#[listener]
pub async fn feed_project_activity(event: Event<Created<ProjectActivity>>) {
    let activity = &event.model;
    if let Err(error) = project_activity_message(activity).await {
        warn("project activity", activity.id, &error);
    }
}

#[listener]
pub async fn feed_support_ticket(event: Event<Created<SupportTicket>>) {
    let ticket = &event.model;
    if let Err(error) = support_ticket_message(ticket).await {
        tracing::warn!(
            ticket_id = ticket.id,
            error_kind = error_kind(&error),
            "Telegram message of a support ticket not queued"
        );
    }
}

#[listener]
pub async fn feed_package_decision(event: Event<PackageDecided>) {
    let package = &event.package;
    if let Err(error) = package_decision_message(package).await {
        warn("package decision", package.id, &error);
    }
}

fn warn(what: &'static str, id: u64, error: &laravel::Error) {
    tracing::warn!(
        event = what,
        id,
        error_kind = error_kind(error),
        "telegram feed event not queued"
    );
}

/// The scope of `row`'s workspace and the chat its feed goes to, when there is a token and the
/// workspace turned the feed on with a chat of its own.
async fn feed_of<M>(row: &M) -> laravel::Result<Option<(EventScope, String)>>
where
    M: crate::core::workspace::WorkspaceOwned + laravel::model::Model<Key = u64>,
{
    let Some(token) = token() else {
        return Ok(None);
    };
    let Some(scope) = EventScope::for_row(row).await? else {
        return Ok(None);
    };
    let chat = chat_id(Some(&token), scope.workspace().settings.as_ref());
    Ok(chat.map(|chat| (scope, chat)))
}

async fn issue_activity_message(activity: &IssueActivity) -> laravel::Result<()> {
    let Some((scope, chat)) = feed_of(activity).await? else {
        return Ok(());
    };
    let Some(issue) = issue_of(&scope, activity.issue_id).await? else {
        return Ok(());
    };
    let key = identifier(&scope, &issue).await?;
    let actor = user_name(activity.actor_user_id).await?;
    let Some(html) = format::issue_activity(
        &activity.kind,
        activity.payload.as_ref(),
        IssueRef {
            identifier: &key,
            title: &issue.title,
            url: &app_link(&format!("/issues/{key}")),
        },
        actor.as_deref(),
    ) else {
        return Ok(());
    };
    let target = mentions::activity_target(&activity.kind, activity.payload.as_ref(), activity.actor_user_id);
    let mention = mention_of(&scope, target).await?;
    enqueue(scope, &chat, &html, mention.as_deref()).await
}

async fn comment_message(comment: &Comment) -> laravel::Result<()> {
    let Some((scope, chat)) = feed_of(comment).await? else {
        return Ok(());
    };
    let Some(issue) = issue_of(&scope, comment.issue_id).await? else {
        return Ok(());
    };
    let key = identifier(&scope, &issue).await?;
    let author = user_name(Some(comment.user_id)).await?;
    let html = format::comment(
        &comment.body,
        comment.parent_comment_id.is_some(),
        IssueRef {
            identifier: &key,
            title: &issue.title,
            url: &app_link(&format!("/issues/{key}")),
        },
        author.as_deref(),
    );
    let parent_author = match comment.parent_comment_id {
        Some(parent) => scope
            .query::<Comment>()
            .filter(Comment::id.eq(parent))
            .value(Comment::user_id)
            .await?
            .map(Some),
        None => None,
    };
    let target = mentions::comment_target(parent_author, Some(comment.user_id));
    let mention = mention_of(&scope, target).await?;
    enqueue(scope, &chat, &html, mention.as_deref()).await
}

async fn project_activity_message(activity: &ProjectActivity) -> laravel::Result<()> {
    let Some((scope, chat)) = feed_of(activity).await? else {
        return Ok(());
    };
    let Some(project) = scope
        .query::<Project>()
        .filter(Project::id.eq(activity.project_id))
        .first()
        .await?
    else {
        return Ok(());
    };
    let actor = user_name(activity.actor_user_id).await?;
    let Some(html) = format::project_activity(
        &activity.kind,
        activity.payload.as_ref(),
        ProjectRef {
            name: &project.name,
            url: &app_link(&format!("/projects/{}", project.slug)),
        },
        actor.as_deref(),
    ) else {
        return Ok(());
    };
    enqueue(scope, &chat, &html, None).await
}

async fn package_decision_message(package: &OfferPackage) -> laravel::Result<()> {
    let Some((scope, chat)) = feed_of(package).await? else {
        return Ok(());
    };
    let Some(Decided { offer, client_name }) = decided(&scope, package).await? else {
        return Ok(());
    };
    let html = format::package_decision(
        &client_name,
        package.status == ACCEPTED,
        &package.title,
        &format_euros(package.price_cents),
        &offer.number,
    );
    enqueue(scope, &chat, &html, None).await
}

async fn support_ticket_message(ticket: &SupportTicket) -> laravel::Result<()> {
    let Some((scope, chat)) = feed_of(ticket).await? else {
        return Ok(());
    };
    let Some(received) = received(&scope, ticket).await? else {
        return Ok(());
    };
    let html = format::support_ticket(&received.project.name, &received.identifier, &received.issue.title);
    enqueue(scope, &chat, &html, None).await
}

async fn issue_of(scope: &EventScope, id: u64) -> laravel::Result<Option<Issue>> {
    scope.query::<Issue>().filter(Issue::id.eq(id)).first().await
}

/// PHP's `$activity->actor?->name`: whoever acted, member still or not.
async fn user_name(id: Option<u64>) -> laravel::Result<Option<String>> {
    match id {
        Some(id) => User::query().filter(User::id.eq(id)).value(User::name).await,
        None => Ok(None),
    }
}

/// `@handle` of the user an event pings, if they are a member of the workspace now and have one.
async fn mention_of(scope: &EventScope, user_id: Option<u64>) -> laravel::Result<Option<String>> {
    let Some(user_id) = user_id else {
        return Ok(None);
    };
    let member = scope
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(user_id))
        .exists()
        .await?;
    if !member {
        return Ok(None);
    }
    let stored = User::query()
        .filter(User::id.eq(user_id))
        .value(User::telegram_username)
        .await?
        .flatten();
    Ok(mentions::handle(stored.as_deref()))
}

/// The start of the current second: the batch's columns keep seconds, and MySQL would round a
/// fraction up.
fn now() -> Timestamp {
    Timestamp::from_second(laravel::now().timestamp().as_second()).expect("the current second is a timestamp")
}

/// A configured number of seconds as a span, capped at a day (a batch is meant to wait minutes).
fn seconds(configured: u64) -> laravel::time::Span {
    i64::try_from(configured.min(86_400)).unwrap_or(86_400).seconds()
}

#[derive(Fill)]
#[fills(TelegramBatch)]
struct NewBatch {
    chat_id: String,
    first_event_at: Timestamp,
    flush_at: Timestamp,
}

#[derive(Fill)]
#[fills(TelegramPendingEvent)]
struct NewEvent {
    telegram_batch_id: u64,
    html: String,
    mention: Option<String>,
}

#[derive(Fill)]
#[fills(TelegramBatch)]
struct Extended {
    flush_at: Sometimes<Timestamp>,
    chat_id: Sometimes<String>,
}

/// The door's refusal of a lock on a batch this code read a moment ago: a flush deleted it since.
fn flushed_since(error: &laravel::Error) -> bool {
    matches!(
        error.downcast_ref::<WorkspaceViolation>(),
        Some(WorkspaceViolation::OutsideWorkspace)
    )
}

/// PHP's `TelegramBatcher::enqueue`: one batch per workspace; each event moves its `flush_at` to
/// `now + window`, never past `first_event_at + max_wait`, and the batch takes the latest chat.
///
/// Locks: an event that finds the batch locks that row, as the first statement of its transaction,
/// and nothing else. Only the event that finds no batch takes the workspace lock, to decide who
/// creates it (the door's rule for `lock_workspace`: a rare, workspace-wide decision; held on every
/// event it would stall every insert of the workspace behind the feed). The batch is looked for
/// before the transaction, so neither lock is preceded by a read that would fix the snapshot. A
/// batch flushed between that look and the lock is a conflict: the event runs again and starts a
/// new batch.
pub async fn enqueue(scope: EventScope, chat: &str, html: &str, mention: Option<&str>) -> laravel::Result<()> {
    let (window, max_wait) = {
        let config = laravel::config();
        let settings = config.section::<Telegram>();
        (seconds(settings.batch_window), seconds(settings.batch_max_wait))
    };
    let ws = CurrentWorkspace::for_system(scope);
    let ws = &ws;
    retrying_conflicts(
        || async move {
            let seen = ws.query::<TelegramBatch>().first().await?;
            db::transaction(async |transaction| {
                outermost(transaction.level())?;
                let existing = match &seen {
                    Some(seen) => Some(ws.lock(seen).await?),
                    None => {
                        ws.lock_workspace().await?;
                        match ws.query::<TelegramBatch>().first().await? {
                            Some(created_meanwhile) => Some(ws.lock(&created_meanwhile).await?),
                            None => None,
                        }
                    }
                };
                let now = now();
                let batch = match existing {
                    None => {
                        ws.create(NewBatch {
                            chat_id: chat.to_owned(),
                            first_event_at: now,
                            flush_at: now + window,
                        })
                        .await?
                    }
                    Some(batch) => {
                        let flush_at = (now + window).min(batch.first_event_at + max_wait);
                        ws.update(
                            &batch,
                            Extended {
                                flush_at: Sometimes::Present(flush_at),
                                chat_id: Sometimes::Present(chat.to_owned()),
                            },
                        )
                        .await?
                    }
                };
                ws.create(NewEvent {
                    telegram_batch_id: batch.id,
                    html: html.to_owned(),
                    mention: mention.map(str::to_owned),
                })
                .await?;
                // Pushed when this transaction commits.
                FlushTelegramBatch { batch_id: batch.id }
                    .dispatch()
                    .delay(batch.flush_at)
                    .await?;
                Ok(())
            })
            .await
        },
        flushed_since,
    )
    .await
}

/// PHP's `FlushTelegramBatchJob`: sends the batch once its `flush_at` has come, and waits for it
/// again otherwise (a later event moved it).
#[derive(Queueable)]
pub struct FlushTelegramBatch {
    pub batch_id: u64,
}

enum Flushed {
    Gone,
    NotYet(Timestamp),
    Sent,
}

#[job]
impl FlushTelegramBatch {
    async fn handle(self) -> laravel::Result<()> {
        if token().is_none() {
            return Ok(());
        }
        let Some(scope) = EventScope::for_key::<TelegramBatch>(self.batch_id).await? else {
            return Ok(());
        };
        let workspace_name = scope.workspace().name.clone();
        let ws = CurrentWorkspace::for_system(scope);
        let (ws, workspace_name) = (&ws, workspace_name.as_str());
        let batch_id = self.batch_id;
        let Some(seen) = ws
            .query::<TelegramBatch>()
            .filter(TelegramBatch::id.eq(batch_id))
            .first()
            .await?
        else {
            return Ok(());
        };
        let seen = &seen;
        let flushed = retrying_deadlocks(|| {
            db::transaction(async |transaction| {
                outermost(transaction.level())?;
                // The batch row is the lock, and the first statement: the events read below then see
                // every event whose enqueue held this lock before.
                let batch = match ws.lock(seen).await {
                    Ok(batch) => batch,
                    Err(error) if flushed_since(&error) => return Ok(Flushed::Gone),
                    Err(error) => return Err(error),
                };
                if laravel::now().timestamp() < batch.flush_at {
                    return Ok(Flushed::NotYet(batch.flush_at));
                }
                let events: Vec<Block> = ws
                    .query::<TelegramPendingEvent>()
                    .filter(TelegramPendingEvent::telegram_batch_id.eq(batch.id))
                    .order_by(TelegramPendingEvent::id)
                    .limit(EVENTS_PER_FLUSH)
                    .get()
                    .await?
                    .into_iter()
                    .map(|event| Block {
                        html: event.html,
                        mention: event.mention,
                    })
                    .collect();
                ws.force_delete(&batch).await?;
                // Pushed when this transaction commits.
                for html in batch_message::build(&events, Some(workspace_name)) {
                    SendTelegramMessage {
                        html,
                        chat_id: batch.chat_id.clone(),
                    }
                    .dispatch()
                    .await?;
                }
                Ok(Flushed::Sent)
            })
        })
        .await?;
        if let Flushed::NotYet(flush_at) = flushed {
            FlushTelegramBatch { batch_id }.dispatch().delay(flush_at).await?;
        }
        Ok(())
    }
}

/// PHP's `SendTelegramMessage`: one `sendMessage` call, three attempts ten seconds apart.
///
/// D98: an answer that will not change (`4xx` other than `429`: a chat the bot is not in, HTML
/// Telegram cannot parse) ends the job at once; PHP spends its three attempts on it. Neither the
/// URL (it holds the token) nor the answer's body is logged.
#[derive(Queueable)]
pub struct SendTelegramMessage {
    pub html: String,
    pub chat_id: String,
}

#[job(tries = 3, backoff = 10.seconds())]
impl SendTelegramMessage {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        let Some(token) = token() else {
            return Ok(());
        };
        if self.chat_id.is_empty() {
            return Ok(());
        }
        let sent = client::post(format!("https://api.telegram.org/bot{token}/sendMessage"))
            .json(serde_json::json!({
                "chat_id": self.chat_id,
                "text": self.html,
                "parse_mode": "HTML",
                "disable_web_page_preview": true,
            }))
            .timeout(SEND_TIMEOUT_SECONDS.seconds())
            .await;
        let status = match &sent {
            Ok(response) => Some(response.status().as_u16()),
            Err(_) => None,
        };
        match status {
            Some(200..=299) => {}
            Some(status @ 400..=499) if status != 429 => {
                tracing::warn!(status, "Telegram sendMessage refused: not retried");
            }
            _ => {
                tracing::warn!(status, attempt = attempt.number(), "Telegram sendMessage failed");
                attempt.release(SEND_RETRY_SECONDS.seconds());
            }
        }
        Ok(())
    }
}
