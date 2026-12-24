//! The development plan: which accepted packages can be developed, and in what order.
//!
//! A package is blocked while one it needs is not accepted or not done, and done when every task in
//! it is completed or canceled. What a package needs goes before it; then the team's own order; then
//! the offers'.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::Fill;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use super::coverage::Attachments;
use super::lookup::NOT_ALLOWED;
use super::models::{
    ACCEPTED, Offer, OfferPackage, OfferPackageDependency, OfferPackageIssue, PENDING, REJECTED, SENT,
};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::clients::models::Client;
use crate::modules::issues::models::Issue;
use crate::modules::issues::tree::WorkTree;
use crate::modules::issues::work::Work;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Done,
    Blocked,
    InProgress,
    Ready,
}

#[derive(Clone, Copy, Debug, Default)]
struct Counted {
    total: usize,
    completed: usize,
    started: usize,
    canceled: usize,
}

impl Counted {
    fn is_done(self) -> bool {
        self.total > 0 && self.completed + self.canceled == self.total
    }
}

/// An accepted package in the plan.
pub struct Planned<'a> {
    pub package: &'a OfferPackage,
    pub offer: &'a Offer,
    pub status: PlanStatus,
    pub blocked_by: Vec<&'a OfferPackage>,
    pub total: usize,
    pub completed: usize,
}

pub struct DevelopmentPlan {
    offers: HashMap<u64, Offer>,
    packages: HashMap<u64, OfferPackage>,
    needs: HashMap<u64, Vec<u64>>,
    attachments: Attachments,
    work: Work,
}

impl DevelopmentPlan {
    /// `None` when no package is accepted: then nothing is planned and nothing blocked. `issues` are
    /// issues the caller will ask about.
    pub async fn load(ws: &CurrentWorkspace, issues: &[Issue]) -> laravel::Result<Option<Self>> {
        if !ws
            .query::<OfferPackage>()
            .filter(OfferPackage::status.eq(ACCEPTED))
            .exists()
            .await?
        {
            return Ok(None);
        }
        let packages = ws.query::<OfferPackage>().get().await?;
        let mut needs: HashMap<u64, Vec<u64>> = HashMap::new();
        for need in ws
            .query::<OfferPackageDependency>()
            .order_by(OfferPackageDependency::id)
            .get()
            .await?
        {
            needs
                .entry(need.offer_package_id)
                .or_default()
                .push(need.depends_on_package_id);
        }
        let attached = ws
            .query::<OfferPackageIssue>()
            .pluck(OfferPackageIssue::issue_id)
            .await?;
        let mut projects: Vec<u64> = ws
            .query::<Issue>()
            .filter(Issue::id.is_in(attached))
            .pluck(Issue::project_id)
            .await?
            .into_iter()
            .chain(issues.iter().map(|issue| issue.project_id))
            .flatten()
            .collect();
        projects.sort_unstable();
        projects.dedup();
        Ok(Some(Self {
            offers: ws
                .query::<Offer>()
                .get()
                .await?
                .into_iter()
                .map(|offer| (offer.id, offer))
                .collect(),
            packages: packages.into_iter().map(|package| (package.id, package)).collect(),
            needs,
            attachments: Attachments::load(&ws.reads()).await?,
            work: Work::with_archived(&ws.reads(), projects).await?,
        }))
    }

    fn counted(&self, package: &OfferPackage, tree: &WorkTree<'_>) -> Counted {
        let Some(offer) = self.offers.get(&package.offer_id) else {
            return Counted::default();
        };
        let mut counted = Counted::default();
        let leaves = self.attachments.leaves(offer.client_id, package.id, tree);
        for kind in self.work.kinds(&leaves) {
            counted.total += 1;
            match kind {
                "completed" => counted.completed += 1,
                "started" => counted.started += 1,
                "canceled" => counted.canceled += 1,
                _ => {}
            }
        }
        counted
    }

    /// The packages `package` needs that are not accepted or not done.
    fn blockers<'a>(&'a self, package: &OfferPackage, tree: &WorkTree<'_>) -> Vec<&'a OfferPackage> {
        self.needs
            .get(&package.id)
            .into_iter()
            .flatten()
            .filter_map(|id| self.packages.get(id))
            .filter(|needed| needed.status != ACCEPTED || !self.counted(needed, tree).is_done())
            .collect()
    }

    /// The package that keeps `issue` from being worked on: one that its accepted package needs.
    pub fn blocker_of(&self, issue: &Issue) -> Option<&OfferPackage> {
        let tree = self.work.tree();
        self.attachments
            .packages_of(issue, &tree)
            .into_iter()
            .filter_map(|id| self.packages.get(&id))
            .filter(|package| package.status == ACCEPTED)
            .find_map(|package| self.blockers(package, &tree).into_iter().next())
    }

