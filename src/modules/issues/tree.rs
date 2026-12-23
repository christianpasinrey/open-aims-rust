//! How work is structured, read from `parent_issue_id` alone (the fork's `WorkTree`): an epic or area
//! has stories below, a story has tasks below or the label "Historia", and a task has nothing below.
//! Nobody classifies anything: hanging a story from an epic of plain tasks makes it an area.

use std::collections::{HashMap, HashSet};

use crate::modules::issues::models::Issue;

/// The label that makes a story of an issue with nothing below it yet.
pub const STORY_LABEL: &str = "Historia";

/// The issues of a page, in its order. A child counts only inside its parent's project.
pub struct WorkTree<'a> {
    issues: &'a [Issue],
    parents: HashMap<u64, &'a Issue>,
    children: HashMap<u64, Vec<&'a Issue>>,
    labelled_stories: HashSet<u64>,
}

impl<'a> WorkTree<'a> {
    pub fn new(issues: &'a [Issue], labelled_stories: HashSet<u64>) -> Self {
        let by_id: HashMap<u64, &Issue> = issues.iter().map(|issue| (issue.id, issue)).collect();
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

    /// The issues that hang from nothing here.
    pub fn roots(&self) -> impl Iterator<Item = &'a Issue> {
        self.issues.iter().filter(|issue| self.parent(issue).is_none())
    }

    pub fn is_task(&self, issue: &Issue) -> bool {
        self.children(issue).is_empty() && !self.labelled_stories.contains(&issue.id)
    }

    pub fn is_area(&self, issue: &Issue) -> bool {
        self.children(issue).iter().any(|child| !self.is_task(child))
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
