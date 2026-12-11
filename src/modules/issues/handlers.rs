//! PHP's `IssueListController::index`: one team's issues, filtered, sorted and capped at 500.

use std::collections::{HashMap, HashSet};

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};

/// `IssuePriority::cases()` labels, indexed by value.
pub(super) const PRIORITIES: [&str; 5] = ["No priority", "Urgent", "High", "Medium", "Low"];
const GROUPS: [&str; 4] = ["status", "priority", "assignee", "project"];
const SORTS: [&str; 3] = ["priority", "updated", "created"];
const LIMIT: u64 = 500;
/// The characters PHP's `trim()` strips by default.
const PHP_TRIM: [char; 6] = [' ', '\t', '\n', '\r', '\0', '\u{b}'];

/// The raw query string. PHP reads each parameter as an untyped string, so every field does too.
#[laravel::query]
pub struct IssueListQuery {
    pub team: Option<String>,
    pub assignee: Option<String>,
    pub state: Option<String>,
    pub priority: Option<String>,
    pub project: Option<String>,
    pub labels: Option<String>,
    pub group: Option<String>,
    pub sort: Option<String>,
}

pub async fn index(ws: CurrentWorkspace, Query(query): Query<IssueListQuery>) -> laravel::Result<Page> {
    let filters = Filters::parse(query);

    let teams = ws.query::<Team>();
    let team = match &filters.team {
        Some(key) => teams.filter(Team::key.eq(key)).first().await?,
        None => teams.order_by(Team::name).first().await?,
    };
    let Some(team) = team else {
        return Ok(empty_page(filters));
    };

    let states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id))
        .order_by(WorkflowState::position)
        .get()
        .await?;
    let labels = ws
        .query::<Label>()
        .filter(Label::team_id.eq(team.id))
        .order_by(Label::name)
        .get()
        .await?;
    let projects = ws.query::<Project>().order_by(Project::name).get().await?;
    let issues = issues(&ws, &team, &filters).await?;
    let issues = issue_rows(&ws, &team, &projects, issues).await?;

    Ok(inertia::render(
        "issues/Index",
        props! {
            team => json!({ "id": team.id, "name": team.name, "key": team.key, "color": team.color }),
            states => states.iter().map(|s| json!({
                "id": s.id, "name": s.name, "type": s.kind, "color": s.color, "position": s.position,
            })).collect::<Vec<_>>(),
            labels => labels.iter().map(label_json).collect::<Vec<_>>(),
            projects => projects.iter().map(project_json).collect::<Vec<_>>(),
            issues => issues,
            priorities => PRIORITIES,
            filters => filters.to_json(Some(&team.key)),
        },
    ))
}

/// PHP's `emptyResponse`: no team to show (an unknown `team` key, or a workspace without teams).
fn empty_page(filters: Filters) -> Page {
    let team_key = filters.team.clone();
    inertia::render(
        "issues/Index",
        props! {
            issues => Vec::<Value>::new(),
            states => Vec::<Value>::new(),
            labels => Vec::<Value>::new(),
            projects => Vec::<Value>::new(),
            team => Value::Null,
            priorities => PRIORITIES,
            filters => filters.to_json(team_key.as_deref()),
        },
    )
}

async fn issues(ws: &CurrentWorkspace, team: &Team, filters: &Filters) -> laravel::Result<Vec<Issue>> {
    let mut query = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::archived_at.is_null());

    query = match filters.assignee.as_deref() {
        Some("me") => query.filter(Issue::assignee_user_id.eq(ws.user_id())),
        Some("unassigned") => query.filter(Issue::assignee_user_id.is_null()),
        Some(assignee) => match php_int(assignee) {
            Some(id) => query.filter(match u64::try_from(id) {
                Ok(id) => Issue::assignee_user_id.eq(id),
                Err(_) => Issue::id.is_in(Vec::<u64>::new()),
            }),
            None => query,
        },
        None => query,
    };
    if let Some(kind) = &filters.state {
        let states = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::kind.eq(kind))
            .select_column(WorkflowState::id);
        query = query.filter(Issue::workflow_state_id.is_in(states));
    }
    if let Some(priority) = filters.priority {
        query = query.filter(Issue::priority.eq(priority));
    }
    if let Some(project) = filters.project {
        query = query.filter(match u64::try_from(project) {
            Ok(id) => Issue::project_id.eq(id),
            Err(_) => Issue::id.is_in(Vec::<u64>::new()),
        });
    }
    for &label in &filters.labels {
        let labelled = ws
            .query::<IssueLabel>()
            .filter(IssueLabel::label_id.eq(u64::try_from(label).unwrap_or(0)))
            .select_column(IssueLabel::issue_id);
        query = query.filter(Issue::id.is_in(labelled));
    }

    query = match filters.sort {
        "updated" => query.order_by(Issue::updated_at.desc()),
        "created" => query.order_by(Issue::created_at.desc()),
        // `CASE WHEN priority = 0 THEN 5 ELSE priority END`: urgent first, "no priority" last...
        _ => query
            .in_order_of(Issue::priority, [1_u8, 2, 3, 4, 0])
            .order_by(Issue::updated_at.desc()),
    };

    query.limit(LIMIT).get().await
}

