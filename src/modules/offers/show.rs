use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::contents::OfferWork;
use super::lookup::{offer_by_id, packages_of};
use super::models::{Offer, OfferPackage, OfferPackageDependency};
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::clients::models::Client;
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;

const CYCLE_LIMIT: u64 = 20;

pub async fn show(ws: CurrentWorkspace, Params(offer): Params<String>) -> laravel::Result<Page> {
    let offer = offer_by_id(&ws, &offer).await?;
    let packages = packages_of(&ws, &offer).await?;
    let client = ws
        .query::<Client>()
        .filter(Client::id.eq(offer.client_id))
        .first()
        .await?;
    let mut needs: HashMap<u64, Vec<u64>> = HashMap::new();
    for need in ws
        .query::<OfferPackageDependency>()
        .filter(OfferPackageDependency::offer_package_id.is_in(packages.iter().map(|p| p.id).collect::<Vec<_>>()))
        .order_by(OfferPackageDependency::id)
        .get()
        .await?
    {
        needs
            .entry(need.offer_package_id)
            .or_default()
            .push(need.depends_on_package_id);
    }
    let loaded = OfferWork::load(&ws.reads(), &offer, &packages).await?;
    let contents = loaded.contents();
    let (work, tree) = (contents.work(), contents.tree());

    let rows: Vec<Value> = packages
        .iter()
        .map(|package| {
            let told = contents.for_team(package);
            json!({
                "id": package.id,
                "title": package.title,
                "description": package.description,
                "price_cents": package.price_cents,
                "lead_time_days": package.lead_time_days,
                "status": package.status,
                "decided_at": package.decided_at.as_ref().map(iso8601),
                "depends_on": needs.get(&package.id).cloned().unwrap_or_default(),
                "stories": told["stories"],
                "tasks": told["tasks"],
                "issues": contents.attached(package).iter().map(|issue| json!({
                    "id": issue.id,
                    "identifier": work.identifier(issue),
                    "title": issue.title,
                    "state": work.state_json(issue),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();

    // What the client's projects have to offer.
    let projects: HashMap<u64, String> = ws
        .query::<Project>()
        .filter(Project::client_id.eq(offer.client_id))
        .get()
        .await?
        .into_iter()
        .map(|project| (project.id, project.name))
        .collect();
    let taken = contents.taken();
    let mut offered: Vec<(&Issue, &String)> = work
        .issues
        .iter()
        .filter_map(|issue| Some((issue, projects.get(&issue.project_id?)?)))
        .collect();
    offered.sort_by_key(|(issue, _)| (issue.project_id, issue.number, issue.id));
    let candidates: Vec<Value> = offered
        .iter()
        .map(|(issue, project)| {
            let is_task = tree.is_task(issue);
            json!({
                "id": issue.id,
                "identifier": work.identifier(issue),
                "title": issue.title,
                "project": project,
                "state": work.state_json(issue),
                "taken": taken.contains(&issue.id),
                "kind": if is_task { "task" } else { "story" },
                "tasks": tree.leaves(issue).iter().filter(|leaf| leaf.id != issue.id).count(),
            })
        })
        .collect();
    let mut teams: Vec<u64> = offered.iter().map(|(issue, _)| issue.team_id).collect();
    teams.sort_unstable();
    teams.dedup();
    let cycles = ws
        .query::<Cycle>()
        .filter(Cycle::team_id.is_in(teams))
        .order_by(Cycle::starts_at.desc())
        .order_by(Cycle::id.desc())
        .limit(CYCLE_LIMIT)
        .get()
        .await?;

    let subtotal: u64 = packages.iter().map(|package| package.price_cents).sum();
    let vat: u64 = packages.iter().map(|package| package.vat_cents(offer.vat_rate)).sum();

    Ok(inertia::render(
        "offers/Show",
        props! {
            offer => json!({
                "id": offer.id,
                "number": offer.number,
                "title": offer.title,
                "intro": offer.intro,
                "status": offer.status,
                "vat_rate": offer.vat_rate,
                "valid_until": offer.valid_until.map(|day| day.to_string()),
                "sent_at": offer.sent_at.as_ref().map(iso8601),
                "client": { "id": offer.client_id, "name": client.as_ref().map(|client| client.display_name()) },
                "packages": rows,
                "totals": { "subtotal_cents": subtotal, "vat_cents": vat, "total_cents": subtotal + vat },
            }),
            candidates => candidates,
            client_packages => client_packages(&ws, offer.client_id).await?,
            cycles => cycles.iter().map(|cycle| json!({
                "id": cycle.id, "name": cycle.name, "number": cycle.number,
            })).collect::<Vec<_>>(),
            deck => super::deck::store::present(&ws, &offer).await?,
            can_manage => ws.is_editor(),
        },
    ))
}

/// Every package of the client's offers: what another one may depend on.
async fn client_packages(ws: &CurrentWorkspace, client_id: u64) -> laravel::Result<Vec<Value>> {
    let numbers: HashMap<u64, String> = ws
        .query::<Offer>()
        .filter(Offer::client_id.eq(client_id))
        .get()
        .await?
        .into_iter()
        .map(|offer| (offer.id, offer.number))
        .collect();
    Ok(ws
        .query::<OfferPackage>()
        .filter(OfferPackage::offer_id.is_in(numbers.keys().copied().collect::<Vec<_>>()))
        .order_by(OfferPackage::id)
        .get()
        .await?
        .iter()
        .map(|package| {
            json!({
                "id": package.id,
                "title": package.title,
                "offer": numbers.get(&package.offer_id),
                "status": package.status,
            })
        })
        .collect())
}
