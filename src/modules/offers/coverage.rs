//! Which work a package takes in. Putting a story (or an epic) in a package puts everything below it
//! there too, also tasks added later. When a task ends up under two packages, the closest one wins:
//! its own before its story's.

use std::collections::{HashMap, HashSet};

use super::models::{Offer, OfferPackage, OfferPackageIssue, REJECTED};
use crate::core::workspace::Reads;
use crate::modules::issues::models::Issue;
use crate::modules::issues::tree::WorkTree;

struct Live {
    client_id: u64,
    title: String,
}

/// What was put in every package that is not rejected.
pub struct Attachments {
    packages: HashMap<u64, Live>,
    rows: Vec<(u64, u64)>,
}

impl Attachments {
    pub async fn load(reads: &Reads) -> laravel::Result<Self> {
        let clients: HashMap<u64, u64> = reads
            .query::<Offer>()
            .get()
            .await?
            .into_iter()
            .map(|offer| (offer.id, offer.client_id))
            .collect();
        let packages: HashMap<u64, Live> = reads
            .query::<OfferPackage>()
            .filter(OfferPackage::status.ne(REJECTED))
            .get()
            .await?
            .into_iter()
            .filter_map(|package| {
                let live = Live {
                    client_id: *clients.get(&package.offer_id)?,
                    title: package.title,
                };
                Some((package.id, live))
            })
            .collect();
        let rows = reads
            .query::<OfferPackageIssue>()
            .filter(OfferPackageIssue::offer_package_id.is_in(packages.keys().copied().collect::<Vec<_>>()))
            .order_by(OfferPackageIssue::id)
            .get()
            .await?
            .into_iter()
            .map(|row| (row.offer_package_id, row.issue_id))
            .collect();
        Ok(Self { packages, rows })
    }

    /// The issues in the client's packages, `except` one, with the title of their package.
    pub fn elsewhere(&self, client_id: u64, except: Option<u64>) -> HashMap<u64, &str> {
        self.rows
            .iter()
            .filter(|(package, _)| Some(*package) != except)
            .filter_map(|(package, issue)| {
                let live = self.packages.get(package)?;
                (live.client_id == client_id).then_some((*issue, live.title.as_str()))
            })
            .collect()
    }

    /// The packages `issue` is in, by itself or through the closest one above it.
    pub fn packages_of(&self, issue: &Issue, tree: &WorkTree<'_>) -> Vec<u64> {
        [issue.id]
            .into_iter()
            .chain(tree.above(issue.id))
            .map(|id| {
                self.rows
                    .iter()
                    .filter(|(_, attached)| *attached == id)
                    .map(|(package, _)| *package)
                    .collect::<Vec<_>>()
            })
            .find(|packages| !packages.is_empty())
            .unwrap_or_default()
    }

    /// The other packages of the client that already have `issue`, something below it or something
    /// above it.
    pub fn conflicts(&self, client_id: u64, package_id: u64, issue: u64, tree: &WorkTree<'_>) -> Vec<&str> {
        let elsewhere = self.elsewhere(client_id, Some(package_id));
        let mut titles: Vec<&str> = [issue]
            .into_iter()
            .chain(tree.below(&[issue], &HashSet::new()).into_iter().map(|(id, _)| id))
            .chain(tree.above(issue))
            .filter_map(|id| elsewhere.get(&id).copied())
            .collect();
        titles.sort_unstable();
        titles.dedup();
        titles
    }

    /// The tasks that tell how far a package is: those with nothing below.
    pub fn leaves<'a>(&self, client_id: u64, package_id: u64, tree: &WorkTree<'a>) -> Vec<&'a Issue> {
        let attached: Vec<u64> = self
            .rows
            .iter()
            .filter(|(package, issue)| *package == package_id && tree.find(*issue).is_some())
            .map(|(_, issue)| *issue)
            .collect();
        let elsewhere = self.elsewhere(client_id, Some(package_id)).into_keys().collect();
        let below = tree.below(&attached, &elsewhere);
        let parents: HashSet<u64> = below.iter().map(|(_, parent)| *parent).collect();
        let mut seen = HashSet::new();
        attached
            .into_iter()
            .chain(below.into_iter().map(|(id, _)| id))
            .filter(|id| !parents.contains(id) && seen.insert(*id))
            .filter_map(|id| tree.find(id))
            .collect()
    }
}

/// `issues` without those already inside another one of the list: with the whole story in, its tasks
/// need not be listed.
pub fn compact(issues: &[u64], tree: &WorkTree<'_>) -> Vec<u64> {
    let listed: HashSet<u64> = issues.iter().copied().collect();
    let mut seen = HashSet::new();
    issues
        .iter()
        .copied()
        .filter(|id| seen.insert(*id) && !tree.above(*id).iter().any(|above| listed.contains(above)))
        .collect()
}
