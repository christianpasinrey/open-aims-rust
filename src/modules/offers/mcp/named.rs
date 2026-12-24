//! What a call names of an offer: the offer by its number, its id or words of its title; its packages
//! by title or position; the tasks of its client. Never a guess.

use std::sync::LazyLock;

use regex::Regex;

use crate::core::text::slug;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::names::{has_words, listed};
use crate::mcp::validation::php_trim;
use crate::modules::clients::mcp::named::clients;
use crate::modules::issues::mcp::lookup::spoken_identifier;
use crate::modules::issues::models::Issue;
use crate::modules::issues::work::Work;
use crate::modules::offers::models::{Offer, OfferPackage};
use crate::modules::projects::models::Project;

/// `2026-001 Title`: a package of another offer.
static ELSEWHERE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{4}-\d+)\s+(.+)$").expect("a valid pattern"));

pub(super) async fn named_offer(ws: &CurrentWorkspace, reference: &str) -> Result<Offer, ToolError> {
    let reference = php_trim(reference);
    let mut offers = ws.query::<Offer>().order_by(Offer::number.desc()).get().await?;
    let exact = offers
        .iter()
        .position(|offer| offer.number == reference)
        .or_else(|| offers.iter().position(|offer| offer.id.to_string() == reference));
    if let Some(at) = exact {
        return Ok(offers.swap_remove(at));
    }
    // "001", "2026 1": the digits of a number, as said.
    let digits: String = reference.chars().filter(char::is_ascii_digit).collect();
    let matches: Vec<&Offer> = offers
        .iter()
        .filter(|offer| {
            has_words(&format!("{} {}", offer.title, offer.number), reference)
                || (digits.len() >= 3 && offer.number.replace('-', "").ends_with(&digits))
        })
        .collect();
    match matches.as_slice() {
        [offer] => Ok((*offer).clone()),
        [] => Err(ToolError::message(laravel::lang::get!(
            "No offer matches “:text”. Use offers-list to see their numbers.",
            text = reference
        ))),
        several => {
            let clients = clients(ws).await?;
            Err(ToolError::message(laravel::lang::get!(
                "Several offers match “:text”: :candidates. Which one? Repeat with its number.",
                text = reference,
                candidates = listed(several.iter().map(|offer| {
                    let client = clients.get(&offer.client_id).map(|client| client.display_name());
                    format!("{} «{}» ({})", offer.number, offer.title, client.unwrap_or_default())
                }))
            )))
        }
    }
}

/// An offer that can still change.
pub(super) async fn named_draft(ws: &CurrentWorkspace, reference: &str) -> Result<Offer, ToolError> {
    let offer = named_offer(ws, reference).await?;
    if offer.is_draft() {
        return Ok(offer);
    }
    Err(ToolError::message(laravel::lang::get!(
        "Offer :number is already sent: it can no longer be changed. Create another one with offers-create.",
        number = offer.number
    )))
}

/// The items with that exact name, or else those with all its words.
fn matching<'a, T>(items: &[&'a T], reference: &str, name: impl Fn(&T) -> &str) -> Vec<&'a T> {
    let wanted = slug(reference);
    let exact: Vec<&T> = items
        .iter()
        .copied()
        .filter(|item| !wanted.is_empty() && slug(name(item)) == wanted)
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    items
        .iter()
        .copied()
        .filter(|item| has_words(name(item), reference))
        .collect()
}

/// A package by its position among `packages`, from 1, or its title.
pub(super) fn package_among<'a>(
    offer: &Offer,
    packages: &'a [OfferPackage],
    reference: &str,
) -> Result<&'a OfferPackage, ToolError> {
    let reference = php_trim(reference);
    let all: Vec<&OfferPackage> = packages.iter().collect();
    let matches = match reference.parse::<usize>() {
        Ok(position) => position
            .checked_sub(1)
            .and_then(|at| packages.get(at))
            .into_iter()
            .collect(),
        Err(_) => matching(&all, reference, |package| &package.title),
    };
    if let [package] = matches.as_slice() {
        return Ok(package);
    }
    let numbered = listed(
        (1..)
            .zip(packages)
            .map(|(at, package)| format!("{at}. {}", package.title)),
    );
    Err(ToolError::message(if matches.is_empty() {
        laravel::lang::get!(
            "No package of :number matches “:text”. Its packages: :packages.",
            number = offer.number,
            text = reference,
            packages = numbered
        )
    } else {
        laravel::lang::get!(
            "Several packages of :number match “:text”. Use its position: :packages.",
            number = offer.number,
            text = reference,
            packages = numbered
        )
    }))
}

