//! A package told as stories instead of a list of tasks. Whole stories come with all their tasks;
//! tasks picked one by one go under their story, saying how many of its tasks are in.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::coverage::Attachments;
use super::models::{FrozenStory, FrozenTask, Offer, OfferPackage, OfferPackageIssue, Snapshot};
use crate::core::workspace::Reads;
use crate::modules::issues::models::Issue;
use crate::modules::issues::tree::WorkTree;
use crate::modules::issues::work::Work;
use crate::modules::projects::models::Project;

/// What [`Contents`] is told from.
pub struct OfferWork {
    client_id: u64,
    /// The client's projects today.
    theirs: HashSet<u64>,
    work: Work,
    /// Archived issues included.
    all: Work,
    attachments: Attachments,
    by_package: HashMap<u64, Vec<u64>>,
}

impl OfferWork {
    pub async fn load(reads: &Reads, offer: &Offer, packages: &[OfferPackage]) -> laravel::Result<Self> {
        let rows = reads
            .query::<OfferPackageIssue>()
            .filter(OfferPackageIssue::offer_package_id.is_in(packages.iter().map(|p| p.id).collect::<Vec<_>>()))
            .order_by(OfferPackageIssue::id)
            .get()
            .await?;
        let mut projects = reads
            .query::<Project>()
            .filter(Project::client_id.eq(offer.client_id))
            .pluck(Project::id)
            .await?;
        let theirs = projects.iter().copied().collect();
        // A project may have left the client since.
        projects.extend(
            reads
                .query::<Issue>()
                .filter(Issue::id.is_in(rows.iter().map(|row| row.issue_id).collect::<Vec<_>>()))
                .pluck(Issue::project_id)
                .await?
                .into_iter()
                .flatten(),
        );
        projects.sort_unstable();
        projects.dedup();
        let mut by_package: HashMap<u64, Vec<u64>> = HashMap::new();
        for row in rows {
            by_package.entry(row.offer_package_id).or_default().push(row.issue_id);
        }
        Ok(Self {
            client_id: offer.client_id,
            theirs,
            work: Work::of_projects(reads, projects.clone()).await?,
            all: Work::with_archived(reads, projects).await?,
            attachments: Attachments::load(reads).await?,
            by_package,
        })
    }

    pub fn contents(&self) -> Contents<'_> {
        Contents {
            loaded: self,
            tree: self.work.tree(),
            all: self.all.tree(),
        }
    }
}

struct Story<'a> {
    issue: &'a Issue,
    area: Option<&'a str>,
    whole: bool,
    of: usize,
    tasks: Vec<&'a Issue>,
}

pub struct Contents<'a> {
    loaded: &'a OfferWork,
    tree: WorkTree<'a>,
    all: WorkTree<'a>,
}

