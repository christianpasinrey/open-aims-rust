//! The issues of some projects with what it takes to tell how far they are: for the client's portal
//! and for the offers, which read the same work through different doors.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::models::Issue;
use super::tree::{Progress, STORY_LABEL, WorkTree};
use crate::core::workspace::Reads;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};

pub struct Work {
    pub issues: Vec<Issue>,
    states: HashMap<u64, WorkflowState>,
    team_keys: HashMap<u64, String>,
    labelled_stories: HashSet<u64>,
}

impl Work {
    /// Of these projects, without what is archived, in the team's order.
    pub async fn of_projects(reads: &Reads, projects: Vec<u64>) -> laravel::Result<Self> {
        let issues = reads
            .query::<Issue>()
            .filter(Issue::project_id.is_in(projects) & Issue::archived_at.is_null())
            .order_by(Issue::sort_order)
            .order_by(Issue::number)
            .order_by(Issue::id)
            .get()
            .await?;
        Self::of(reads, issues).await
    }

    /// Archived issues too, for what depends on which work hangs from which.
    pub async fn with_archived(reads: &Reads, projects: Vec<u64>) -> laravel::Result<Self> {
        let issues = reads
            .query::<Issue>()
            .filter(Issue::project_id.is_in(projects))
            .order_by(Issue::id)
            .get()
            .await?;
        Self::of(reads, issues).await
    }

    async fn of(reads: &Reads, issues: Vec<Issue>) -> laravel::Result<Self> {
        let states = reads.query::<WorkflowState>().get().await?;
        let teams = reads.query::<Team>().get().await?;
        let story_labels = reads
            .query::<Label>()
            .filter(Label::name.eq(STORY_LABEL))
            .pluck(Label::id)
            .await?;
        let labelled_stories = reads
            .query::<IssueLabel>()
            .filter(IssueLabel::label_id.is_in(story_labels))
            .pluck(IssueLabel::issue_id)
            .await?;
        Ok(Self {
            issues,
            states: states.into_iter().map(|state| (state.id, state)).collect(),
            team_keys: teams.into_iter().map(|team| (team.id, team.key)).collect(),
            labelled_stories: labelled_stories.into_iter().collect(),
        })
    }

    pub fn tree(&self) -> WorkTree<'_> {
        WorkTree::new(&self.issues, self.labelled_stories.clone())
    }

    pub fn state(&self, issue: &Issue) -> Option<&WorkflowState> {
        self.states.get(&issue.workflow_state_id)
    }

    /// `{name, type, color}` of its state.
    pub fn state_json(&self, issue: &Issue) -> Option<Value> {
        self.state(issue)
            .map(|state| json!({ "name": state.name, "type": state.kind, "color": state.color }))
    }

    pub fn identifier(&self, issue: &Issue) -> String {
        let key = self.team_keys.get(&issue.team_id).map_or("ISSUE", String::as_str);
        format!("{key}-{}", issue.number)
    }

    pub fn progress(&self, leaves: &[&Issue]) -> Progress {
        Progress::of(self.kinds(leaves))
    }

    /// Said from the tasks, so it never contradicts the progress next to it. The portal tells
    /// `Terminada` from the rest.
    pub fn status(&self, leaves: &[&Issue]) -> &'static str {
        match self.progress(leaves) {
            Progress { total: 0, .. } => "Cancelada",
            Progress { total, completed, .. } if total == completed => "Terminada",
            Progress { completed: 1.., .. } => "En curso",
            _ if self.kinds(leaves).any(|kind| kind == "started") => "En curso",
            _ => "Sin empezar",
        }
    }

    pub fn kinds<'s>(&'s self, issues: &'s [&Issue]) -> impl Iterator<Item = &'s str> {
        issues
            .iter()
            .filter_map(|issue| self.state(issue))
            .map(|state| state.kind.as_str())
    }
}
