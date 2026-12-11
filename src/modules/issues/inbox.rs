//! PHP's `InboxController::index`: a feed computed from existing rows (issues assigned to or
//! created by the user, other people's comments on the issues they are involved in) and the issue a
//! `?preview=KEY-N` names.
//!
//! Every row is read through the door, a fixed number of queries whatever the feed's size: the three
//! feed queries, then one per related model (teams, workflow states, users, the comments' issues).
//! A user is shown only while they are a member of the workspace; PHP shows any user (a leak fixed).

use std::collections::{HashMap, HashSet};

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date;
use crate::modules::issues::handlers::{label_json, labels_by_issue};
use crate::modules::issues::identifier;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::models::WorkspaceMember;

const ASSIGNED_LIMIT: u64 = 50;
const CREATED_LIMIT: u64 = 30;
const COMMENT_LIMIT: u64 = 40;
const FEED_LIMIT: usize = 60;
const SNIPPET_LENGTH: usize = 160;
const DESCRIPTION_LENGTH: usize = 8000;
const PREVIEW_COMMENTS: u64 = 20;
/// The characters PHP's `trim()` and `rtrim()` strip by default.
const PHP_TRIM: [char; 6] = [' ', '\t', '\n', '\r', '\0', '\u{b}'];

/// `GET /inbox`.
pub async fn index(ws: CurrentWorkspace, request: Request) -> laravel::Result<Page> {
    let me = ws.user_id();

    let assigned = ws
        .query::<Issue>()
        .filter(Issue::assignee_user_id.eq(me) & Issue::archived_at.is_null())
        .order_by(Issue::updated_at.desc())
        .limit(ASSIGNED_LIMIT)
        .get()
        .await?;
    let created = ws
        .query::<Issue>()
        .filter(
            Issue::creator_user_id.eq(me)
                & (Issue::assignee_user_id.is_null() | Issue::assignee_user_id.ne(me))
                & Issue::archived_at.is_null(),
        )
        .order_by(Issue::updated_at.desc())
        .limit(CREATED_LIMIT)
        .get()
        .await?;
    let involved = ws
        .query::<Issue>()
        .filter(Issue::assignee_user_id.eq(me) | Issue::creator_user_id.eq(me))
        .select_column(Issue::id);
    let comments = ws
        .query::<Comment>()
        .filter(Comment::issue_id.is_in(involved) & Comment::user_id.ne(me))
        .order_by(Comment::created_at.desc())
        .limit(COMMENT_LIMIT)
        .get()
        .await?;

    let comment_issues = ids(comments.iter().map(|comment| comment.issue_id));
    let comment_issues: HashMap<u64, Issue> = by_id(
        ws.query::<Issue>()
            .filter(Issue::id.is_in(comment_issues))
            .get()
            .await?,
        |issue| issue.id,
    );
    let all_issues = || assigned.iter().chain(&created).chain(comment_issues.values());
    let teams: HashMap<u64, Team> = by_id(
        ws.query::<Team>()
            .filter(Team::id.is_in(ids(all_issues().map(|issue| issue.team_id))))
            .get()
            .await?,
        |team| team.id,
    );
    let states: HashMap<u64, WorkflowState> = by_id(
        ws.query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(ids(all_issues().map(|issue| issue.workflow_state_id))))
            .get()
            .await?,
        |state| state.id,
    );
    let people = members(
        &ws,
        assigned
            .iter()
            .map(|issue| issue.creator_user_id)
            .chain(created.iter().filter_map(|issue| issue.assignee_user_id))
            .chain(comments.iter().map(|comment| comment.user_id)),
    )
    .await?;

    let issue_json = |issue: &Issue| {
        let team = teams.get(&issue.team_id);
        json!({
            "id": issue.id,
            "identifier": format!("{}-{}", team.map_or("?", |team| team.key.as_str()), issue.number),
            "title": issue.title,
            "priority": issue.priority,
            "state": states.get(&issue.workflow_state_id).map(state_json),
            "team": team.map(|team| json!({ "key": team.key, "name": team.name, "color": team.color })),
        })
    };

    let mut entries: Vec<(String, Value)> = Vec::new();
    for issue in &assigned {
        entries.extend(entry(
            "assigned",
            issue.updated_at.as_ref(),
            issue_json(issue),
            person(&people, Some(issue.creator_user_id)),
            None,
        ));
    }
    for issue in &created {
        entries.extend(entry(
            "created",
            issue.updated_at.as_ref(),
            issue_json(issue),
            person(&people, issue.assignee_user_id),
            None,
        ));
    }
    for comment in &comments {
        let Some(issue) = comment_issues.get(&comment.issue_id) else {
            continue;
        };
        entries.extend(entry(
            "commented",
            comment.created_at.as_ref(),
            issue_json(issue),
            person(&people, Some(comment.user_id)),
            Some(snippet(&comment.body)),
        ));
    }
    // A stable sort, descending by the ISO string: equal instants keep assigned, created, commented.
    entries.sort_by(|(left, _), (right, _)| right.cmp(left));
    entries.truncate(FEED_LIMIT);
    let feed: Vec<Value> = entries.into_iter().map(|(_, entry)| entry).collect();

    let counts = json!({ "total": feed.len(), "assigned": assigned.len(), "comments": comments.len() });
    Ok(inertia::render(
        "inbox/Index",
        props! {
            feed => feed,
            counts => counts,
            preview => preview(&ws, &request).await?,
        },
    ))
}

