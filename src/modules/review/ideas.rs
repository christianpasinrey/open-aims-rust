//! What an agent proposes for a project and a person decides. An idea is an issue in its team's
//! triage with the label "Idea": accepted as a task it is to do, as a story it goes to the backlog,
//! and discarded it is cancelled with the reason, so it is not proposed again.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::model::Fill;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::core::text::slug;
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::issues::identifier::{IssueCall, gone_since_read};
use crate::modules::issues::mcp::labels_ensure::ensure_label;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::issues::states::first_state;
use crate::modules::issues::tree::{IDEA_LABEL, STORY_LABEL};
use crate::modules::issues::write::{IssueEdit, save_update};
use crate::modules::issues::{activity, comments};
use crate::modules::projects::lookup::teams_of;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::modules::workspaces::members::member_users;
use crate::palette;

/// Ideas a project may have waiting before somebody decides.
pub const MOST_PENDING: usize = 5;

/// How the idea is seen, or comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Task,
    Story,
}

impl Kind {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "tarea" => Some(Self::Task),
            "historia" => Some(Self::Story),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Task => "tarea",
            Self::Story => "historia",
        }
    }

    /// The last line of an idea's description says how it was proposed.
    fn suggested_as(self) -> String {
        match self {
            Self::Task => laravel::lang::get!("Proposed as a task."),
            Self::Story => laravel::lang::get!("Proposed as a user story."),
        }
    }
}

#[derive(Fill)]
#[fills(Issue)]
struct NewIdea {
    team_id: u64,
    project_id: Option<u64>,
    number: u64,
    title: String,
    description: Option<String>,
    workflow_state_id: u64,
    creator_user_id: u64,
}

/// The ideas of the workspace, or of one project, whatever was decided; newest first.
pub async fn all(ws: &CurrentWorkspace, project_id: Option<u64>) -> laravel::Result<Vec<Issue>> {
    let labels = ws
        .query::<Label>()
        .filter(Label::name.eq(IDEA_LABEL))
        .pluck(Label::id)
        .await?;
    let ids = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::label_id.is_in(labels))
        .pluck(IssueLabel::issue_id)
        .await?;
    let mut ideas = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(ids) & Issue::archived_at.is_null());
    if let Some(project_id) = project_id {
        ideas = ideas.filter(Issue::project_id.eq(project_id));
    }
    ideas.order_by(Issue::id.desc()).get().await
}

/// Why the idea cannot be proposed for the project.
pub async fn refusal(ws: &CurrentWorkspace, project: &Project, title: &str) -> laravel::Result<Option<String>> {
    let ideas = shown(ws, all(ws, Some(project.id)).await?).await?;
    if let Some(same) = ideas.iter().find(|idea| slug(&idea.title) == slug(title)) {
        return Ok(Some(laravel::lang::get!(
            "There is already an idea like it: :identifier (:status). Look at ideas-list before proposing.",
            identifier = same.identifier,
            status = same.status
        )));
    }
    if ideas.iter().filter(|idea| idea.is_pending()).count() >= MOST_PENDING {
        return Ok(Some(laravel::lang::get!(
            "This project already has :count ideas waiting for a decision. Wait until they are decided.",
            count = MOST_PENDING
        )));
    }
    Ok(None)
}

/// The team an idea for the project lands in: the one asked for, the project's only one, or the
/// workspace's only one. An error says which to choose from.
pub async fn team_for(
    ws: &CurrentWorkspace,
    project: &Project,
    key: Option<&str>,
) -> laravel::Result<Result<Team, String>> {
    if let Some(key) = key.map(str::trim).filter(|key| !key.is_empty()) {
        let team = ws
            .query::<Team>()
            .filter(Team::key.eq(key.to_uppercase()))
            .first()
            .await?;
        return Ok(team.ok_or_else(|| laravel::lang::get!("There is no team with the key :key.", key = key)));
    }
    let mut teams = teams_of(ws, project).await?;
    if teams.is_empty() {
        teams = ws.query::<Team>().order_by(Team::id).get().await?;
    }
    if teams.len() == 1 {
        return Ok(Ok(teams.remove(0)));
    }
    let keys: Vec<&str> = teams.iter().map(|team| team.key.as_str()).collect();
    Ok(Err(laravel::lang::get!(
        "Pass team_key: the project has several teams (:keys).",
        keys = keys.join(", ")
    )))
}

