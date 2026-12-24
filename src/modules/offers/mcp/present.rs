//! How the tools tell an offer and its packages.

use std::collections::HashMap;

use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Validated, php_string};
use crate::modules::clients::models::Client;
use crate::modules::offers::contents::OfferWork;
use crate::modules::offers::lookup::packages_of;
use crate::modules::offers::models::{ACCEPTED, Offer, OfferPackage, OfferPackageDependency, REJECTED};
use crate::modules::offers::money::spoken_euros;
use crate::modules::offers::plan::PlanStatus;
use crate::modules::projects::models::Project;

#[derive(Serialize)]
pub(super) struct ToldOffer {
    pub id: u64,
    pub number: String,
    pub title: String,
    pub client: String,
    pub project: Option<String>,
    pub status: &'static str,
    pub intro: Option<String>,
    pub vat_rate: u8,
    pub valid_until: Option<Date>,
    pub packages: Vec<ToldPackage>,
    pub totals: Totals,
    pub url: String,
}

#[derive(Serialize)]
pub(super) struct ToldPackage {
    pub position: usize,
    pub id: u64,
    pub title: String,
    pub description: Option<String>,
    pub price_cents: u64,
    pub lead_time_days: Option<u16>,
    pub status: String,
    pub depends_on: Vec<String>,
    pub issues: Vec<String>,
    /// How the client reads it.
    pub stories: Vec<Value>,
    pub task_count: usize,
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct Totals {
    pub subtotal_cents: u64,
    pub vat_cents: u64,
    pub total_cents: u64,
}

impl Totals {
    pub fn of(offer: &Offer, packages: &[OfferPackage]) -> Self {
        let subtotal: u64 = packages.iter().map(|package| package.price_cents).sum();
        let vat: u64 = packages.iter().map(|package| package.vat_cents(offer.vat_rate)).sum();
        Self {
            subtotal_cents: subtotal,
            vat_cents: vat,
            total_cents: subtotal + vat,
        }
    }
}

impl ToldOffer {
    /// `2 «Citas online» (…)`, or nothing once the package is gone.
    pub fn package_text(&self, id: u64) -> String {
        let package = self.packages.iter().find(|package| package.id == id);
        package.map_or_else(String::new, |package| {
            format!("{} {}", package.position, package.text())
        })
    }
}

impl ToldPackage {
    /// `«Exportaciones» (500 €, 10 days, 1 stories, 3 tasks)`
    pub fn text(&self) -> String {
        let mut about = vec![spoken_euros(self.price_cents)];
        if let Some(days) = self.lead_time_days.filter(|days| *days > 0) {
            about.push(laravel::lang::get!(":count days", count = days));
        }
        if !self.stories.is_empty() {
            about.push(laravel::lang::get!("stories: :count", count = self.stories.len()));
        }
        about.push(laravel::lang::get!("tasks: :count", count = self.task_count));
        if !self.depends_on.is_empty() {
            about.push(laravel::lang::get!(
                "depends on :packages",
                packages = self.depends_on.join(", ")
            ));
        }
        format!("«{}» ({})", self.title, about.join(", "))
    }
}

/// The offer as stored now.
pub(super) async fn told(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<ToldOffer> {
    let offer = ws
        .query::<Offer>()
        .filter(Offer::id.eq(offer.id))
        .first_or_fail()
        .await?;
    let packages = packages_of(ws, &offer).await?;
    let client = client_of(ws, &offer).await?;
    let mut needs = titles_needed(ws, &offer, &packages).await?;
    let loaded = OfferWork::load(&ws.reads(), &offer, &packages).await?;
    let contents = loaded.contents();
    let totals = Totals::of(&offer, &packages);
    let packages = (1..)
        .zip(packages)
        .map(|(position, package)| {
            let told = contents.for_team(&package);
            let stories = told["stories"].as_array().into_iter().flatten();
            ToldPackage {
                position,
                issues: contents
                    .attached(&package)
                    .into_iter()
                    .map(|issue| contents.work().identifier(issue))
                    .collect(),
                stories: stories
                    .map(|story| {
                        json!({
                            "identifier": story["identifier"],
                            "title": story["title"],
                            "client_summary": story["summary"],
                            "whole": story["whole"],
                            "tasks": story["tasks"].as_array().map_or(0, Vec::len),
                            "tasks_in_story": story["of"],
                        })
                    })
                    .collect(),
                task_count: contents.leaves(&package).len(),
                depends_on: needs.remove(&package.id).unwrap_or_default(),
                id: package.id,
                title: package.title,
                description: package.description,
                price_cents: package.price_cents,
                lead_time_days: package.lead_time_days,
                status: package.status,
            }
        })
        .collect();
    Ok(ToldOffer {
        client,
        project: project_of(ws, &offer).await?,
        status: status(&offer),
        packages,
        totals,
        url: format!("/offers/{}", offer.id),
        id: offer.id,
        number: offer.number,
        title: offer.title,
        intro: offer.intro,
        vat_rate: offer.vat_rate,
        valid_until: offer.valid_until,
    })
}

pub(super) async fn client_of(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<String> {
    let client = ws
        .query::<Client>()
        .filter(Client::id.eq(offer.client_id))
        .first()
        .await?;
    Ok(client.map(|client| client.display_name()).unwrap_or_default())
}

pub(super) async fn project_of(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<Option<String>> {
    let Some(project_id) = offer.project_id else {
        return Ok(None);
    };
    ws.query::<Project>()
        .filter(Project::id.eq(project_id))
        .value(Project::name)
        .await
}

/// The titles of what each package needs; with the number of its offer when it is another one.
pub(super) async fn titles_needed(
    ws: &CurrentWorkspace,
    offer: &Offer,
    packages: &[OfferPackage],
) -> laravel::Result<HashMap<u64, Vec<String>>> {
    let ids: Vec<u64> = packages.iter().map(|package| package.id).collect();
    let needs = ws
        .query::<OfferPackageDependency>()
        .filter(OfferPackageDependency::offer_package_id.is_in(ids))
        .order_by(OfferPackageDependency::id)
        .get()
        .await?;
    let needed: Vec<u64> = needs.iter().map(|need| need.depends_on_package_id).collect();
    let needed = ws
        .query::<OfferPackage>()
        .filter(OfferPackage::id.is_in(needed))
        .get()
        .await?;
    let numbers = numbers_of(ws, &needed).await?;
    let mut titles: HashMap<u64, Vec<String>> = HashMap::new();
    for need in needs {
        let Some(other) = needed.iter().find(|other| other.id == need.depends_on_package_id) else {
            continue;
        };
        titles
            .entry(need.offer_package_id)
            .or_default()
            .push(if other.offer_id == offer.id {
                other.title.clone()
            } else {
                let number = numbers.get(&other.offer_id).map_or("", String::as_str);
                format!("{number} {}", other.title)
            });
    }
    Ok(titles)
}

/// The number of the offer of each package, by the offer's id.
pub(super) async fn numbers_of(
    ws: &CurrentWorkspace,
    packages: &[OfferPackage],
) -> laravel::Result<HashMap<u64, String>> {
    let offers: Vec<u64> = packages.iter().map(|package| package.offer_id).collect();
    let offers = ws.query::<Offer>().filter(Offer::id.is_in(offers)).get().await?;
    Ok(offers.into_iter().map(|offer| (offer.id, offer.number)).collect())
}

pub(super) fn status_label(status: &str) -> String {
    match status {
        "draft" => laravel::lang::get!("draft"),
        "sent" => laravel::lang::get!("sent"),
        _ => laravel::lang::get!("expired"),
    }
}

pub(super) fn decision_label(status: &str) -> String {
    match status {
        ACCEPTED => laravel::lang::get!("accepted"),
        REJECTED => laravel::lang::get!("rejected"),
        _ => laravel::lang::get!("pending"),
    }
}

pub(super) fn plan_label(status: PlanStatus) -> String {
    match status {
        PlanStatus::Ready => laravel::lang::get!("ready to start"),
        PlanStatus::InProgress => laravel::lang::get!("in progress"),
        PlanStatus::Blocked => laravel::lang::get!("blocked"),
        PlanStatus::Done => laravel::lang::get!("finished"),
    }
}

/// Why a package of the plan cannot be started.
pub(super) fn blocked_reason(blockers: &[&OfferPackage]) -> Option<String> {
    let reasons: Vec<String> = blockers
        .iter()
        .map(|blocker| {
            if blocker.status == ACCEPTED {
                laravel::lang::get!("depends on “:title”, which is not finished yet", title = blocker.title)
            } else {
                laravel::lang::get!(
                    "depends on “:title”, which the client has not accepted yet",
                    title = blocker.title
                )
            }
        })
        .collect();
    (!reasons.is_empty()).then(|| reasons.join("; "))
}

pub(super) fn day_of(at: &Timestamp) -> String {
    at.strftime("%Y-%m-%d").to_string()
}

/// The arguments of a list, as text.
pub(super) fn texts(args: &Validated<'_>, name: &str) -> Vec<String> {
    args.items(name).into_iter().map(php_string).collect()
}

/// `draft`, `sent` while it takes decisions, or `expired`.
pub(super) fn status(offer: &Offer) -> &'static str {
    if offer.is_draft() {
        "draft"
    } else if offer.is_open() {
        "sent"
    } else {
        "expired"
    }
}