/// `[occurred_at, entry]`, or `None` for a row without an instant: PHP drops it before the cap, so it
/// is in neither the feed nor `counts.total` (it still counts in `assigned`/`comments`).
fn entry(
    kind: &str,
    at: Option<&laravel::time::Timestamp>,
    issue: Value,
    actor: Value,
    snippet: Option<String>,
) -> Option<(String, Value)> {
    let occurred_at = at.map(php_date::iso8601)?;
    let value = json!({ "kind": kind, "occurred_at": occurred_at, "issue": issue, "actor": actor, "snippet": snippet });
    Some((occurred_at, value))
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

fn ids(values: impl Iterator<Item = u64>) -> Vec<u64> {
    values.collect::<HashSet<_>>().into_iter().collect()
}

fn by_id<M>(rows: Vec<M>, key: impl Fn(&M) -> u64) -> HashMap<u64, M> {
    rows.into_iter().map(|row| (key(&row), row)).collect()
}

/// The users among `wanted` who are members of the workspace now, in one query. Whoever left (or
/// never belonged) is absent, so a page never names them.
async fn members(ws: &CurrentWorkspace, wanted: impl Iterator<Item = u64>) -> laravel::Result<HashMap<u64, User>> {
    let wanted = ids(wanted);
    if wanted.is_empty() {
        return Ok(HashMap::new());
    }
    let present = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.is_in(wanted.clone()))
        .select_column(WorkspaceMember::user_id);
    let users = User::query()
        .filter(User::id.is_in(wanted) & User::id.is_in(present))
        .get()
        .await?;
    Ok(by_id(users, |user| user.id))
}

/// The issue `?preview=` names, as the right rail shows it, or `None`.
async fn preview(ws: &CurrentWorkspace, request: &Request) -> laravel::Result<Option<Value>> {
    let Some(requested) = requested_preview(request) else {
        return Ok(None);
    };
    let Ok((team, issue)) = identifier::resolve(ws, &requested).await? else {
        return Ok(None);
    };

    let state = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.eq(issue.workflow_state_id))
        .first()
        .await?;
    let project = match issue.project_id {
        Some(id) => ws.query::<Project>().filter(Project::id.eq(id)).first().await?,
        None => None,
    };
    let labels = labels_by_issue(ws, std::slice::from_ref(&issue)).await?;
    let comments = ws
        .query::<Comment>()
        .filter(Comment::issue_id.eq(issue.id))
        .order_by(Comment::created_at)
        .order_by(Comment::id)
        .limit(PREVIEW_COMMENTS)
        .get()
        .await?;
    let people = members(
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

    Ok(Some(json!({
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
    })))
}

/// `$request->query('preview')` after Laravel's `TrimStrings` and `ConvertEmptyStringsToNull`: the
/// last `preview` in the query string, trimmed, and absent when empty. A repeated `preview[]` makes
/// it an array, which PHP's `is_string` check refuses.
fn requested_preview(request: &Request) -> Option<String> {
    let mut value = None;
    for (name, text) in url::form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes()) {
        if name == "preview" {
            value = Some(Some(text.into_owned()));
        } else if name.starts_with("preview[") {
            value = Some(None);
        }
    }
    let text = value??;
    let trimmed = text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '\u{feff}' | '\u{200b}' | '\u{200e}'));
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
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

/// PHP's `strip_tags($text)` without an allow list, the subset the inbox needs: a `<` followed by
/// whitespace is text; otherwise a tag runs to the matching `>` (nested `<` counted, a quoted `>`
/// ignored); `<!-- … -->` and `<!…>` and `<? … ?>` are removed; an unterminated tag swallows the
/// rest. What is not modelled: NUL bytes, PHP's `<?` quote rules beyond the quotes of a tag, and
/// the 8.x special case of `<` at the very end of the input (kept here as text).
pub fn strip_tags(text: &str) -> String {
    #[derive(PartialEq)]
    enum State {
        Text,
        Tag,
        Bang,
        Php,
    }
    let chars: Vec<char> = text.chars().collect();
    let space = |c: Option<&char>| c.is_some_and(|c| matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r'));
    let mut out = String::with_capacity(text.len());
    let (mut state, mut depth, mut quote) = (State::Text, 0_u32, None::<char>);
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        match state {
            State::Text => {
                if c == '<' && at + 1 < chars.len() && !space(chars.get(at + 1)) {
                    state = State::Tag;
                    depth = 0;
                    quote = None;
                } else {
                    out.push(c);
                }
            }
            State::Tag => match c {
                '<' if quote.is_none() && !space(chars.get(at + 1)) => depth += 1,
                '>' if depth > 0 => depth -= 1,
                '>' if quote.is_none() => state = State::Text,
                '"' | '\'' if quote.is_none() => quote = Some(c),
                '"' | '\'' if quote == Some(c) => quote = None,
                '!' if at > 0 && chars[at - 1] == '<' => {
                    if chars.get(at + 1) == Some(&'-') && chars.get(at + 2) == Some(&'-') {
                        // `<!-- … -->`: to the closing `-->`, or the end.
                        let rest = &chars[at + 3..];
                        let end = rest.windows(3).position(|w| w == ['-', '-', '>']);
                        at = end.map_or(chars.len(), |end| at + 3 + end + 3);
                        state = State::Text;
                        continue;
                    }
                    state = State::Bang;
                }
                '?' if at > 0 && chars[at - 1] == '<' => state = State::Php,
                _ => {}
            },
            State::Bang => match c {
                '>' if quote.is_none() => state = State::Text,
                '"' | '\'' if quote.is_none() => quote = Some(c),
                '"' | '\'' if quote == Some(c) => quote = None,
                _ => {}
            },
            State::Php => {
                if c == '>' && at > 0 && chars[at - 1] == '?' {
                    state = State::Text;
                }
            }
        }
        at += 1;
    }
    out
}