/// Each issue as the page shows it. PHP eager-loads `workflowState`, `assignee`, `project` and
/// `labels`; here they are read with one query each (`labels` through the `issue_labels` rows) and
/// matched in memory. A copied row whose state, project or label is outside the workspace gets
/// `null`/nothing there (the page tolerates a `null` state); assignees are users, shown as in PHP.
async fn issue_rows(
    ws: &CurrentWorkspace,
    team: &Team,
    projects: &[Project],
    issues: Vec<Issue>,
) -> laravel::Result<Vec<Value>> {
    let assignee_ids: HashSet<u64> = issues.iter().filter_map(|issue| issue.assignee_user_id).collect();
    let assignees: HashMap<u64, User> = if assignee_ids.is_empty() {
        HashMap::new()
    } else {
        User::query()
            .filter(User::id.is_in(assignee_ids.into_iter().collect::<Vec<_>>()))
            .get()
            .await?
            .into_iter()
            .map(|user| (user.id, user))
            .collect()
    };
    let state_ids = issues
        .iter()
        .map(|issue| issue.workflow_state_id)
        .collect::<HashSet<_>>();
    let states: HashMap<u64, WorkflowState> = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.is_in(state_ids.into_iter().collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|state| (state.id, state))
        .collect();
    let labels_by_issue = labels_by_issue(ws, &issues).await?;
    let projects: HashMap<u64, &Project> = projects.iter().map(|project| (project.id, project)).collect();

    Ok(issues
        .iter()
        .map(|issue| {
            json!({
                "id": issue.id,
                "identifier": format!("{}-{}", team.key, issue.number),
                "number": issue.number,
                "title": issue.title,
                "priority": issue.priority,
                "state_id": issue.workflow_state_id,
                "state": states.get(&issue.workflow_state_id).map(|state| json!({
                    "name": state.name, "type": state.kind, "color": state.color,
                })),
                "assignee": issue.assignee_user_id.and_then(|id| assignees.get(&id)).map(|user| json!({
                    "id": user.id, "name": user.name, "email": user.email,
                })),
                "project": issue.project_id.and_then(|id| projects.get(&id)).map(|project| project_json(project)),
                "labels": labels_by_issue.get(&issue.id).map(|labels| labels.iter().map(label_json).collect()).unwrap_or_else(Vec::new),
                "updated_at": issue.updated_at.as_ref().map(php_date::iso8601),
            })
        })
        .collect())
}

/// Each issue's labels, in `label_id` order within the issue (the order MySQL returns PHP's
/// unordered `belongsToMany` load in, through the `(issue_id, label_id)` unique index).
pub(crate) async fn labels_by_issue(
    ws: &CurrentWorkspace,
    issues: &[Issue],
) -> laravel::Result<HashMap<u64, Vec<Label>>> {
    if issues.is_empty() {
        return Ok(HashMap::new());
    }
    let issue_ids = issues.iter().map(|issue| issue.id).collect::<Vec<_>>();
    let pivots = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::issue_id.is_in(issue_ids))
        .order_by(IssueLabel::issue_id)
        .order_by(IssueLabel::label_id)
        .get()
        .await?;
    if pivots.is_empty() {
        return Ok(HashMap::new());
    }
    let label_ids = pivots.iter().map(|pivot| pivot.label_id).collect::<Vec<_>>();
    let labels: HashMap<u64, Label> = ws
        .query::<Label>()
        .filter(Label::id.is_in(label_ids))
        .get()
        .await?
        .into_iter()
        .map(|label| (label.id, label))
        .collect();

    let mut by_issue: HashMap<u64, Vec<Label>> = HashMap::new();
    for pivot in pivots {
        if let Some(label) = labels.get(&pivot.label_id) {
            by_issue.entry(pivot.issue_id).or_default().push(label.clone());
        }
    }
    Ok(by_issue)
}