/// The packages a package needs: a position or a title in this offer, a title in another offer of the
/// same client, or `2026-001 Title`.
pub(super) async fn dependencies(
    ws: &CurrentWorkspace,
    offer: &Offer,
    references: &[String],
) -> Result<Vec<u64>, ToolError> {
    if references.is_empty() {
        return Ok(Vec::new());
    }
    let offers = ws
        .query::<Offer>()
        .filter(Offer::client_id.eq(offer.client_id))
        .order_by(Offer::number)
        .get()
        .await?;
    let packages = ws
        .query::<OfferPackage>()
        .filter(OfferPackage::offer_id.is_in(offers.iter().map(|offer| offer.id).collect::<Vec<_>>()))
        .order_by(OfferPackage::position)
        .order_by(OfferPackage::id)
        .get()
        .await?;
    let (own, others): (Vec<OfferPackage>, Vec<OfferPackage>) =
        packages.into_iter().partition(|package| package.offer_id == offer.id);
    let number_of = |package: &OfferPackage| {
        let offer = offers.iter().find(|offer| offer.id == package.offer_id);
        offer.map_or("", |offer| offer.number.as_str())
    };

    let mut ids = Vec::new();
    for reference in references {
        let reference = php_trim(reference);
        let id = if reference.parse::<usize>().is_ok() {
            package_among(offer, &own, reference)?.id
        } else {
            let elsewhere = ELSEWHERE.captures(reference).map(|parts| {
                let of_offer: Vec<&OfferPackage> = own
                    .iter()
                    .chain(&others)
                    .filter(|package| number_of(package) == &parts[1])
                    .collect();
                matching(&of_offer, &parts[2], |package| &package.title)
            });
            let mut matches = elsewhere
                .unwrap_or_else(|| matching(&own.iter().collect::<Vec<_>>(), reference, |package| &package.title));
            if matches.is_empty() {
                matches = matching(&others.iter().collect::<Vec<_>>(), reference, |package| &package.title);
            }
            match matches.as_slice() {
                [package] => package.id,
                [] => {
                    return Err(ToolError::message(laravel::lang::get!(
                        "No package of this client matches “:text”. Its packages: :packages.",
                        text = reference,
                        packages = listed(own.iter().chain(&others).map(|package| format!(
                            "{} {}",
                            number_of(package),
                            package.title
                        )))
                    )));
                }
                several => {
                    return Err(ToolError::message(laravel::lang::get!(
                        "Several packages match “:text”: :packages. Repeat with the number of its offer and its title.",
                        text = reference,
                        packages = listed(several.iter().map(|package| format!(
                            "{} {}",
                            number_of(package),
                            package.title
                        )))
                    )));
                }
            }
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Tasks or stories of the client's projects, by identifier or by words of their title.
pub(super) async fn client_issues(
    ws: &CurrentWorkspace,
    offer: &Offer,
    references: &[String],
) -> Result<Vec<u64>, ToolError> {
    if references.is_empty() {
        return Ok(Vec::new());
    }
    let projects = ws
        .query::<Project>()
        .filter(Project::client_id.eq(offer.client_id))
        .pluck(Project::id)
        .await?;
    let work = Work::of_projects(&ws.reads(), projects).await?;
    let issues: Vec<&Issue> = work.issues.iter().collect();
    let label = |issue: &&Issue| format!("{} «{}»", work.identifier(issue), issue.title);

    let mut ids = Vec::new();
    for reference in references {
        let reference = php_trim(reference);
        let matches = match spoken_identifier(reference) {
            Some(identifier) => issues
                .iter()
                .copied()
                .filter(|issue| work.identifier(issue).eq_ignore_ascii_case(&identifier))
                .collect(),
            None => matching(&issues, reference, |issue| &issue.title),
        };
        match matches.as_slice() {
            [issue] if ids.contains(&issue.id) => {}
            [issue] => ids.push(issue.id),
            [] => {
                return Err(ToolError::message(laravel::lang::get!(
                    "“:text” is not a task of this client's projects. Nothing has been changed.",
                    text = reference
                )));
            }
            several => {
                return Err(ToolError::message(laravel::lang::get!(
                    "Several tasks match “:text”: :tasks. Repeat with its identifier; nothing has been changed.",
                    text = reference,
                    tasks = listed(several.iter().map(label))
                )));
            }
        }
    }
    Ok(ids)
}
