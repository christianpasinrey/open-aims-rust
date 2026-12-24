//! The only place that turns rows into what a client reads. A list of what is shown, on purpose: no
//! assignees, emails, estimates, plans, graphs, GitHub data or internal activity.

use laravel::time::civil::Date;
use laravel::time::tz::TimeZone;
use serde_json::{Value, json};

use crate::core::portal::{ClientPortal, PortalWork};
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::issues::tree::{Progress, WorkTree};
use crate::modules::teams::models::WorkflowState;

pub struct Presenter<'a> {
    pub work: &'a PortalWork,
    pub tree: WorkTree<'a>,
}

impl<'a> Presenter<'a> {
    pub fn new(work: &'a PortalWork) -> Self {
        Self {
            work,
            tree: WorkTree::new(&work.issues, work.labelled_stories.iter().copied().collect()),
        }
    }

    fn state_of(&self, issue: &Issue) -> Option<&WorkflowState> {
        self.work.states.get(&issue.workflow_state_id)
    }

    pub fn state(&self, issue: &Issue) -> Option<Value> {
        self.state_of(issue)
            .map(|state| json!({ "name": state.name, "type": state.kind, "color": state.color }))
    }

    pub fn identifier(&self, issue: &Issue) -> String {
        let key = self.work.team_keys.get(&issue.team_id).map_or("ISSUE", String::as_str);
        format!("{key}-{}", issue.number)
    }

    /// A task goes as its title and state only.
    pub fn summary(&self, issue: &Issue) -> Value {
        json!({
            "identifier": self.identifier(issue),
            "title": issue.title,
            "state": self.state(issue),
        })
    }

    pub fn progress(&self, leaves: &[&Issue]) -> Progress {
        Progress::of(
            leaves
                .iter()
                .filter_map(|issue| self.state_of(issue))
                .map(|state| state.kind.as_str()),
        )
    }

    /// A story or an epic: what was written for the client and how far it is.
    pub fn group(&self, issue: &'a Issue) -> Value {
        let leaves = self.tree.leaves(issue);
        let progress = self.progress(&leaves);
        let delivery = if self.tree.children(issue).is_empty() {
            None
        } else {
            self.delivery(issue, &progress)
        };
        json!({
            "identifier": self.identifier(issue),
            "title": issue.title,
            "summary": issue.client_summary,
            "status": self.status(&leaves, &progress),
            "progress": progress,
            "delivery": delivery.map(|(date, done)| json!({ "date": date.to_string(), "done": done })),
        })
    }

    /// Said from the tasks, so it never contradicts the progress next to it. The page tells
    /// `Terminada` from the rest.
    fn status(&self, leaves: &[&Issue], progress: &Progress) -> &'static str {
        let started = || {
            leaves
                .iter()
                .any(|issue| self.state_of(issue).is_some_and(|state| state.kind == "started"))
        };
        match progress {
            Progress { total: 0, .. } => "Cancelada",
            Progress { total, completed, .. } if total == completed => "Terminada",
            Progress { completed: 1.., .. } => "En curso",
            _ if started() => "En curso",
            _ => "Sin empezar",
        }
    }

    /// When an epic is due, or was finished. The dates of single tasks are the team's planning, and an
    /// epic with unfinished tasks is never finished.
    fn delivery(&self, epic: &Issue, progress: &Progress) -> Option<(Date, bool)> {
        let all_done = progress.completed == progress.total;
        match self.state_of(epic).map(|state| state.kind.as_str()) {
            Some("completed") if all_done => {
                let finished = epic.completed_at?;
                Some((finished.to_zoned_datetime(TimeZone::UTC).date(), true))
            }
            Some("completed" | "canceled") => None,
            _ if progress.total > 0 && all_done => None,
            _ => Some((epic.due_date?, false)),
        }
    }

    /// The tasks among `issues`.
    pub fn tasks(&self, issues: impl IntoIterator<Item = &'a Issue>) -> Vec<Value> {
        issues
            .into_iter()
            .filter(|issue| self.tree.is_task(issue))
            .map(|issue| self.summary(issue))
            .collect()
    }

    /// The stories among `issues`, each with its tasks.
    pub fn stories(&self, issues: impl IntoIterator<Item = &'a Issue>) -> Vec<Value> {
        issues
            .into_iter()
            .filter(|issue| self.tree.is_story(issue))
            .map(|issue| {
                let mut story = self.group(issue);
                story["tasks"] = json!(self.tasks(self.tree.children(issue).iter().copied()));
                story
            })
            .collect()
    }
}

/// The team goes by first name; the client's own people by their full name.
pub fn comment(portal: &ClientPortal, comment: &Comment, author: Option<&User>) -> Value {
    let from_client = author.is_some_and(|author| author.client_id.is_some());
    let name = author.map_or("", |author| author.name.as_str());
    json!({
        "id": comment.id,
        "body": comment.body,
        "author": if from_client { name } else { name.split(' ').next().unwrap_or_default() },
        "is_mine": portal.is_viewer(comment.user_id),
        "from_client": from_client,
        "created_at": comment.created_at.as_ref().map(iso8601),
    })
}