pub async fn propose(
    ws: &CurrentWorkspace,
    project: &Project,
    team: &Team,
    title: &str,
    why: &str,
    kind: Kind,
) -> laravel::Result<Issue> {
    let state = match first_state(ws, team.id, "triage").await? {
        Some(state) => state,
        None => match first_state(ws, team.id, "backlog").await? {
            Some(state) => state,
            None => {
                ws.query::<WorkflowState>()
                    .filter(WorkflowState::team_id.eq(team.id))
                    .order_by(WorkflowState::position)
                    .first_or_fail()
                    .await?
            }
        },
    };
    db::transaction_with_attempts(3, async |_| {
        let label = Box::pin(ensure_label(ws, team, IDEA_LABEL, palette::STORY)).await?;
        let number = ws.increment(&*team, Team::issue_counter).await?;
        let issue = ws
            .create(NewIdea {
                team_id: team.id,
                project_id: Some(project.id),
                number,
                title: title.to_owned(),
                description: Some(format!("{why}\n\n{}", kind.suggested_as())),
                workflow_state_id: state.id,
                creator_user_id: ws.user_id(),
            })
            .await?;
        ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
            .attach(&[label.id])
            .await?;
        Box::pin(activity::created(ws, &issue, Some(ws.user_id()))).await?;
        Ok(issue)
    })
    .await
}

/// Takes the idea in. `false` when it is not an idea waiting for a decision.
pub async fn accept(ws: &CurrentWorkspace, issue: &Issue, by: &User, kind: Kind) -> laravel::Result<bool> {
    let (state, body) = match kind {
        Kind::Task => (
            "unstarted",
            laravel::lang::get!(":name accepts the idea as a task: it is now to do.", name = by.name),
        ),
        Kind::Story => (
            "backlog",
            laravel::lang::get!(
                ":name accepts the idea as a user story: it goes to the backlog.",
                name = by.name
            ),
        ),
    };
    decide(ws, issue, state, (kind == Kind::Story).then_some(STORY_LABEL), body).await
}

/// Turns the idea down. `false` when it is not an idea waiting for a decision.
pub async fn discard(ws: &CurrentWorkspace, issue: &Issue, by: &User, reason: Option<&str>) -> laravel::Result<bool> {
    let body = match reason.map(str::trim).filter(|reason| !reason.is_empty()) {
        Some(reason) => laravel::lang::get!("Idea discarded by :name: :reason", name = by.name, reason = reason),
        None => laravel::lang::get!("Idea discarded by :name.", name = by.name),
    };
    decide(ws, issue, "canceled", None, body).await
}

async fn decide(
    ws: &CurrentWorkspace,
    issue: &Issue,
    kind: &str,
    label: Option<&str>,
    body: String,
) -> laravel::Result<bool> {
    let state = first_state(ws, issue.team_id, kind).await?;
    let team = ws
        .query::<Team>()
        .filter(Team::id.eq(issue.team_id))
        .first_or_fail()
        .await?;
    db::transaction_with_attempts(3, async |_| {
        let label = match label {
            Some(name) => Some(Box::pin(ensure_label(ws, &team, name, palette::STORY)).await?.id),
            None => None,
        };
        let issue = ws
            .lock(issue)
            .await
            .map_err(|error| gone_since_read(IssueCall::Row, error))?;
        if !is_pending(ws, &issue).await? {
            return Ok(false);
        }
        comments::internal(ws, issue.id, body.clone()).await?;
        let labels = match label {
            Some(label) => {
                let mut ids = ws
                    .query::<IssueLabel>()
                    .filter(IssueLabel::issue_id.eq(issue.id))
                    .pluck(IssueLabel::label_id)
                    .await?;
                ids.push(label);
                Some(ids)
            }
            None => None,
        };
        let edit = IssueEdit {
            workflow_state_id: state
                .as_ref()
                .map_or(Sometimes::Missing, |state| Sometimes::Present(state.id)),
            ..IssueEdit::default()
        };
        Box::pin(save_update(ws, &issue, edit, state.as_ref(), labels.as_deref())).await?;
        Ok(true)
    })
    .await
}

/// Whether the issue is an idea nobody has decided.
pub async fn is_pending(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<bool> {
    let in_triage = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.eq(issue.workflow_state_id) & WorkflowState::kind.eq("triage"))
        .exists()
        .await?;
    Ok(in_triage && labels_of(ws, vec![issue.id], IDEA_LABEL).await?.contains(&issue.id))
}

/// Which of the issues have a label called `name`.
async fn labels_of(ws: &CurrentWorkspace, issue_ids: Vec<u64>, name: &str) -> laravel::Result<HashSet<u64>> {
    let labels = ws
        .query::<Label>()
        .filter(Label::name.eq(name))
        .pluck(Label::id)
        .await?;
    Ok(ws
        .query::<IssueLabel>()
        .filter(IssueLabel::issue_id.is_in(issue_ids) & IssueLabel::label_id.is_in(labels))
        .pluck(IssueLabel::issue_id)
        .await?
        .into_iter()
        .collect())
}

