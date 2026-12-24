//! Sending a draft: each package is frozen as the client is offered it, and their contacts are told.

use std::collections::HashMap;

use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use laravel::{db, mail};

use super::contents::OfferWork;
use super::editor::lock_draft;
use super::lookup::packages_of;
use super::mails::OfferSentMail;
use super::models::{Offer, OfferPackage, OfferPackageDependency, SENT, Snapshot};
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;

#[derive(Fill)]
#[fills(OfferPackage)]
struct Frozen {
    snapshot: Option<serde_json::Value>,
}

#[derive(Fill)]
#[fills(Offer)]
struct Sent {
    status: String,
    sent_at: Option<Timestamp>,
}

/// How many contacts were told.
pub async fn send(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<usize> {
    let offer = db::transaction(async |_| {
        let offer = lock_draft(ws, offer).await?;
        for (package, snapshot) in frozen(ws, &offer).await? {
            let snapshot = Some(serde_json::to_value(snapshot)?);
            ws.update(&package, Frozen { snapshot }).await?;
        }
        let sent = Sent {
            status: SENT.to_owned(),
            sent_at: Some(laravel::now().into()),
        };
        ws.update(&offer, sent).await
    })
    .await?;

    let contacts = contacts(&offer).await?;
    for contact in &contacts {
        mail::to(&contact.email)
            .queue(OfferSentMail {
                number: offer.number.clone(),
                title: offer.title.clone(),
            })
            .await?;
    }
    Ok(contacts.len())
}

/// The contacts of the offer's client who enter the portal: whom sending it mails.
pub async fn contacts(offer: &Offer) -> laravel::Result<Vec<User>> {
    User::query()
        .filter(User::client_id.eq(offer.client_id) & User::disabled_at.is_null())
        .order_by(User::id)
        .get()
        .await
}

/// The packages as the client would accept them. An error on `offer` says why it cannot be sent yet.
pub async fn frozen(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<Vec<(OfferPackage, Snapshot)>> {
    let packages = packages_of(ws, offer).await?;
    if packages.is_empty() {
        invalid!(offer => laravel::lang::get!("Add at least one package before sending the offer."));
    }
    let loaded = OfferWork::load(&ws.reads(), offer, &packages).await?;
    let contents = loaded.contents();
    let empty: Vec<&str> = packages
        .iter()
        .filter(|package| contents.attached(package).is_empty())
        .map(|package| package.title.as_str())
        .collect();
    if !empty.is_empty() {
        invalid!(offer => laravel::lang::get!("These packages have no tasks: :packages.", packages = empty.join(", ")));
    }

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
    // The client must be able to see what a package needs, and a draft can still change.
    let sent = ws
        .query::<Offer>()
        .filter(Offer::status.eq(SENT) | Offer::id.eq(offer.id))
        .pluck(Offer::id)
        .await?;
    let unsent: Vec<String> = ws
        .query::<OfferPackage>()
        .filter(OfferPackage::id.is_in(needs.values().flatten().copied().collect::<Vec<_>>()))
        .filter(OfferPackage::offer_id.is_not_in(sent))
        .order_by(OfferPackage::id)
        .pluck(OfferPackage::title)
        .await?;
    if !unsent.is_empty() {
        invalid!(offer => laravel::lang::get!(
            "Some package depends on another offer that has not been sent: :packages. Send that one first or remove the dependency.",
            packages = unsent.join(", ")
        ));
    }

    let snapshots: Vec<Snapshot> = packages
        .iter()
        .map(|package| contents.freeze(offer, package, needs.remove(&package.id).unwrap_or_default()))
        .collect();
    Ok(packages.into_iter().zip(snapshots).collect())
}
