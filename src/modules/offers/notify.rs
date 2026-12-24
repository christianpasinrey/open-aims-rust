//! Tells the team what a client decided, by mail; `telegram::notify` tells the workspace's group.

use laravel::event::{Event, listener};

use super::mails::PackageDecidedMail;
use super::models::{ACCEPTED, Offer, OfferPackage};
use super::money::format_euros;
use crate::core::workspace::EventScope;
use crate::modules::clients::models::Client;
use crate::modules::clients::notify::responsible;
use crate::modules::issues::notify::{error_kind, send};

/// A client accepted or rejected `package`.

#[derive(Clone, Debug, Event)]
pub struct PackageDecided {
    pub package: OfferPackage,
}

#[listener]
pub async fn mail_package_decision(event: Event<PackageDecided>) {
    let package = &event.package;
    if let Err(error) = mail_the_team(package).await {
        tracing::warn!(
            package_id = package.id,
            error_kind = error_kind(&error),
            "package decision mail not sent"
        );
    }
}

async fn mail_the_team(package: &OfferPackage) -> laravel::Result<()> {
    let Some(scope) = EventScope::for_row(package).await? else {
        return Ok(());
    };
    let Some(Decided { offer, client_name }) = decided(&scope, package).await? else {
        return Ok(());
    };
    let mail = PackageDecidedMail {
        accepted: package.status == ACCEPTED,
        package_title: package.title.clone(),
        offer_number: offer.number,
        offer_id: offer.id,
        client_name,
        price: format_euros(package.price_cents),
    };
    for recipient in responsible(&scope, [offer.created_by_user_id, None]).await? {
        send(&recipient, mail.clone()).await?;
    }
    Ok(())
}

pub struct Decided {
    pub offer: Offer,
    pub client_name: String,
}

pub async fn decided(scope: &EventScope, package: &OfferPackage) -> laravel::Result<Option<Decided>> {
    let offer = scope
        .query::<Offer>()
        .filter(Offer::id.eq(package.offer_id))
        .first()
        .await?;
    let Some(offer) = offer else {
        return Ok(None);
    };
    let client = scope
        .query::<Client>()
        .filter(Client::id.eq(offer.client_id))
        .first()
        .await?;
    Ok(client.map(|client| Decided {
        offer,
        client_name: client.display_name(),
    }))
}
