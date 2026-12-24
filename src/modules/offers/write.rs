use laravel::prelude::*;
use laravel::time::civil::Date;

use super::editor::{self, NewOffer, OfferSettings};
use super::lookup::{NOT_ALLOWED, offer_by_id};
use super::{send, show};
use crate::core::workspace::CurrentWorkspace;
use crate::http::toast;

#[laravel::input]
#[validate(authenticated)]
struct StoreOffer {
    client_id: u64,
    project_id: Option<u64>,
    #[validate(required, max_length(200))]
    title: String,
    #[validate(max_length(20000))]
    intro: Option<String>,
    #[validate(max_value(100))]
    vat_rate: Option<u8>,
    valid_until: Option<Date>,
}

#[laravel::input]
#[validate(authenticated)]
struct UpdateOffer {
    #[validate(required, max_length(200))]
    title: String,
    #[validate(max_length(20000))]
    intro: Option<String>,
    #[validate(max_value(100))]
    vat_rate: u8,
    valid_until: Option<Date>,
}

pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    ws.require_editor(NOT_ALLOWED)?;
    let form: StoreOffer = request.validate().await?;
    let offer = editor::create(
        &ws,
        NewOffer {
            client_id: form.client_id,
            project_id: form.project_id,
            title: form.title,
            intro: form.intro,
            vat_rate: form.vat_rate,
            valid_until: form.valid_until,
        },
    )
    .await?;

    Ok(Redirect::route(show::show, offer.id))
}

pub async fn update(
    ws: CurrentWorkspace,
    Params(offer): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let offer = offer_by_id(&ws, &offer).await?;
    ws.require_editor(NOT_ALLOWED)?;
    let form: UpdateOffer = request.validate().await?;
    let settings = OfferSettings {
        title: form.title,
        intro: form.intro,
        vat_rate: form.vat_rate,
        valid_until: form.valid_until,
    };
    editor::update(&ws, &offer, settings).await?;

    Ok(Redirect::back())
}

pub async fn deliver(ws: CurrentWorkspace, Params(offer): Params<String>) -> laravel::Result<Redirect> {
    let offer = offer_by_id(&ws, &offer).await?;
    ws.require_editor(NOT_ALLOWED)?;
    if send::send(&ws, &offer).await? == 0 {
        toast::warning(laravel::lang::get!(
            "Offer :number sent, but nobody of the client has access to the portal. Invite a contact from their page.",
            number = offer.number
        ))?;
    } else {
        toast::success(laravel::lang::get!(
            "Offer :number sent to the client.",
            number = offer.number
        ))?;
    }

    Ok(Redirect::back())
}
