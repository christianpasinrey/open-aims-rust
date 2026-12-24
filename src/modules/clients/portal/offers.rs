//! The offers sent to the client, always as they were frozen: a later edit on the team's side never
//! changes what the client accepted.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::portal::{ClientPortal, PackageAnswer};
use crate::http::route_id::route_id_or_404;
use crate::http::toast;
use crate::models::php_date::iso8601;
use crate::modules::offers::models::{ACCEPTED, Offer, OfferPackage, PENDING, REJECTED};

pub async fn index(portal: ClientPortal) -> laravel::Result<Page> {
    let mut rows: Vec<Value> = Vec::new();
    for offer in portal
        .offers()
        .order_by(Offer::sent_at.desc())
        .order_by(Offer::id.desc())
        .get()
        .await?
    {
        let packages = portal.packages(&offer).await?;
        let count = |status: &str| packages.iter().filter(|package| package.status == status).count();
        rows.push(json!({
            "number": offer.number,
            "title": offer.title,
            "sent_at": offer.sent_at.as_ref().map(iso8601),
            "valid_until": offer.valid_until.map(|day| day.to_string()),
            "open": offer.is_open(),
            "pending": count(PENDING),
            "accepted": count(ACCEPTED),
            "total_cents": packages.iter().map(|package| package.price_cents).sum::<u64>(),
        }));
    }

    Ok(inertia::render(
        "portal/Offers",
        props! { offers => rows, portal_preview => portal.preview() },
    ))
}

pub async fn show(portal: ClientPortal, Params(number): Params<String>) -> laravel::Result<Page> {
    let offer = offer_or_404(&portal, &number).await?;
    let packages = portal.packages(&offer).await?;
    let needed = packages
        .iter()
        .flat_map(|package| package.frozen().depends_on)
        .collect();
    let needed = portal.packages_by_id(needed).await?;
    let loaded = portal.offer_work(&offer, &packages).await?;
    let contents = loaded.contents();

    let rows: Vec<Value> = packages
        .iter()
        .map(|package| {
            let frozen = package.frozen();
            let told = contents.for_client(package, &frozen);
            let requires: Vec<Value> = frozen
                .depends_on
                .iter()
                .filter_map(|id| needed.iter().find(|package| package.id == *id))
                .map(|needed| json!({ "id": needed.id, "title": needed.title, "status": needed.status }))
                .collect();
            json!({
                "id": package.id,
                "title": frozen.title,
                "description": frozen.description,
                "price_cents": frozen.price_cents,
                "lead_time_days": frozen.lead_time_days,
                "status": package.status,
                "decided_at": package.decided_at.as_ref().map(iso8601),
                "stories": told["stories"],
                "tasks": told["tasks"],
                "requires": requires,
            })
        })
        .collect();

    let deck_url = portal
        .has_deck(&offer)
        .await?
        .then(|| format!("/portal/ofertas/{}/presentacion", offer.number));

    Ok(inertia::render(
        "portal/Offer",
        props! {
            deck_url => deck_url,
            offer => json!({
                "number": offer.number,
                "title": offer.title,
                "intro": offer.intro,
                "vat_rate": offer.vat_rate,
                "valid_until": offer.valid_until.map(|day| day.to_string()),
                "open": offer.is_open(),
                "packages": rows,
            }),
            portal_preview => portal.preview(),
        },
    ))
}

pub async fn deck(portal: ClientPortal, Params(number): Params<String>) -> laravel::Result<Response> {
    let offer = offer_or_404(&portal, &number).await?;
    portal.deck_page(&offer).await
}

pub async fn accept(
    portal: ClientPortal,
    Params((number, package)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    let package = decide(&portal, &number, &package, ACCEPTED).await?;
    let missing: Vec<String> = portal
        .packages_by_id(package.frozen().depends_on)
        .await?
        .into_iter()
        .filter(|needed| needed.status != ACCEPTED)
        .map(|needed| needed.title)
        .collect();
    if missing.is_empty() {
        toast::success(laravel::lang::get!(
            "You have accepted “:package”.",
            package = package.title
        ))?;
    } else {
        toast::warning(laravel::lang::get!(
            "You have accepted “:package”. It needs first: :missing; we cannot start it until that is accepted and finished.",
            package = package.title,
            missing = missing.join(", ")
        ))?;
    }

    Ok(Redirect::back())
}

pub async fn reject(
    portal: ClientPortal,
    Params((number, package)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    let package = decide(&portal, &number, &package, REJECTED).await?;
    toast::success(laravel::lang::get!(
        "You have rejected “:package”.",
        package = package.title
    ))?;

    Ok(Redirect::back())
}

async fn decide(portal: &ClientPortal, number: &str, package: &str, status: &str) -> laravel::Result<OfferPackage> {
    let offer = offer_or_404(portal, number).await?;
    let id = route_id_or_404(package)?.ok_or_else(|| laravel::abort(404))?;
    let refusal = match portal.decide(&offer, id, status).await? {
        PackageAnswer::Taken(package) => return Ok(*package),
        PackageAnswer::NoPackage => return Err(laravel::abort(404)),
        PackageAnswer::Closed => laravel::lang::get!("This offer no longer takes changes."),
        PackageAnswer::Already => laravel::lang::get!("This package already has a decision."),
    };
    Err(laravel::abort_with(409, refusal))
}

async fn offer_or_404(portal: &ClientPortal, number: &str) -> laravel::Result<Offer> {
    portal
        .offers()
        .filter(Offer::number.eq(number))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
