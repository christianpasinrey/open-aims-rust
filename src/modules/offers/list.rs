use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};

use super::models::{ACCEPTED, Offer, OfferPackage, PENDING, REJECTED};
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::clients::models::Client;

pub async fn index(ws: CurrentWorkspace) -> laravel::Result<Page> {
    let offers = ws
        .query::<Offer>()
        .order_by(Offer::number.desc())
        .order_by(Offer::id.desc())
        .get()
        .await?;
    let clients = ws.query::<Client>().get().await?;
    let mut packages: HashMap<u64, Vec<OfferPackage>> = HashMap::new();
    for package in ws.query::<OfferPackage>().get().await? {
        packages.entry(package.offer_id).or_default().push(package);
    }

    let rows: Vec<Value> = offers
        .iter()
        .map(|offer| {
            let own = packages.get(&offer.id).map_or(&[][..], Vec::as_slice);
            let count = |status: &str| own.iter().filter(|package| package.status == status).count();
            let cents = |package: &OfferPackage| package.price_cents;
            json!({
                "id": offer.id,
                "number": offer.number,
                "title": offer.title,
                "client": clients.iter().find(|client| client.id == offer.client_id).map(|client| client.display_name()),
                "status": offer.status,
                "sent_at": offer.sent_at.as_ref().map(iso8601),
                "subtotal_cents": own.iter().map(cents).sum::<u64>(),
                "accepted_cents": own.iter().filter(|package| package.status == ACCEPTED).map(cents).sum::<u64>(),
                "counts": {
                    "pending": count(PENDING), "accepted": count(ACCEPTED), "rejected": count(REJECTED),
                },
            })
        })
        .collect();
    let mut active: Vec<(u64, String)> = clients
        .iter()
        .filter(|client| client.archived_at.is_none())
        .map(|client| (client.id, client.display_name()))
        .collect();
    active.sort_by_cached_key(|(_, name)| name.to_lowercase());

    Ok(inertia::render(
        "offers/Index",
        props! {
            offers => rows,
            clients => active.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
        },
    ))
}
