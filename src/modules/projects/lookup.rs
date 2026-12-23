//! What the four read routes of a project share: finding the project, the `404`s, and the rows the
//! project page and the milestone page both list (the issues, their states, labels and assignees).

use std::collections::{HashMap, HashSet};

use laravel::errors::Status;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::issues::handlers::{label_json, labels_by_issue};
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::{Project, ProjectTeam};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::members::member_users;

/// The `404` of the milestone page for a milestone that is not among the project's live ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Status)]
#[status(404)]
pub enum NotFound {
    #[error("Milestone not found.")]
    Milestone,
}

/// The issues a project, milestone or cycle page and `cycles-get` list: PHP's cap (the one 500-issue
/// constant; `cycles::mcp::MAX_ISSUES` is this one).
pub const ISSUE_LIMIT: u64 = 500;

const PROJECT_NOT_FOUND: &str = "Project not found.";

/// A live project of the workspace: "Project not found." (404) for anything else, a project of
/// another workspace and a trashed one included (PHP's `resolveProject`).
pub async fn project_by_slug(ws: &CurrentWorkspace, slug: &str) -> laravel::Result<Project> {
    ws.query::<Project>()
        .filter(Project::slug.eq(slug))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!(PROJECT_NOT_FOUND)))
}

/// A project of the workspace, trashed or not (PHP's `resolveTrashedProject`: restore, force
/// delete and the trash page).
pub async fn trashed_or_live_project_by_slug(ws: &CurrentWorkspace, slug: &str) -> laravel::Result<Project> {
    // The caller names a project in the trash on purpose (restoring it, deleting it for good).
    ws.query_with_trashed::<Project>()
        .filter(Project::slug.eq(slug))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!(PROJECT_NOT_FOUND)))
}

/// The live project's row read again and locked (`FOR UPDATE`) until the caller's transaction ends:
/// the first statement of a project write. A project trashed or deleted since the handler read it is
/// PHP's "Project not found." (404), where `ws.lock` would refuse it as outside the workspace (403).
pub async fn lock_project(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Project> {
    ws.query::<Project>()
        .filter(Project::id.eq(project.id))
        .lock_for_update()
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!(PROJECT_NOT_FOUND)))
}

pub fn user_json(user: &User) -> Value {
    json!({ "id": user.id, "name": user.name, "email": user.email })
}

pub fn team_json(team: &Team) -> Value {
    json!({ "id": team.id, "name": team.name, "key": team.key, "color": team.color })
}

pub fn state_json(state: &WorkflowState) -> Value {
    json!({
        "id": state.id, "name": state.name, "type": state.kind, "color": state.color, "position": state.position,
    })
}

/// The project's teams, by id (PHP's `belongsToMany` load is unordered).
pub async fn teams_of(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Vec<Team>> {
    let ids = ws
        .query::<ProjectTeam>()
        .filter(ProjectTeam::project_id.eq(project.id))
        .pluck(ProjectTeam::team_id)
        .await?;
    teams_by_ids(ws, ids).await
}

pub async fn teams_by_ids(ws: &CurrentWorkspace, ids: Vec<u64>) -> laravel::Result<Vec<Team>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    ws.query::<Team>()
        .filter(Team::id.is_in(ids))
        .order_by(Team::id)
        .get()
        .await
}

/// The states of `team_ids`, grouped by name with the first by position standing for the group
/// (PHP's `->groupBy('name')->map(first)`), in the order the groups first appear.
pub async fn states_by_name(ws: &CurrentWorkspace, team_ids: Vec<u64>) -> laravel::Result<Vec<WorkflowState>> {
    if team_ids.is_empty() {
        return Ok(Vec::new());
    }
    let states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.is_in(team_ids))
        .order_by(WorkflowState::position)
        .order_by(WorkflowState::id)
        .get()
        .await?;
    let mut seen = HashSet::new();
    Ok(states
        .into_iter()
        .filter(|state| seen.insert(state.name.clone()))
        .collect())
}

/// The project's (or milestone's) issues as both pages list them: not archived, urgent first and
/// "no priority" last, newest update first, at most [`ISSUE_LIMIT`].
pub async fn page_issues(ws: &CurrentWorkspace, scope: laravel::db::Condition) -> laravel::Result<Vec<Issue>> {
    ws.query::<Issue>()
        .filter(scope & Issue::archived_at.is_null())
        .in_order_of(Issue::priority, [1_u8, 2, 3, 4, 0])
        .order_by(Issue::updated_at.desc())
        .order_by(Issue::id)
        .limit(ISSUE_LIMIT)
        .get()
        .await
}

/// An issue's row as the project and milestone pages show it, with everything read once for all of
/// `issues`: its team key, state, member assignee and labels. A state or label outside the workspace
/// (a corrupt row) is `null`/absent; so is an assignee who is no longer a member.
pub struct IssueRows {
    pub teams: HashMap<u64, Team>,
    pub states: HashMap<u64, WorkflowState>,
    pub assignees: HashMap<u64, User>,
    labels: HashMap<u64, Vec<crate::modules::teams::models::Label>>,
}

