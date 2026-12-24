use laravel::http::{StatusCode, UploadedFile};
use laravel::prelude::*;
use laravel::time::ToSpan;
use laravel::url;
use laravel::validation::InvalidInput;
use serde_json::json;

use super::{render, store};
use crate::core::workspace::{CurrentWorkspace, memberships_of};
use crate::http::route_id::route_id_or_404;
use crate::http::toast;
use crate::models::User;
use crate::modules::offers::lookup::{NOT_ALLOWED, offer_by_id};
use crate::modules::offers::models::{Offer, OfferDeck};

const UPLOAD_MINUTES: i64 = 30;

pub async fn show(ws: CurrentWorkspace, Params((offer, deck)): Params<(String, String)>) -> laravel::Result<Response> {
    let (offer, deck) = named(&ws, &offer, &deck).await?;
    render::page(&ws.reads(), &offer, &deck).await
}

pub async fn share(ws: CurrentWorkspace, Params((offer, deck)): Params<(String, String)>) -> laravel::Result<Redirect> {
    let (offer, deck) = named(&ws, &offer, &deck).await?;
    ws.require_editor(NOT_ALLOWED)?;
    store::share(&ws, &offer, &deck).await?;
    toast::success(if offer.is_draft() {
        laravel::lang::get!(
            "The client will see version :version when you send the offer.",
            version = deck.version
        )
    } else {
        laravel::lang::get!(
            "The client now sees version :version in their portal.",
            version = deck.version
        )
    })?;

    Ok(Redirect::back())
}

pub async fn hide(ws: CurrentWorkspace, Params(offer): Params<String>) -> laravel::Result<Redirect> {
    let offer = offer_by_id(&ws, &offer).await?;
    ws.require_editor(NOT_ALLOWED)?;
    store::hide(&ws, &offer).await?;
    toast::success(laravel::lang::get!("The client no longer sees the presentation."))?;

    Ok(Redirect::back())
}

#[laravel::query]
pub struct UploadLink {
    workspace: u64,
    user: u64,
}

/// The signature decided who may send it.
#[laravel::input]
#[validate(anyone)]
struct NewImage {
    file: Option<UploadedFile>,
}

/// Where an agent uploads the images of a presentation: its shell does not have the MCP client's
/// token, so the link itself says, signed, who it was given to.
pub async fn upload(
    Params(offer): Params<String>,
    Query(link): Query<UploadLink>,
    request: Request,
) -> laravel::Result<Response> {
    let ws = uploader(&link).await?;
    let offer = offer_by_id(&ws, &offer).await?;
    let form: NewImage = request.validate().await?;
    let refused =
        |message: String| Ok((StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "message": message }))).into_response());
    let Some(file) = form.file else {
        return refused(laravel::lang::get!("Send the image in the field `file`."));
    };
    if file.size() > store::MAX_IMAGE_BYTES {
        return refused(laravel::lang::get!("The image must not be greater than 2 MB."));
    }
    match store::add_image(&ws, &offer, file).await {
        Ok(image) => Ok((
            StatusCode::CREATED,
            Json(json!({
                "id": image.id,
                "use": format!("<img src=\"{{{{imagen:{}}}}}\" alt=\"\">", image.id),
            })),
        )
            .into_response()),
        Err(error) => match error.downcast_ref::<InvalidInput>() {
            Some(invalid) => refused(invalid.errors().values().flatten().next().cloned().unwrap_or_default()),
            None => Err(error),
        },
    }
}

pub fn upload_url(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<String> {
    url::temporary_signed_route(
        upload,
        UPLOAD_MINUTES.minutes(),
        [
            ("offer", offer.id),
            ("workspace", ws.workspace().id),
            ("user", ws.user_id()),
        ],
    )
}

/// The link outlives a change of role: whoever it was given to must still be able to edit offers.
async fn uploader(link: &UploadLink) -> laravel::Result<CurrentWorkspace> {
    let user = User::query()
        .filter(User::id.eq(link.user) & User::client_id.is_null() & User::disabled_at.is_null())
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let workspace = memberships_of(user.id)
        .await?
        .iter()
        .map(|membership| (*membership.workspace).clone())
        .find(|workspace| workspace.id == link.workspace)
        .ok_or_else(|| laravel::abort(404))?;
    CurrentWorkspace::for_member(workspace, user.id)
        .await?
        .filter(CurrentWorkspace::is_editor)
        .ok_or_else(|| laravel::abort(404))
}

async fn named(ws: &CurrentWorkspace, offer: &str, deck: &str) -> laravel::Result<(Offer, OfferDeck)> {
    let offer = offer_by_id(ws, offer).await?;
    let deck = match route_id_or_404(deck)? {
        Some(id) => {
            ws.query::<OfferDeck>()
                .filter(OfferDeck::id.eq(id) & OfferDeck::offer_id.eq(offer.id))
                .first()
                .await?
        }
        None => None,
    };
    Ok((offer, deck.ok_or_else(|| laravel::abort(404))?))
}