pub(super) fn label_json(label: &Label) -> Value {
    json!({ "id": label.id, "name": label.name, "color": label.color })
}

pub(super) fn project_json(project: &Project) -> Value {
    json!({
        "id": project.id, "name": project.name, "slug": project.slug,
        "color": project.color, "icon": project.icon,
    })
}

/// The query string as PHP's controller reads it: blank values are absent, unknown `group`/`sort`
/// values fall back to the defaults, and numbers are whatever `is_numeric` + `(int)` make of them.
struct Filters {
    team: Option<String>,
    assignee: Option<String>,
    state: Option<String>,
    priority: Option<u8>,
    project: Option<i64>,
    labels: Vec<i64>,
    group: &'static str,
    sort: &'static str,
}

impl Filters {
    fn parse(query: IssueListQuery) -> Self {
        let present = |value: Option<String>| value.filter(|value| !value.is_empty());

        let mut labels = Vec::new();
        for piece in present(query.labels).iter().flat_map(|labels| labels.split(',')) {
            if let Some(id) = php_int(piece.trim_matches(PHP_TRIM))
                && !labels.contains(&id)
            {
                labels.push(id);
            }
        }

        Self {
            team: present(query.team).map(|key| key.to_ascii_uppercase()),
            assignee: present(query.assignee).map(|assignee| assignee.to_ascii_lowercase()),
            state: present(query.state).map(|state| state.to_ascii_lowercase()),
            priority: query
                .priority
                .as_deref()
                .and_then(php_int)
                .and_then(|priority| u8::try_from(priority).ok())
                .filter(|priority| usize::from(*priority) < PRIORITIES.len()),
            project: query.project.as_deref().and_then(php_int),
            labels,
            group: one_of(query.group, &GROUPS),
            sort: one_of(query.sort, &SORTS),
        }
    }

    fn to_json(&self, team: Option<&str>) -> Value {
        json!({
            "team": team,
            "assignee": self.assignee,
            "state": self.state,
            "priority": self.priority,
            "project": self.project,
            "labels": self.labels,
            "group": self.group,
            "sort": self.sort,
        })
    }
}

/// `$value` when it is one of `allowed`, else the first (the default).
fn one_of(value: Option<String>, allowed: &[&'static str]) -> &'static str {
    value
        .and_then(|value| allowed.iter().find(|candidate| **candidate == value).copied())
        .unwrap_or(allowed[0])
}

/// `is_numeric($value) ? (int) $value : null`, PHP 8 semantics: optional surrounding whitespace, a
/// sign, digits with an optional fraction or a bare fraction, and an optional exponent. A float
/// string truncates toward zero and saturates; an infinite one is 0.
fn php_int(value: &str) -> Option<i64> {
    let number = value.trim_matches([' ', '\t', '\n', '\r', '\u{b}', '\u{c}']);
    if !is_numeric(number) {
        return None;
    }
    if let Ok(int) = number.parse::<i64>() {
        return Some(int);
    }
    let float: f64 = number.parse().ok()?;
    #[allow(clippy::cast_possible_truncation)]
    Some(if float.is_finite() { float as i64 } else { 0 })
}

fn is_numeric(number: &str) -> bool {
    let bytes = number.as_bytes();
    let mut at = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits = |at: &mut usize| {
        let start = *at;
        while bytes.get(*at).is_some_and(u8::is_ascii_digit) {
            *at += 1;
        }
        *at - start
    };

    let mut mantissa = digits(&mut at);
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        mantissa += digits(&mut at);
    }
    if mantissa == 0 {
        return false;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        if digits(&mut at) == 0 {
            return false;
        }
    }
    at == bytes.len()
}

#[cfg(test)]
mod tests {
    use super::php_int;

    #[test]
    fn php_int_follows_is_numeric_and_int_cast() {
        for (input, expected) in [
            ("5", Some(5)),
            ("-3", Some(-3)),
            ("+7", Some(7)),
            ("2.9", Some(2)),
            ("-2.9", Some(-2)),
            (".5", Some(0)),
            ("1.", Some(1)),
            ("1e2", Some(100)),
            ("1E+2", Some(100)),
            (" 4 ", Some(4)),
            ("99999999999999999999", Some(i64::MAX)),
            ("1e999", Some(0)),
            ("", None),
            (".", None),
            ("abc", None),
            ("1e", None),
            ("0x1A", None),
            ("1 2", None),
            ("inf", None),
            ("NaN", None),
        ] {
            assert_eq!(php_int(input), expected, "{input:?}");
        }
    }
}