impl IssueRows {
    /// `known_teams` are teams the caller already read (the project's): only the issues' other
    /// teams are queried, and none when there are none.
    pub async fn load(ws: &CurrentWorkspace, issues: &[Issue], known_teams: &[Team]) -> laravel::Result<Self> {
        let missing: Vec<u64> = issues
            .iter()
            .map(|issue| issue.team_id)
            .filter(|id| !known_teams.iter().any(|team| team.id == *id))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let mut teams = known_teams.to_vec();
        teams.extend(teams_by_ids(ws, missing).await?);
        let state_ids: Vec<u64> = issues
            .iter()
            .map(|issue| issue.workflow_state_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let states = if state_ids.is_empty() {
            Vec::new()
        } else {
            ws.query::<WorkflowState>()
                .filter(WorkflowState::id.is_in(state_ids))
                .get()
                .await?
        };
        let assignees = member_users(ws, issues.iter().filter_map(|issue| issue.assignee_user_id)).await?;
        Ok(Self {
            teams: teams.into_iter().map(|team| (team.id, team)).collect(),
            states: states.into_iter().map(|state| (state.id, state)).collect(),
            assignees,
            labels: labels_by_issue(ws, issues).await?,
        })
    }

    pub fn assignee(&self, issue: &Issue) -> Option<&User> {
        issue.assignee_user_id.and_then(|id| self.assignees.get(&id))
    }

    pub fn state(&self, issue: &Issue) -> Option<&WorkflowState> {
        self.states.get(&issue.workflow_state_id)
    }

    pub fn json(&self, issue: &Issue) -> Value {
        let state = self.state(issue);
        json!({
            "id": issue.id,
            "identifier": format!("{}-{}", self.teams.get(&issue.team_id).map_or("?", |team| team.key.as_str()), issue.number),
            "title": issue.title,
            "priority": issue.priority,
            "state_name": state.map(|state| &state.name),
            "state": state.map(|state| json!({ "name": state.name, "type": state.kind, "color": state.color })),
            "assignee": self.assignee(issue).map(|user| json!({ "id": user.id, "name": user.name })),
            "labels": self.labels.get(&issue.id).map(|labels| labels.iter().map(label_json).collect::<Vec<_>>()).unwrap_or_default(),
            "updated_at": issue.updated_at.as_ref().map(iso8601),
        })
    }
}

/// One group of [`assignee_groups`].
pub struct AssigneeBucket<'a> {
    pub user: Option<&'a User>,
    pub total: u64,
    pub completed: u64,
}

/// The D46 leaver rule, the one place it is written (the project and milestone pages, the cycle page
/// and `cycles-get`): issues grouped by assignee, in the order the groups first appear in `all`.
/// `all` and `done` are `(assignee, issues)` pairs, of every issue and of the completed ones (one pair
/// per issue, or counted rows). An assignee is named only while a member (`members`, from
/// `member_users`); an issue of nobody or of someone who left counts in the single group whose `user`
/// is `None` ("Unassigned"), where PHP gives a leaver a group of their own, with their name.
pub fn assignee_groups<'a>(
    all: impl IntoIterator<Item = (Option<u64>, u64)>,
    done: impl IntoIterator<Item = (Option<u64>, u64)>,
    members: &'a HashMap<u64, User>,
) -> Vec<AssigneeBucket<'a>> {
    let named = |assignee: Option<u64>| assignee.filter(|id| members.contains_key(id));
    let mut at: HashMap<Option<u64>, usize> = HashMap::new();
    let mut groups: Vec<AssigneeBucket<'a>> = Vec::new();
    for (assignee, issues) in all {
        let key = named(assignee);
        let index = *at.entry(key).or_insert_with(|| {
            groups.push(AssigneeBucket {
                user: key.and_then(|id| members.get(&id)),
                total: 0,
                completed: 0,
            });
            groups.len() - 1
        });
        groups[index].total += issues;
    }
    for (assignee, issues) in done {
        if let Some(index) = at.get(&named(assignee)) {
            groups[*index].completed += issues;
        }
    }
    groups
}

/// [`assignee_groups`] of `issues`, biggest group first (ties keep the order the groups appeared):
/// the pages' order.
pub fn bucket_by_assignee<'a>(
    issues: &[Issue],
    members: &'a HashMap<u64, User>,
    completed: impl Fn(&Issue) -> bool,
) -> Vec<AssigneeBucket<'a>> {
    let mut buckets = assignee_groups(
        issues.iter().map(|issue| (issue.assignee_user_id, 1)),
        issues
            .iter()
            .filter(|issue| completed(issue))
            .map(|issue| (issue.assignee_user_id, 1)),
        members,
    );
    buckets.sort_by_key(|bucket| std::cmp::Reverse(bucket.total));
    buckets
}

/// [`bucket_by_assignee`] as the project pages render it.
pub fn assignee_buckets(issues: &[Issue], rows: &IssueRows) -> Vec<Value> {
    bucket_by_assignee(issues, &rows.assignees, |issue| {
        rows.state(issue).is_some_and(|state| state.kind == "completed")
    })
    .into_iter()
    .map(|bucket| {
        json!({
            "user": bucket.user.map(user_json),
            "total": bucket.total,
            "completed": bucket.completed,
            "percent": percent(bucket.completed, bucket.total),
        })
    })
    .collect()
}

/// `(int) round(done / total * 100)`, `0` for no issues.
pub fn percent(done: u64, total: u64) -> u64 {
    if total > 0 {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let percent = ((done as f64 / total as f64) * 100.0).round() as u64;
        percent
    } else {
        0
    }
}
