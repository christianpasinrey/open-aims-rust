//! The inbox: what other people (or the app itself) did on the issues a user is part of (created,
//! assigned, commented on or followed), one entry per issue, newest first, and whether they have read
//! it. The user's own changes never show, nor those made with their own token. The page and the
//! `inbox-list` tool show this same feed.
//!
//! Every row is read through the door in a fixed number of queries whatever the feed's size. Names
//! come from the rows, never from an activity's payload: a copied payload may hold the name of
//! another workspace's row.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use laravel::model::Fill;
use laravel::time::{Timestamp, ToSpan};

use crate::core::text::strip_tags;
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::issues::detail::payload_id;
use crate::modules::issues::models::{Comment, InboxRead, Issue, IssueActivity, IssueSubscription};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::members::member_users;
use crate::modules::workspaces::models::WorkspaceMember;

const DAYS: i64 = 30;
const ENTRY_LIMIT: usize = 60;
const ACTIVITY_LIMIT: u64 = 500;
const COMMENT_LIMIT: u64 = 300;
const SNIPPET_LENGTH: usize = 160;
/// The characters PHP's `trim()` and `rtrim()` strip by default.
const PHP_TRIM: [char; 6] = [' ', '\t', '\n', '\r', '\0', '\u{b}'];

/// The activities worth an entry and what they say after the actor's name, the most telling first.
pub const SUMMARIES: [(&str, &str); 19] = [
    ("assigned", "assigned it to :name"),
    ("status_changed", "moved it to :name"),
    ("created", "created the issue"),
    ("priority_changed", "changed the priority"),
    ("unassigned", "removed the assignee"),
    ("title_changed", "changed the title"),
    ("description_changed", "edited the description"),
    ("project_set", "moved it to the project :name"),
    ("cycle_set", "added it to a sprint"),
    ("cycle_unset", "took it out of the sprint"),
    ("milestone_set", "set a milestone"),
    ("due_date_changed", "changed the due date"),
    ("label_added", "added a label"),
    ("resource_added", "added a resource"),
    ("branch_linked", "linked a branch"),
    ("pull_request_linked", "linked a pull request"),
    ("branch_merged", "merged the branch"),
    ("archived", "archived it"),
    ("unarchived", "unarchived it"),
];
/// The comment of an agent that waits for a person.
const QUESTION: &str = "question";
/// How many of [`SUMMARIES`] outrank a newer change; the rest are equally telling.
const RANKED: usize = 4;

pub struct Entry {
    pub issue: Issue,
    pub team: Option<Team>,
    pub state: Option<WorkflowState>,
    pub occurred_at: Timestamp,
    pub kind: String,
    /// `None` when the app did it, or for someone who is not a member any more.
    pub actor: Option<User>,
    pub summary: String,
    pub snippet: Option<String>,
    /// How many changes the entry stands for.
    pub count: usize,
    pub unread: bool,
}

struct Event {
    issue_id: u64,
    at: Timestamp,
    kind: String,
    actor: Option<u64>,
    /// The user, state or project the summary names.
    named: Option<u64>,
    snippet: Option<String>,
}

impl Event {
    /// A comment first, then the order of [`SUMMARIES`].
    fn rank(&self) -> usize {
        match SUMMARIES.iter().position(|(kind, _)| *kind == self.kind) {
            None => 0,
            Some(position) => position.min(RANKED) + 1,
        }
    }
}

