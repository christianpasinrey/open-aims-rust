use super::models::{Offer, OfferPackage};
use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;

pub const NOT_ALLOWED: &str = "Guests cannot manage offers.";

/// The offer `{offer}` names; another workspace's answers like one that does not exist.
pub async fn offer_by_id(ws: &CurrentWorkspace, raw: &str) -> laravel::Result<Offer> {
    let offer = match route_id_or_404(raw)? {
        Some(id) => ws.query::<Offer>().filter(Offer::id.eq(id)).first().await?,
        None => None,
    };
    offer.ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Offer not found.")))
}

pub async fn package_by_id(ws: &CurrentWorkspace, offer: &Offer, raw: &str) -> laravel::Result<OfferPackage> {
    let package = match route_id_or_404(raw)? {
        Some(id) => {
            ws.query::<OfferPackage>()
                .filter(OfferPackage::id.eq(id) & OfferPackage::offer_id.eq(offer.id))
                .first()
                .await?
        }
        None => None,
    };
    package.ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Package not found.")))
}

/// The packages of an offer, in its order.
pub async fn packages_of(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<Vec<OfferPackage>> {
    ws.query::<OfferPackage>()
        .filter(OfferPackage::offer_id.eq(offer.id))
        .order_by(OfferPackage::position)
        .order_by(OfferPackage::id)
        .get()
        .await
}
