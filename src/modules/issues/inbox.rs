//! The inbox page: the feed of [`inbox_feed`] and the issue a `?preview=KEY-N` names.
//!
//! A user is shown only while they are a member of the workspace; PHP shows any user (a leak fixed).

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date;
use crate::modules::issues::handlers::{label_json, labels_by_issue};
use crate::modules::issues::identifier;
use crate::modules::issues::inbox_feed::{self, Entry};
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION_LENGTH: usize = 8000;
const PREVIEW_COMMENTS: u64 = 20;

/// `GET /inbox`. Opening an entry (`?preview=KEY-N`) reads it.
pub async fn index(ws: CurrentWorkspace, request: Request) -> laravel::Result<Page> {
    let previewed = match requested_preview(&request) {
        Some(requested) => identifier::resolve(&ws, &requested).await?.ok(),
        None => None,
    };
    let preview = match &previewed {
        Some((team, issue)) => {
            inbox_feed::mark_read(&ws, Some(issue)).await?;
            Some(preview(&ws, team, issue).await?)
        }
        None => None,
    };

    let feed = inbox_feed::feed(&ws).await?;
    let unread = feed.iter().filter(|entry| entry.unread).count();
    Ok(inertia::render(
        "inbox/Index",
        props! {
            feed => feed.iter().map(entry_json).collect::<Vec<_>>(),
            counts => json!({ "total": feed.len(), "unread": unread }),
            preview => preview,
        },
    ))
}

/// `POST /inbox/read`: everything up to now is read.
pub async fn read(ws: CurrentWorkspace) -> laravel::Result<Redirect> {
    inbox_feed::mark_read(&ws, None).await?;
    Ok(Redirect::back())
}

fn entry_json(entry: &Entry) -> Value {
    let (issue, team) = (&entry.issue, entry.team.as_ref());
    json!({
        "kind": entry.kind,
        "occurred_at": php_date::iso8601(&entry.occurred_at),
        "issue": {
            "id": issue.id,
            "identifier": format!("{}-{}", team.map_or("?", |team| team.key.as_str()), issue.number),
            "title": issue.title,
            "priority": issue.priority,
            "state": entry.state.as_ref().map(state_json),
            "team": team.map(|team| json!({ "key": team.key, "name": team.name, "color": team.color })),
        },
        "actor": entry.actor.as_ref().map(user_json),
        "summary": entry.summary,
        "snippet": entry.snippet,
        "count": entry.count,
        "unread": entry.unread,
        "waiting_reply": issue.waiting_reply_since.is_some(),
    })
}

fn state_json(state: &WorkflowState) -> Value {
    json!({ "name": state.name, "type": state.kind, "color": state.color })
}

fn user_json(user: &User) -> Value {
    json!({ "id": user.id, "name": user.name, "email": user.email })
}

fn person(people: &HashMap<u64, User>, id: Option<u64>) -> Value {
    id.and_then(|id| people.get(&id)).map_or(Value::Null, user_json)
}

/// The previewed issue as the right rail shows it.
async fn preview(ws: &CurrentWorkspace, team: &Team, issue: &Issue) -> laravel::Result<Value> {
    let state = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.eq(issue.workflow_state_id))
        .first()
        .await?;
    let project = match issue.project_id {
        Some(id) => ws.query::<Project>().filter(Project::id.eq(id)).first().await?,
        None => None,
    };
    let labels = labels_by_issue(ws, std::slice::from_ref(issue)).await?;
    let comments = ws
        .query::<Comment>()
        .filter(Comment::issue_id.eq(issue.id))
        .order_by(Comment::created_at)
        .order_by(Comment::id)
        .limit(PREVIEW_COMMENTS)
        .get()
        .await?;
    let people = member_users(
        ws,
        issue
            .assignee_user_id
            .into_iter()
            .chain([issue.creator_user_id])
            .chain(comments.iter().map(|comment| comment.user_id)),
    )
    .await?;

    let description = issue.description.as_deref().map(|text| {
        if text.chars().count() > DESCRIPTION_LENGTH {
            let cut: String = text.chars().take(DESCRIPTION_LENGTH).collect();
            format!("{cut}\n\n…(truncated)")
        } else {
            text.to_owned()
        }
    });

    Ok(json!({
        "identifier": format!("{}-{}", team.key, issue.number),
        "title": issue.title,
        "description": description,
        "priority": issue.priority,
        "state": state.as_ref().map(state_json),
        "assignee": person(&people, issue.assignee_user_id),
        "creator": person(&people, Some(issue.creator_user_id)),
        "project": project.map(|project| json!({
            "name": project.name, "slug": project.slug, "color": project.color, "icon": project.icon,
        })),
        "labels": labels.get(&issue.id).map(|labels| labels.iter().map(label_json).collect::<Vec<_>>()).unwrap_or_default(),
        "comments": comments.iter().map(|comment| json!({
            "id": comment.id,
            "body": comment.body,
            "user": people.get(&comment.user_id).map(|user| json!({ "name": user.name, "email": user.email })),
            "created_at": comment.created_at.as_ref().map(php_date::iso8601),
        })).collect::<Vec<_>>(),
        "team": json!({ "key": team.key, "name": team.name, "color": team.color }),
        "updated_at": issue.updated_at.as_ref().map(php_date::iso8601),
        "created_at": issue.created_at.as_ref().map(php_date::iso8601),
    }))
}

/// `$request->query('preview')` after Laravel's `TrimStrings` and `ConvertEmptyStringsToNull`: the
/// last `preview` in the query string, trimmed, and absent when empty. A `preview[…]` makes it an
/// array, which PHP's `is_string` check refuses; only with a `]` after the `[`: PHP's `parse_str`
/// turns an unclosed `[` into `_` (`preview[` is the variable `preview_`), which leaves `preview` as
/// it was.
fn requested_preview(request: &Request) -> Option<String> {
    let mut value = None;
    for (name, text) in url::form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes()) {
        if name == "preview" {
            value = Some(Some(text.into_owned()));
        } else if name.strip_prefix("preview[").is_some_and(|rest| rest.contains(']')) {
            value = Some(None);
        }
    }
    let text = value??;
    let trimmed = text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '\u{feff}' | '\u{200b}' | '\u{200e}'));
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}
