//! The only place that turns rows into what a client reads. A list of what is shown, on purpose: no
//! assignees, emails, estimates, plans, graphs, GitHub data or internal activity.

use laravel::time::civil::Date;
use laravel::time::tz::TimeZone;
use serde_json::{Value, json};

use crate::core::portal::ClientPortal;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::issues::tree::{Progress, WorkTree};
use crate::modules::issues::work::Work;

pub struct Presenter<'a> {
    pub work: &'a Work,
    pub tree: WorkTree<'a>,
}

impl<'a> Presenter<'a> {
    pub fn new(work: &'a Work) -> Self {
        Self {
            work,
            tree: work.tree(),
        }
    }

    /// A task goes as its title and state only.
    pub fn summary(&self, issue: &Issue) -> Value {
        json!({
            "identifier": self.work.identifier(issue),
            "title": issue.title,
            "state": self.work.state_json(issue),
        })
    }

    /// A story or an epic: what was written for the client and how far it is.
    pub fn group(&self, issue: &'a Issue) -> Value {
        let leaves = self.tree.leaves(issue);
        let progress = self.work.progress(&leaves);
        let delivery = if self.tree.children(issue).is_empty() {
            None
        } else {
            self.delivery(issue, &progress)
        };
        json!({
            "identifier": self.work.identifier(issue),
            "title": issue.title,
            "summary": issue.client_summary,
            "status": self.work.status(&leaves),
            "progress": progress,
            "delivery": delivery.map(|(date, done)| json!({ "date": date.to_string(), "done": done })),
        })
    }

    /// When an epic is due, or was finished. The dates of single tasks are the team's planning, and an
    /// epic with unfinished tasks is never finished.
    fn delivery(&self, epic: &Issue, progress: &Progress) -> Option<(Date, bool)> {
        let all_done = progress.completed == progress.total;
        match self.work.state(epic).map(|state| state.kind.as_str()) {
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
