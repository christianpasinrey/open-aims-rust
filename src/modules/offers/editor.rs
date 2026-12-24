//! Every write on offers and their packages, shared by the pages and the MCP tools. The caller checks
//! the role. A rule that is broken answers as a validation error of its field; a sent offer, `409`.

use std::collections::HashSet;

use laravel::db;
use laravel::model::Fill;
use laravel::time::civil::Date;
use laravel::validation::invalid;

use super::coverage::{Attachments, compact};
use super::models::{Offer, OfferPackage, OfferPackageDependency, OfferPackageIssue};
use crate::actions::deadlocks::{outermost, retrying_deadlocks};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::clients::models::Client;
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::Issue;
use crate::modules::issues::work::Work;
use crate::modules::projects::models::Project;

const VAT_RATE: u8 = 21;

#[derive(Clone)]
pub struct NewOffer {
    pub client_id: u64,
    pub project_id: Option<u64>,
    pub title: String,
    pub intro: Option<String>,
    pub vat_rate: Option<u8>,
    pub valid_until: Option<Date>,
}

#[derive(Fill)]
#[fills(Offer)]
struct OfferRow {
    client_id: u64,
    project_id: Option<u64>,
    number: String,
    title: String,
    intro: Option<String>,
    vat_rate: u8,
    valid_until: Option<Date>,
    created_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Offer)]
pub struct OfferSettings {
    pub title: String,
    pub intro: Option<String>,
    pub vat_rate: u8,
    pub valid_until: Option<Date>,
}

#[derive(Fill)]
#[fills(OfferPackage)]
pub struct PackageData {
    pub title: String,
    pub description: Option<String>,
    pub price_cents: u64,
    pub lead_time_days: Option<u16>,
}

#[derive(Fill)]
#[fills(OfferPackage)]
struct NewPackage {
    offer_id: u64,
    title: String,
    description: Option<String>,
    price_cents: u64,
    lead_time_days: Option<u16>,
    position: u32,
}

/// Creates a draft with the workspace's next number of the year. The workspace is locked first, so
/// two drafts at once get two numbers.
pub async fn create(ws: &CurrentWorkspace, input: NewOffer) -> laravel::Result<Offer> {
    retrying_deadlocks(|| {
        let input = input.clone();
        async move {
            db::transaction(async |transaction| {
                outermost(transaction.level())?;
                ws.lock_workspace().await?;
                check_owner(ws, &input).await?;
                ws.create(OfferRow {
                    client_id: input.client_id,
                    project_id: input.project_id,
                    number: next_number(ws).await?,
                    title: input.title.clone(),
                    intro: input.intro.clone(),
                    vat_rate: input.vat_rate.unwrap_or(VAT_RATE),
                    valid_until: input.valid_until,
                    created_by_user_id: Some(ws.user_id()),
                })
                .await
            })
            .await
        }
    })
    .await
}

async fn check_owner(ws: &CurrentWorkspace, input: &NewOffer) -> laravel::Result<()> {
    if !ws
        .query::<Client>()
        .filter(Client::id.eq(input.client_id))
        .exists()
        .await?
    {
        invalid!(client_id => laravel::lang::get!("That client does not exist in this workspace."));
    }
    if let Some(project_id) = input.project_id
        && !ws
            .query::<Project>()
            .filter(Project::id.eq(project_id) & Project::client_id.eq(input.client_id))
            .exists()
            .await?
    {
        invalid!(project_id => laravel::lang::get!("That project is not one of the client's."));
    }
    Ok(())
}

