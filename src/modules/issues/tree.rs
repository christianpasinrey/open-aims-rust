//! How work is structured, read from `parent_issue_id` alone (the fork's `WorkTree`): an epic or area
//! has stories below, a story has tasks below or the label "Historia", and a task has nothing below.
//! Nobody classifies anything: hanging a story from an epic of plain tasks makes it an area.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::modules::issues::models::Issue;

/// The label that makes a story of an issue with nothing below it yet.
pub const STORY_LABEL: &str = "Historia";
/// The label of what an agent proposed and nobody asked for.
pub const IDEA_LABEL: &str = "Idea";

/// The issues of a page, in its order. A child counts only inside its parent's project.
pub struct WorkTree<'a> {
    issues: &'a [Issue],
    by_id: HashMap<u64, &'a Issue>,
    parents: HashMap<u64, &'a Issue>,
    children: HashMap<u64, Vec<&'a Issue>>,
    labelled_stories: HashSet<u64>,
}

impl<'a> WorkTree<'a> {
    pub fn new(issues: &'a [Issue], labelled_stories: HashSet<u64>) -> Self {
        let by_id: HashMap<u64, &'a Issue> = issues.iter().map(|issue| (issue.id, issue)).collect();
        let mut parents: HashMap<u64, &Issue> = issues
            .iter()
            .filter_map(|issue| {
                let parent = by_id.get(&issue.parent_issue_id?).copied()?;
                (parent.project_id == issue.project_id).then_some((issue.id, parent))
            })
            .collect();
        break_loops(issues, &mut parents);
        let mut children: HashMap<u64, Vec<&Issue>> = HashMap::new();
        for issue in issues {
            if let Some(parent) = parents.get(&issue.id) {
                children.entry(parent.id).or_default().push(issue);
            }
        }

        Self {
            issues,
            by_id,
            parents,
            children,
            labelled_stories,
        }
    }

    pub fn parent(&self, issue: &Issue) -> Option<&'a Issue> {
        self.parents.get(&issue.id).copied()
    }

    pub fn children(&self, issue: &Issue) -> &[&'a Issue] {
        self.children.get(&issue.id).map_or(&[], Vec::as_slice)
    }

    pub fn find(&self, id: u64) -> Option<&'a Issue> {
        self.by_id.get(&id).copied()
    }

    /// What `id` hangs from, the closest first.
    pub fn above(&self, id: u64) -> Vec<u64> {
        std::iter::successors(self.parents.get(&id), |issue| self.parents.get(&issue.id))
            .map(|issue| issue.id)
            .collect()
    }

    /// Everything below `ids`, each with its parent; not the branches that start at `stop_at`, nor
    /// the variants: they are trials of an issue, not work of their own.
    pub fn below(&self, ids: &[u64], stop_at: &HashSet<u64>) -> Vec<(u64, u64)> {
        let mut seen: HashSet<u64> = ids.iter().copied().collect();
        let mut left: Vec<u64> = seen.iter().copied().collect();
        let mut below = Vec::new();
        while let Some(parent) = left.pop() {
            for child in self.children.get(&parent).into_iter().flatten().filter(is_work) {
                if !stop_at.contains(&child.id) && seen.insert(child.id) {
                    below.push((child.id, parent));
                    left.push(child.id);
                }
            }
        }
        below
    }

    /// The issues that hang from nothing here.
    pub fn roots(&self) -> impl Iterator<Item = &'a Issue> {
        self.issues.iter().filter(|issue| self.parent(issue).is_none())
    }

    pub fn is_task(&self, issue: &Issue) -> bool {
        self.children(issue).is_empty() && !self.labelled_stories.contains(&issue.id)
    }

    pub fn is_story(&self, issue: &Issue) -> bool {
        !self.is_task(issue) && !self.is_area(issue)
    }

    /// Every epic with stories, those inside another one too.
    pub fn areas(&self) -> impl Iterator<Item = &'a Issue> {
        self.issues.iter().filter(|issue| self.is_area(issue))
    }

    /// The work that measures progress: what has nothing below. A story without tasks measures itself.
    pub fn all_leaves(&self) -> Vec<&'a Issue> {
        self.issues
            .iter()
            .filter(|issue| self.children(issue).is_empty())
            .collect()
    }

    /// [`all_leaves`](Self::all_leaves) of `issue`: itself when nothing hangs from it.
    pub fn leaves(&self, issue: &'a Issue) -> Vec<&'a Issue> {
        let mut leaves = Vec::new();
        let mut left = vec![issue];
        while let Some(issue) = left.pop() {
            let above = left.len();
            left.extend(self.children(issue).iter().rev().filter(is_work).copied());
            if left.len() == above {
                leaves.push(issue);
            }
        }
        leaves
    }

    pub fn is_area(&self, issue: &Issue) -> bool {
        self.children(issue).iter().any(|child| !self.is_task(child))
    }
}

fn is_work(issue: &&&Issue) -> bool {
    issue.variant_label.is_none()
}

/// Finished over not cancelled. Rounded down: 100 % means all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub total: usize,
    pub completed: usize,
    pub percent: usize,
}

impl Progress {
    /// Of issues with these types of state.
    pub fn of<'s>(kinds: impl Iterator<Item = &'s str>) -> Self {
        let (mut total, mut completed) = (0, 0);
        for kind in kinds.filter(|kind| *kind != "canceled") {
            total += 1;
            completed += usize::from(kind == "completed");
        }
        Self {
            total,
            completed,
            percent: (completed * 100).checked_div(total).unwrap_or(0),
        }
    }
}

/// Data older than the check on parents can hold a loop: one of its links is dropped, so every issue
/// still hangs from a root. Each issue is walked once.
fn break_loops(issues: &[Issue], parents: &mut HashMap<u64, &Issue>) {
    // The issue whose walk up reached each one.
    let mut reached_from: HashMap<u64, u64> = HashMap::new();
    for issue in issues {
        let mut at = issue.id;
        while !reached_from.contains_key(&at) {
            reached_from.insert(at, issue.id);
            let Some(above) = parents.get(&at).map(|parent| parent.id) else {
                break;
            };
            if reached_from.get(&above) == Some(&issue.id) {
                parents.remove(&at);
                break;
            }
            at = above;
        }
    }
}