impl<'a> Contents<'a> {
    pub fn work(&self) -> &'a Work {
        &self.loaded.work
    }

    pub fn tree(&self) -> &WorkTree<'a> {
        &self.tree
    }

    /// The issues put in the package that still exist, archived or not.
    pub fn attached(&self, package: &OfferPackage) -> Vec<&'a Issue> {
        self.loaded
            .by_package
            .get(&package.id)
            .into_iter()
            .flatten()
            .filter_map(|id| self.all.find(*id))
            .collect()
    }

    /// The tasks that tell how far the package is.
    pub fn leaves(&self, package: &OfferPackage) -> Vec<&'a Issue> {
        self.loaded
            .attachments
            .leaves(self.loaded.client_id, package.id, &self.tree)
    }

    /// Whether an issue can still be put in a package: it is in none, and neither is anything above
    /// or below it.
    pub fn taken(&self) -> HashSet<u64> {
        let attached: Vec<u64> = self
            .loaded
            .attachments
            .elsewhere(self.loaded.client_id, None)
            .into_keys()
            .collect();
        let mut taken: HashSet<u64> = attached.iter().copied().collect();
        taken.extend(self.all.below(&attached, &HashSet::new()).into_iter().map(|(id, _)| id));
        taken.extend(attached.iter().flat_map(|id| self.all.above(*id)));
        taken
    }

    fn told(&self, package: &OfferPackage) -> (Vec<Story<'a>>, Vec<&'a Issue>) {
        let elsewhere = self.elsewhere(package);
        let mut stories: Vec<Story<'a>> = Vec::new();
        let mut loose: Vec<&'a Issue> = Vec::new();
        for attached in self.attached(package) {
            // Archived work is out of the tree, but what was put in stays.
            let Some(issue) = self.tree.find(attached.id) else {
                push_new(&mut loose, attached);
                continue;
            };
            let mut left = vec![issue];
            while let Some(issue) = left.pop() {
                if issue.id != attached.id && elsewhere.contains(&issue.id) {
                    continue;
                }
                if self.tree.is_task(issue) {
                    match self.tree.parent(issue) {
                        Some(parent) => self.add(&mut stories, parent, &[issue], false),
                        None => push_new(&mut loose, issue),
                    }
                } else if self.tree.is_story(issue) {
                    let own: Vec<&Issue> = self
                        .tree
                        .children(issue)
                        .iter()
                        .copied()
                        .filter(|task| !elsewhere.contains(&task.id))
                        .collect();
                    self.add(&mut stories, issue, &own, true);
                } else {
                    left.extend(self.tree.children(issue).iter().rev().copied());
                }
            }
        }
        (stories, loose)
    }

    fn add(&self, stories: &mut Vec<Story<'a>>, issue: &'a Issue, tasks: &[&'a Issue], whole: bool) {
        let at = stories.iter().position(|story| story.issue.id == issue.id);
        let at = at.unwrap_or_else(|| {
            stories.push(Story {
                issue,
                area: self.tree.parent(issue).map(|area| area.title.as_str()),
                whole: false,
                of: self
                    .tree
                    .children(issue)
                    .iter()
                    .filter(|child| self.tree.is_task(child))
                    .count(),
                tasks: Vec::new(),
            });
            stories.len() - 1
        });
        stories[at].whole |= whole;
        for task in tasks {
            push_new(&mut stories[at].tasks, task);
        }
    }

    fn elsewhere(&self, package: &OfferPackage) -> HashSet<u64> {
        self.loaded
            .attachments
            .elsewhere(self.loaded.client_id, Some(package.id))
            .into_keys()
            .collect()
    }

    /// What the client will accept, as it reads today.
    pub fn freeze(&self, offer: &Offer, package: &OfferPackage, depends_on: Vec<u64>) -> Snapshot {
        let (stories, loose) = self.told(package);
        let tasks = |issues: &[&Issue]| {
            issues
                .iter()
                .map(|issue| FrozenTask {
                    id: issue.id,
                    title: issue.title.clone(),
                })
                .collect()
        };
        Snapshot {
            title: package.title.clone(),
            description: package.description.clone(),
            price_cents: package.price_cents,
            vat_rate: offer.vat_rate,
            lead_time_days: package.lead_time_days,
            depends_on,
            stories: stories
                .iter()
                .map(|story| FrozenStory {
                    id: story.issue.id,
                    title: story.issue.title.clone(),
                    summary: story.issue.client_summary.clone(),
                    area: story.area.map(str::to_owned),
                    whole: story.whole,
                    of: story.of,
                    tasks: tasks(&story.tasks),
                })
                .collect(),
            tasks: tasks(&loose),
        }
    }

    /// `{stories, tasks}` for the team, with what they can act on.
    pub fn for_team(&self, package: &OfferPackage) -> Value {
        let attached: HashSet<u64> = self.attached(package).iter().map(|issue| issue.id).collect();
        let row = |issue: &Issue| {
            json!({
                "id": issue.id,
                "identifier": self.work().identifier(issue),
                "title": issue.title,
                "state": self.work().state_json(issue),
                "attached": attached.contains(&issue.id),
            })
        };
        let (stories, loose) = self.told(package);
        let stories: Vec<Value> = stories
            .iter()
            .map(|story| {
                let mut told = row(story.issue);
                told["summary"] = json!(story.issue.client_summary);
                told["area"] = json!(story.area);
                told["whole"] = json!(story.whole);
                told["of"] = json!(story.of);
                told["can_include"] = json!(
                    !story.whole
                        && self.tree.is_story(story.issue)
                        && self
                            .loaded
                            .attachments
                            .conflicts(self.loaded.client_id, package.id, story.issue.id, &self.all)
                            .is_empty()
                );
                told["progress"] = json!(
                    self.work()
                        .progress(&self.measured(story.issue, &story.tasks, story.whole))
                );
                told["tasks"] = story.tasks.iter().map(|task| row(task)).collect();
                told
            })
            .collect();
        json!({ "stories": stories, "tasks": loose.iter().map(|issue| row(issue)).collect::<Vec<_>>() })
    }

    /// `{stories, tasks}` for the client of a sent offer: titles and summaries as they were frozen,
    /// progress as it goes. Work that is no longer in one of their projects tells nothing new.
    pub fn for_client(&self, package: &OfferPackage, frozen: &Snapshot) -> Value {
        let theirs = |issue: &Issue| issue.project_id.is_some_and(|id| self.loaded.theirs.contains(&id));
        let find = |id: u64| self.tree.find(id).filter(|issue| theirs(issue));
        let elsewhere = self.elsewhere(package);
        let task = |title: &str, issue: Option<&Issue>| json!({ "title": title, "state": issue.and_then(|issue| self.work().state_json(issue)) });
        let stories: Vec<Value> = frozen
            .stories
            .iter()
            .map(|story| {
                let mut tasks: Vec<Value> = Vec::new();
                let mut live: Vec<&Issue> = Vec::new();
                for known in &story.tasks {
                    let issue = find(known.id);
                    tasks.push(task(&known.title, issue));
                    live.extend(issue);
                }
                let issue = find(story.id);
                if let (true, Some(issue)) = (story.whole, issue) {
                    // Tasks added to the story after sending the offer.
                    let added = self.tree.children(issue).iter().copied().filter(|child| {
                        theirs(child)
                            && !elsewhere.contains(&child.id)
                            && !story.tasks.iter().any(|known| known.id == child.id)
                    });
                    for child in added {
                        tasks.push(task(&child.title, Some(child)));
                        live.push(child);
                    }
                }
                let mut measured = match issue {
                    Some(issue) => self.measured(issue, &live, story.whole),
                    None => live,
                };
                measured.retain(|issue| theirs(issue));
                json!({
                    "title": story.title,
                    "summary": story.summary,
                    "area": story.area,
                    "partial_of": (!story.whole && story.tasks.len() < story.of).then_some(story.of),
                    "progress": self.work().progress(&measured),
                    "status": self.work().status(&measured),
                    "tasks": tasks,
                })
            })
            .collect();
        let loose: Vec<Value> = frozen
            .tasks
            .iter()
            .map(|known| task(&known.title, find(known.id)))
            .collect();
        json!({ "stories": stories, "tasks": loose })
    }

    /// What counts for a story's progress here: whatever is at the bottom of the tasks shown, or the
    /// story itself while it has none.
    fn measured(&self, story: &'a Issue, tasks: &[&'a Issue], whole: bool) -> Vec<&'a Issue> {
        if tasks.is_empty() && whole {
            return vec![story];
        }
        let mut measured = Vec::new();
        for leaf in tasks.iter().flat_map(|task| self.tree.leaves(task)) {
            push_new(&mut measured, leaf);
        }
        measured
    }
}

fn push_new<'a>(issues: &mut Vec<&'a Issue>, issue: &'a Issue) {
    if !issues.iter().any(|known| known.id == issue.id) {
        issues.push(issue);
    }
}