/// `2026-001`, `2026-002`…
async fn next_number(ws: &CurrentWorkspace) -> laravel::Result<String> {
    let year = laravel::now().date().year();
    let last = ws
        .query::<Offer>()
        .filter(Offer::number.like(format!("{year}-%")))
        .pluck(Offer::number)
        .await?
        .iter()
        .filter_map(|number| number.split_once('-')?.1.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    Ok(format!("{year}-{:03}", last + 1))
}

/// The offer as stored now, for a write in the caller's transaction. The client is locked first, so
/// one at a time decide which package has which task.
pub(super) async fn lock_draft(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<Offer> {
    let client = ws
        .query::<Client>()
        .filter(Client::id.eq(offer.client_id))
        .first_or_fail()
        .await?;
    ws.lock(&client).await?;
    let offer = ws.lock(offer).await?;
    if !offer.is_draft() {
        return Err(laravel::abort_with(
            409,
            laravel::lang::get!("The offer has already been sent and cannot be changed."),
        ));
    }
    Ok(offer)
}

pub async fn update(ws: &CurrentWorkspace, offer: &Offer, settings: OfferSettings) -> laravel::Result<Offer> {
    db::transaction(async |_| {
        let offer = lock_draft(ws, offer).await?;
        ws.update(&offer, settings).await
    })
    .await
}

pub async fn add_package(ws: &CurrentWorkspace, offer: &Offer, data: PackageData) -> laravel::Result<OfferPackage> {
    db::transaction(async |_| {
        let offer = lock_draft(ws, offer).await?;
        let last = ws
            .query::<OfferPackage>()
            .filter(OfferPackage::offer_id.eq(offer.id))
            .pluck(OfferPackage::position)
            .await?
            .into_iter()
            .max()
            .unwrap_or(0);
        ws.create(NewPackage {
            offer_id: offer.id,
            title: data.title,
            description: data.description,
            price_cents: data.price_cents,
            lead_time_days: data.lead_time_days,
            position: last + 1,
        })
        .await
    })
    .await
}

pub async fn update_package(
    ws: &CurrentWorkspace,
    offer: &Offer,
    package: &OfferPackage,
    data: PackageData,
) -> laravel::Result<OfferPackage> {
    db::transaction(async |_| {
        lock_draft(ws, offer).await?;
        ws.update(package, data).await
    })
    .await
}

pub async fn remove_package(ws: &CurrentWorkspace, offer: &Offer, package: &OfferPackage) -> laravel::Result<()> {
    db::transaction(async |_| {
        lock_draft(ws, offer).await?;
        ws.force_delete(package).await
    })
    .await
}

/// Makes `issues` the package's whole list.
pub async fn set_issues(
    ws: &CurrentWorkspace,
    offer: &Offer,
    package: &OfferPackage,
    issues: &[u64],
) -> laravel::Result<()> {
    db::transaction(async |_| {
        lock_draft(ws, offer).await?;
        let client = ClientWork::load(ws, offer.client_id).await?;
        // Only what comes in is checked: moving tasks between stories may leave an overlap with
        // another package, and that must not block editing this one.
        let now = issues_of(ws, package).await?;
        client.check_available(package, issues.iter().copied().filter(|id| !now.contains(id)))?;
        sync_issues(ws, package, &client, issues).await
    })
    .await
}

/// Adds issues to those of the package and takes some out.
pub async fn change_issues(
    ws: &CurrentWorkspace,
    offer: &Offer,
    package: &OfferPackage,
    add: &[u64],
    remove: &[u64],
) -> laravel::Result<()> {
    db::transaction(async |_| {
        lock_draft(ws, offer).await?;
        let client = ClientWork::load(ws, offer.client_id).await?;
        client.check_available(package, add.iter().copied())?;
        let now = issues_of(ws, package).await?;
        let kept: Vec<u64> = now.iter().copied().filter(|id| !remove.contains(id)).collect();
        let inside = client.work.tree().below(&kept, &HashSet::new());
        if inside
            .iter()
            .any(|(id, _)| remove.contains(id) && !now.contains(id))
        {
            invalid!(issue_ids => laravel::lang::get!(
                "Some of those tasks are in the package because their whole story is. Take the story out and add only the tasks you want."
            ));
        }
        let wanted: Vec<u64> = now
            .iter()
            .chain(add)
            .copied()
            .filter(|id| !remove.contains(id))
            .collect();
        sync_issues(ws, package, &client, &wanted).await
    })
    .await
}

/// Adds the sprint's issues that are of the client and in no other package; how many they are.
pub async fn add_sprint(
    ws: &CurrentWorkspace,
    offer: &Offer,
    package: &OfferPackage,
    cycle: &Cycle,
) -> laravel::Result<usize> {
    db::transaction(async |_| {
        lock_draft(ws, offer).await?;
        let client = ClientWork::load(ws, offer.client_id).await?;
        let tree = client.work.tree();
        let added: Vec<u64> = client
            .work
            .issues
            .iter()
            .filter(|issue| issue.cycle_id == Some(cycle.id))
            .map(|issue| issue.id)
            .filter(|id| {
                client
                    .attachments
                    .conflicts(client.id, package.id, *id, &tree)
                    .is_empty()
            })
            .collect();
        let mut wanted = issues_of(ws, package).await?;
        wanted.extend(&added);
        sync_issues(ws, package, &client, &wanted).await?;
        Ok(added.len())
    })
    .await
}

/// Makes `packages` what this one needs accepted and finished first.
pub async fn set_dependencies(
    ws: &CurrentWorkspace,
    offer: &Offer,
    package: &OfferPackage,
    packages: &[u64],
) -> laravel::Result<()> {
    if packages.contains(&package.id) {
        invalid!(package_ids => laravel::lang::get!("A package cannot depend on itself."));
    }
    db::transaction(async |_| {
        lock_draft(ws, offer).await?;
        let offers = ws
            .query::<Offer>()
            .filter(Offer::client_id.eq(offer.client_id))
            .pluck(Offer::id)
            .await?;
        let of_client: HashSet<u64> = ws
            .query::<OfferPackage>()
            .filter(OfferPackage::offer_id.is_in(offers))
            .pluck(OfferPackage::id)
            .await?
            .into_iter()
            .collect();
        if packages.iter().any(|id| !of_client.contains(id)) {
            invalid!(package_ids => laravel::lang::get!("It can only depend on packages of the same client."));
        }
        let needs = ws
            .query::<OfferPackageDependency>()
            .filter(OfferPackageDependency::offer_package_id.is_in(of_client.into_iter().collect::<Vec<_>>()))
            .get()
            .await?;
        // A loop closes when what it would need already needs it, at any depth.
        let mut seen = HashSet::new();
        let mut left = packages.to_vec();
        while let Some(id) = left.pop() {
            if id == package.id {
                invalid!(package_ids => laravel::lang::get!("That dependency would close a loop between packages."));
            }
            if seen.insert(id) {
                left.extend(
                    needs
                        .iter()
                        .filter(|need| need.offer_package_id == id)
                        .map(|need| need.depends_on_package_id),
                );
            }
        }
        ws.pivot(
            OfferPackageDependency::offer_package_id,
            package.id,
            OfferPackageDependency::depends_on_package_id,
        )
        .sync(packages)
        .await?;
        Ok(())
    })
    .await
}

/// The live issues of a client's projects, and which packages have them.
struct ClientWork {
    id: u64,
    work: Work,
    attachments: Attachments,
}

impl ClientWork {
    async fn load(ws: &CurrentWorkspace, client_id: u64) -> laravel::Result<Self> {
        let projects = ws
            .query::<Project>()
            .filter(Project::client_id.eq(client_id))
            .pluck(Project::id)
            .await?;
        Ok(Self {
            id: client_id,
            work: Work::with_archived(&ws.reads(), projects).await?,
            attachments: Attachments::load(&ws.reads()).await?,
        })
    }

    /// Issues come from the client's projects and sit in one live package at a time.
    fn check_available(&self, package: &OfferPackage, issues: impl Iterator<Item = u64>) -> laravel::Result<()> {
        let tree = self.work.tree();
        let mut taken: Vec<&str> = Vec::new();
        for id in issues {
            if tree.find(id).is_none() {
                invalid!(issue_ids => laravel::lang::get!("Only issues of this client's projects can be included."));
            }
            taken.extend(self.attachments.conflicts(self.id, package.id, id, &tree));
        }
        taken.sort_unstable();
        taken.dedup();
        if !taken.is_empty() {
            invalid!(issue_ids => laravel::lang::get!(
                "Some task is already in another package: :packages.",
                packages = taken.join(", ")
            ));
        }
        Ok(())
    }
}

/// The issues put in the package that still exist.
async fn issues_of(ws: &CurrentWorkspace, package: &OfferPackage) -> laravel::Result<Vec<u64>> {
    let ids = ws
        .query::<OfferPackageIssue>()
        .filter(OfferPackageIssue::offer_package_id.eq(package.id))
        .pluck(OfferPackageIssue::issue_id)
        .await?;
    ws.query::<Issue>().filter(Issue::id.is_in(ids)).pluck(Issue::id).await
}

async fn sync_issues(
    ws: &CurrentWorkspace,
    package: &OfferPackage,
    client: &ClientWork,
    issues: &[u64],
) -> laravel::Result<()> {
    ws.pivot(
        OfferPackageIssue::offer_package_id,
        package.id,
        OfferPackageIssue::issue_id,
    )
    .sync(&compact(issues, &client.work.tree()))
    .await?;
    Ok(())
}
