//! The packages of a draft: their data, their issues and what they depend on.

use laravel::prelude::*;
use laravel::validation::invalid;

use super::editor::{self, PackageData};
use super::lookup::{NOT_ALLOWED, offer_by_id, package_by_id};
use super::models::{Offer, OfferPackage};
use super::money::parse_euros;
use crate::core::workspace::CurrentWorkspace;
use crate::http::toast;
use crate::modules::cycles::models::Cycle;

#[laravel::input]
#[validate(authenticated)]
struct PackageForm {
    #[validate(required, max_length(200))]
    title: String,
    #[validate(max_length(20000))]
    description: Option<String>,
    /// Euros, as typed.
    #[validate(required)]
    price: String,
    #[validate(max_value(3650))]
    lead_time_days: Option<u16>,
}

#[laravel::input]
#[validate(authenticated)]
struct PackageIssues {
    #[validate(max_items(5000))]
    issue_ids: Vec<u64>,
}

#[laravel::input]
#[validate(authenticated)]
struct PackageNeeds {
    #[validate(max_items(5000))]
    package_ids: Vec<u64>,
}

#[laravel::input]
#[validate(authenticated)]
struct FromSprint {
    cycle_id: u64,
}

pub async fn store(ws: CurrentWorkspace, Params(offer): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let offer = editable(&ws, &offer).await?;
    editor::add_package(&ws, &offer, package_data(&request).await?).await?;

    Ok(Redirect::back())
}

pub async fn update(
    ws: CurrentWorkspace,
    Params((offer, package)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (offer, package) = editable_package(&ws, &offer, &package).await?;
    editor::update_package(&ws, &offer, &package, package_data(&request).await?).await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    ws: CurrentWorkspace,
    Params((offer, package)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    let (offer, package) = editable_package(&ws, &offer, &package).await?;
    editor::remove_package(&ws, &offer, &package).await?;

    Ok(Redirect::back())
}

pub async fn issues(
    ws: CurrentWorkspace,
    Params((offer, package)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (offer, package) = editable_package(&ws, &offer, &package).await?;
    let form: PackageIssues = request.validate().await?;
    editor::set_issues(&ws, &offer, &package, &form.issue_ids).await?;

    Ok(Redirect::back())
}

pub async fn sprint(
    ws: CurrentWorkspace,
    Params((offer, package)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (offer, package) = editable_package(&ws, &offer, &package).await?;
    let form: FromSprint = request.validate().await?;
    let cycle = ws
        .query::<Cycle>()
        .filter(Cycle::id.eq(form.cycle_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let added = editor::add_sprint(&ws, &offer, &package, &cycle).await?;
    toast::success(laravel::lang::get!(
        ":count tasks added from :sprint.",
        count = added,
        sprint = cycle.name
    ))?;

    Ok(Redirect::back())
}

pub async fn dependencies(
    ws: CurrentWorkspace,
    Params((offer, package)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (offer, package) = editable_package(&ws, &offer, &package).await?;
    let form: PackageNeeds = request.validate().await?;
    editor::set_dependencies(&ws, &offer, &package, &form.package_ids).await?;

    Ok(Redirect::back())
}

async fn editable(ws: &CurrentWorkspace, offer: &str) -> laravel::Result<Offer> {
    let offer = offer_by_id(ws, offer).await?;
    ws.require_editor(NOT_ALLOWED)?;
    Ok(offer)
}

async fn editable_package(ws: &CurrentWorkspace, offer: &str, package: &str) -> laravel::Result<(Offer, OfferPackage)> {
    let offer = editable(ws, offer).await?;
    let package = package_by_id(ws, &offer, package).await?;
    Ok((offer, package))
}

async fn package_data(request: &Request) -> laravel::Result<PackageData> {
    let form: PackageForm = request.validate().await?;
    let Some(price_cents) = parse_euros(&form.price) else {
        invalid!(price => laravel::lang::get!("Write the price in euros, for example 1.250,00."));
    };
    Ok(PackageData {
        title: form.title,
        description: form.description,
        price_cents,
        lead_time_days: form.lead_time_days,
    })
}