/// The feed of the door's user.
pub async fn feed(ws: &CurrentWorkspace) -> laravel::Result<Vec<Entry>> {
    let mut events = events(ws).await?;
    if events.is_empty() {
        return Ok(Vec::new());
    }
    events.sort_by_key(|event| Reverse(event.at));

    let issue_ids: HashSet<u64> = events.iter().map(|event| event.issue_id).collect();
    let issues = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(issue_ids.into_iter().collect::<Vec<_>>()))
        .get()
        .await?;
    let named = |kind: &str| {
        events
            .iter()
            .filter(|event| event.kind == kind)
            .filter_map(|event| event.named)
            .collect::<HashSet<u64>>()
    };
    let teams = by_id(
        ws.query::<Team>()
            .filter(Team::id.is_in(issues.iter().map(|issue| issue.team_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |team| team.id,
    );
    let mut state_ids = named("status_changed");
    state_ids.extend(issues.iter().map(|issue| issue.workflow_state_id));
    let states = by_id(
        ws.query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(state_ids.into_iter().collect::<Vec<_>>()))
            .get()
            .await?,
        |state| state.id,
    );
    let projects = by_id(
        ws.query::<Project>()
            .filter(Project::id.is_in(named("project_set").into_iter().collect::<Vec<_>>()))
            .get()
            .await?,
        |project| project.id,
    );
    let mut people = named("assigned");
    people.extend(events.iter().filter_map(|event| event.actor));
    let people = member_users(ws, people).await?;
    let reads = reads(ws).await?;

    let summary = |event: &Event| {
        if event.kind == QUESTION {
            return laravel::lang::get!("asks and waits for your answer");
        }
        let Some((kind, text)) = SUMMARIES.iter().find(|(kind, _)| *kind == event.kind) else {
            return laravel::lang::get!("commented");
        };
        let id = event.named.unwrap_or_default();
        let name = match *kind {
            "assigned" if id == ws.user_id() => return laravel::lang::get!("assigned it to you"),
            "assigned" => people
                .get(&id)
                .map_or_else(|| laravel::lang::get!("someone else"), |user| user.name.clone()),
            "status_changed" => states
                .get(&id)
                .map_or_else(|| laravel::lang::get!("another state"), |state| state.name.clone()),
            "project_set" => projects
                .get(&id)
                .map_or_else(String::new, |project| project.name.clone()),
            _ => return laravel::lang::get!(*text),
        };
        laravel::lang::get!(*text, name = name).trim_end().to_owned()
    };

    let mut by_issue: HashMap<u64, Vec<Event>> = HashMap::new();
    for event in events {
        by_issue.entry(event.issue_id).or_default().push(event);
    }
    let mut entries = Vec::new();
    for issue in issues {
        let Some(events) = by_issue.remove(&issue.id) else {
            continue;
        };
        let newest = events[0].at;
        // The most telling change of the last hour of activity speaks for all of them.
        let telling = events
            .iter()
            .take_while(|event| event.at >= newest - 1.hour())
            .min_by_key(|event| event.rank())
            .unwrap_or(&events[0]);
        let read_at = reads.get(&None).max(reads.get(&Some(issue.id)));
        entries.push(Entry {
            team: teams.get(&issue.team_id).cloned(),
            state: states.get(&issue.workflow_state_id).cloned(),
            occurred_at: newest,
            kind: telling.kind.clone(),
            actor: telling.actor.and_then(|id| people.get(&id)).cloned(),
            summary: summary(telling),
            snippet: events.iter().find_map(|event| event.snippet.clone()),
            count: events.len(),
            unread: read_at.is_none_or(|read_at| newest > *read_at),
            issue,
        });
    }
    entries.sort_by_key(|entry| Reverse((entry.occurred_at, entry.issue.id)));
    entries.truncate(ENTRY_LIMIT);
    Ok(entries)
}

/// What others did lately on the user's live issues.
async fn events(ws: &CurrentWorkspace) -> laravel::Result<Vec<Event>> {
    let me = ws.user_id();
    let since: Timestamp = (laravel::now() - DAYS.days()).into();
    let involved = || {
        let commented = ws
            .query::<Comment>()
            .filter(Comment::user_id.eq(me))
            .select_column(Comment::issue_id);
        let followed = ws
            .query::<IssueSubscription>()
            .filter(IssueSubscription::user_id.eq(me))
            .select_column(IssueSubscription::issue_id);
        ws.query::<Issue>()
            .filter(
                Issue::archived_at.is_null()
                    & (Issue::creator_user_id.eq(me)
                        | Issue::assignee_user_id.eq(me)
                        | Issue::id.is_in(commented)
                        | Issue::id.is_in(followed)),
            )
            .select_column(Issue::id)
    };

    let activities = ws
        .query::<IssueActivity>()
        .filter(
            IssueActivity::issue_id.is_in(involved())
                & IssueActivity::occurred_at.ge(since)
                & IssueActivity::kind.is_in(SUMMARIES.map(|(kind, _)| kind.to_owned()).to_vec())
                & (IssueActivity::actor_user_id.is_null() | IssueActivity::actor_user_id.ne(me)),
        )
        .order_by(IssueActivity::occurred_at.desc())
        .order_by(IssueActivity::id.desc())
        .limit(ACTIVITY_LIMIT)
        .get()
        .await?;
    let comments = ws
        .query::<Comment>()
        .filter(Comment::issue_id.is_in(involved()) & Comment::created_at.ge(since) & Comment::user_id.ne(me))
        .order_by(Comment::created_at.desc())
        .order_by(Comment::id.desc())
        .limit(COMMENT_LIMIT)
        .get()
        .await?;

    let mut events: Vec<Event> = activities
        .into_iter()
        .map(|activity| Event {
            named: activity
                .payload
                .as_ref()
                .and_then(|payload| match activity.kind.as_str() {
                    "assigned" => payload_id(payload, "user_id"),
                    "status_changed" => payload_id(payload.get("to")?, "id"),
                    "project_set" => payload_id(payload, "project_id"),
                    _ => None,
                }),
            issue_id: activity.issue_id,
            at: activity.occurred_at,
            kind: activity.kind,
            actor: activity.actor_user_id,
            snippet: None,
        })
        .collect();
    events.extend(comments.into_iter().filter_map(|comment| {
        Some(Event {
            issue_id: comment.issue_id,
            at: comment.created_at?,
            kind: if comment.is_question { QUESTION } else { "commented" }.to_owned(),
            actor: Some(comment.user_id),
            named: None,
            snippet: Some(snippet(&comment.body)),
        })
    }));
    Ok(events)
}

/// When the user last read each issue, and everything (`None`).
async fn reads(ws: &CurrentWorkspace) -> laravel::Result<HashMap<Option<u64>, Timestamp>> {
    let rows = ws
        .query::<InboxRead>()
        .filter(InboxRead::user_id.eq(ws.user_id()))
        .get()
        .await?;
    let mut latest = HashMap::new();
    for row in rows {
        let read_at = latest.entry(row.issue_id).or_insert(row.read_at);
        *read_at = row.read_at.max(*read_at);
    }
    Ok(latest)
}

#[derive(Fill)]
#[fills(InboxRead)]
struct NewRead {
    user_id: u64,
    issue_id: Option<u64>,
    read_at: Timestamp,
}

#[derive(Fill)]
#[fills(InboxRead)]
struct ReadAgain {
    read_at: Timestamp,
}

/// The door's user has read `issue`, or with `None` everything up to now.
pub async fn mark_read(ws: &CurrentWorkspace, issue: Option<&Issue>) -> laravel::Result<()> {
    let user_id = ws.user_id();
    laravel::db::transaction(async |_| {
        // Two tabs of one user take turns, so both do not insert the same row.
        ws.query::<WorkspaceMember>()
            .filter(WorkspaceMember::user_id.eq(user_id))
            .lock_for_update()
            .first()
            .await?;
        let of_issue = match issue {
            Some(issue) => InboxRead::issue_id.eq(issue.id),
            None => InboxRead::issue_id.is_null(),
        };
        let read = ws
            .query::<InboxRead>()
            .filter(InboxRead::user_id.eq(user_id) & of_issue)
            .first()
            .await?;
        let read_at: Timestamp = laravel::now().into();
        match read {
            Some(read) => ws.update(&read, ReadAgain { read_at }).await?,
            None => {
                ws.create(NewRead {
                    user_id,
                    issue_id: issue.map(|issue| issue.id),
                    read_at,
                })
                .await?
            }
        };
        Ok(())
    })
    .await
}

fn by_id<M>(rows: Vec<M>, key: impl Fn(&M) -> u64) -> HashMap<u64, M> {
    rows.into_iter().map(|row| (key(&row), row)).collect()
}

/// PHP's `trim(preg_replace('/\s+/', ' ', strip_tags($body)))` cut to 160 characters (`mb_substr`),
/// right-trimmed, plus `…` when it was cut.
pub fn snippet(body: &str) -> String {
    let stripped = strip_tags(body);
    let mut collapsed = String::with_capacity(stripped.len());
    let mut in_space = false;
    for c in stripped.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r') {
            if !in_space {
                collapsed.push(' ');
            }
            in_space = true;
        } else {
            collapsed.push(c);
            in_space = false;
        }
    }
    let text = collapsed.trim_matches(PHP_TRIM);
    if text.chars().count() > SNIPPET_LENGTH {
        let cut: String = text.chars().take(SNIPPET_LENGTH).collect();
        format!("{}…", cut.trim_end_matches(PHP_TRIM))
    } else {
        text.to_owned()
    }
}