    /// The accepted packages in the order to develop them.
    pub fn ordered(&self) -> Vec<Planned<'_>> {
        let tree = self.work.tree();
        let mut left: Vec<Planned<'_>> = self
            .packages
            .values()
            .filter(|package| package.status == ACCEPTED)
            .filter_map(|package| {
                let counted = self.counted(package, &tree);
                let blocked_by = self.blockers(package, &tree);
                let status = if counted.is_done() {
                    PlanStatus::Done
                } else if !blocked_by.is_empty() {
                    PlanStatus::Blocked
                } else if counted.started + counted.completed > 0 {
                    PlanStatus::InProgress
                } else {
                    PlanStatus::Ready
                };
                Some(Planned {
                    package,
                    offer: self.offers.get(&package.offer_id)?,
                    status,
                    blocked_by,
                    total: counted.total,
                    completed: counted.completed,
                })
            })
            .collect();
        left.sort_by(|a, b| {
            let rank = |row: &Planned<'_>| {
                (
                    row.package.dev_priority.unwrap_or(u32::MAX),
                    row.offer.number.clone(),
                    row.package.position,
                    row.package.id,
                )
            };
            rank(a).cmp(&rank(b))
        });

        let mut waiting: HashSet<u64> = left.iter().map(|row| row.package.id).collect();
        let mut ordered = Vec::with_capacity(left.len());
        while !left.is_empty() {
            let next = left
                .iter()
                .position(|row| {
                    !self
                        .needs
                        .get(&row.package.id)
                        .is_some_and(|needs| needs.iter().any(|id| waiting.contains(id)))
                })
                // Saving refuses loops; one that got in must not hang the page.
                .unwrap_or(0);
            let row = left.remove(next);
            waiting.remove(&row.package.id);
            ordered.push(row);
        }
        ordered
    }

    pub fn needs(&self, package: &OfferPackage) -> &[u64] {
        self.needs.get(&package.id).map_or(&[], Vec::as_slice)
    }
}

/// Packages of sent offers by decision, and what they add up to.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Summary {
    pub pending: u64,
    pub accepted: u64,
    pub rejected: u64,
    pub accepted_cents: u64,
    pub pending_cents: u64,
}

pub async fn summary(ws: &CurrentWorkspace) -> laravel::Result<Summary> {
    let sent = ws
        .query::<Offer>()
        .filter(Offer::status.eq(SENT))
        .pluck(Offer::id)
        .await?;
    let mut summary = Summary::default();
    for package in ws
        .query::<OfferPackage>()
        .filter(OfferPackage::offer_id.is_in(sent))
        .get()
        .await?
    {
        match package.status.as_str() {
            PENDING => {
                summary.pending += 1;
                summary.pending_cents += package.price_cents;
            }
            ACCEPTED => {
                summary.accepted += 1;
                summary.accepted_cents += package.price_cents;
            }
            REJECTED => summary.rejected += 1,
            _ => {}
        }
    }
    Ok(summary)
}

pub async fn index(ws: CurrentWorkspace) -> laravel::Result<Page> {
    let clients: HashMap<u64, Client> = ws
        .query::<Client>()
        .get()
        .await?
        .into_iter()
        .map(|client| (client.id, client))
        .collect();
    let plan = DevelopmentPlan::load(&ws, &[]).await?;
    let packages: Vec<Value> = plan
        .iter()
        .flat_map(|plan| plan.ordered().into_iter().map(move |row| (plan, row)))
        .map(|(plan, row)| {
            json!({
                "id": row.package.id,
                "title": row.package.title,
                "price_cents": row.package.price_cents,
                "lead_time_days": row.package.lead_time_days,
                "dev_priority": row.package.dev_priority,
                "position": row.package.position,
                "offer": { "id": row.offer.id, "number": row.offer.number, "title": row.offer.title },
                "client": clients.get(&row.offer.client_id).map(|client| client.display_name()),
                "status": row.status,
                "blocked_by": row.blocked_by.iter().map(|package| json!({
                    "id": package.id, "title": package.title, "status": package.status,
                })).collect::<Vec<_>>(),
                "progress": { "total": row.total, "completed": row.completed },
                "depends_on": plan.needs(row.package),
            })
        })
        .collect();

    Ok(inertia::render(
        "offers/Plan",
        props! { packages => packages, summary => summary(&ws).await? },
    ))
}

#[laravel::input]
#[validate(authenticated)]
struct Order {
    #[validate(required, max_items(5000))]
    package_ids: Vec<u64>,
}

#[derive(Fill)]
#[fills(OfferPackage)]
struct Priority {
    dev_priority: Option<u32>,
}

pub async fn update(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    ws.require_editor(NOT_ALLOWED)?;
    let form: Order = request.validate().await?;
    reorder(&ws, &form.package_ids).await?;

    Ok(Redirect::back())
}

/// The team's order: `packages` in the wanted order. Ids that are not of this workspace are ignored.
pub async fn reorder(ws: &CurrentWorkspace, packages: &[u64]) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut own: HashMap<u64, OfferPackage> = ws
            .query::<OfferPackage>()
            .filter(OfferPackage::id.is_in(packages.to_vec()))
            .get()
            .await?
            .into_iter()
            .map(|package| (package.id, package))
            .collect();
        for (place, id) in (1..).zip(packages) {
            if let Some(package) = own.remove(id)
                && package.dev_priority != Some(place)
            {
                let dev_priority = Some(place);
                ws.update(&package, Priority { dev_priority }).await?;
            }
        }
        Ok(())
    })
    .await
}