/// An idea with what was decided, as the page and the tools show it.
pub struct Idea {
    pub identifier: String,
    pub title: String,
    why: String,
    suggested: Kind,
    /// pendiente | tarea | historia | descartada
    pub status: &'static str,
    discard_reason: Option<String>,
    project: Option<String>,
    proposed_by: Option<User>,
    since: Option<String>,
}

impl Idea {
    pub fn is_pending(&self) -> bool {
        self.status == "pendiente"
    }

    /// `why` cut at so many characters.
    pub fn json(&self, longest_why: usize) -> Value {
        json!({
            "identifier": self.identifier,
            "title": self.title,
            "why": self.why.chars().take(longest_why).collect::<String>(),
            "suggested": self.suggested.name(),
            "status": self.status,
            "discard_reason": self.discard_reason,
            "project": self.project,
            "proposed_by": self.proposed_by.as_ref().map(|user| &user.name),
            "proposed_by_agent": self.proposed_by.as_ref().is_some_and(|user| user.is_agent),
            "since": self.since,
        })
    }
}

/// The ideas in the order given.
pub async fn shown(ws: &CurrentWorkspace, issues: Vec<Issue>) -> laravel::Result<Vec<Idea>> {
    let ids: Vec<u64> = issues.iter().map(|issue| issue.id).collect();
    let kinds: HashMap<u64, String> = ws
        .query::<WorkflowState>()
        .get()
        .await?
        .into_iter()
        .map(|state| (state.id, state.kind))
        .collect();
    let teams: HashMap<u64, String> = ws
        .query::<Team>()
        .get()
        .await?
        .into_iter()
        .map(|team| (team.id, team.key))
        .collect();
    let projects: HashMap<u64, String> = ws
        .query::<Project>()
        .filter(Project::id.is_in(issues.iter().filter_map(|issue| issue.project_id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|project| (project.id, project.name))
        .collect();
    let people = member_users(ws, issues.iter().map(|issue| issue.creator_user_id)).await?;
    let stories = labels_of(ws, ids, STORY_LABEL).await?;
    let discarded = laravel::lang::get!("Idea discarded by :name.", name = "");
    let discarded = discarded.trim_end_matches(['.', ' ']);
    let mut reasons: HashMap<u64, String> = HashMap::new();
    let turned_down = issues
        .iter()
        .filter(|issue| {
            kinds
                .get(&issue.workflow_state_id)
                .is_some_and(|kind| kind == "canceled")
        })
        .map(|issue| issue.id);
    for comment in ws
        .query::<Comment>()
        .filter(Comment::issue_id.is_in(turned_down.collect::<Vec<_>>()))
        .order_by(Comment::id)
        .get()
        .await?
    {
        if comment.body.starts_with(discarded)
            && let Some((_, reason)) = comment.body.split_once(": ")
        {
            reasons.insert(comment.issue_id, reason.to_owned());
        }
    }

    Ok(issues
        .into_iter()
        .map(|issue| {
            let description = issue.description.unwrap_or_default();
            let as_story = Kind::Story.suggested_as();
            let suggested = if description.contains(&as_story) {
                Kind::Story
            } else {
                Kind::Task
            };
            Idea {
                identifier: format!(
                    "{}-{}",
                    teams.get(&issue.team_id).map_or("ISSUE", String::as_str),
                    issue.number
                ),
                why: description
                    .replace(&as_story, "")
                    .replace(&Kind::Task.suggested_as(), "")
                    .trim()
                    .to_owned(),
                suggested,
                status: match kinds.get(&issue.workflow_state_id).map_or("", String::as_str) {
                    "triage" => "pendiente",
                    "canceled" => "descartada",
                    _ if stories.contains(&issue.id) => Kind::Story.name(),
                    _ => Kind::Task.name(),
                },
                discard_reason: reasons.remove(&issue.id),
                project: issue.project_id.and_then(|id| projects.get(&id)).cloned(),
                proposed_by: people.get(&issue.creator_user_id).cloned(),
                since: issue.created_at.as_ref().map(iso8601),
                title: issue.title,
            }
        })
        .collect())
}

/// Tells where the idea went; `None` is a discard.
pub fn outcome(kind: Option<Kind>, identifier: &str) -> String {
    match kind {
        Some(Kind::Task) => laravel::lang::get!(":identifier comes in as a task, to do.", identifier = identifier),
        Some(Kind::Story) => laravel::lang::get!(
            ":identifier comes in as a user story, in the backlog.",
            identifier = identifier
        ),
        None => laravel::lang::get!(":identifier discarded.", identifier = identifier),
    }
}
