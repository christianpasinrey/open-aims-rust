//! Saving, showing and hiding the presentation of an offer, and its images.

use std::sync::LazyLock;

use laravel::db;
use laravel::http::UploadedFile;
use laravel::lang;
use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use regex::Regex;
use serde_json::{Value, json};

use super::html;
use super::marks::{DISK, Facts};
use crate::core::workspace::{CurrentWorkspace, Reads};
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::offers::models::{Offer, OfferDeck, OfferImage, Slide};

pub const LAYOUTS: [&str; 3] = ["portada", "normal", "seccion"];
pub const MAX_IMAGE_BYTES: u64 = 2 * 1024 * 1024;

const MAX_IMAGES: u64 = 20;
/// More than this does not fit on a slide at a readable size.
const MAX_WORDS: usize = 150;
const MAX_BYTES: usize = 1_500_000;
/// With its marks filled: every image an offer takes, once each, and some room.
const MAX_FILLED_BYTES: u64 = 64 * 1024 * 1024;
/// Versions kept besides the one the client sees.
const KEEP: u32 = 15;
/// Told from the file's bytes, never from its name: no SVG, no HTML.
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

static TYPED_PRICE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\d\s*(&nbsp;|\x{A0})?(€|euros?\b)").expect("a valid pattern"));

#[derive(Fill)]
#[fills(OfferDeck)]
struct NewDeck {
    offer_id: u64,
    version: u32,
    title: String,
    slides: String,
    css: Option<String>,
    created_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(OfferDeck)]
struct Shared {
    shared_at: Option<Timestamp>,
    shared_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(OfferImage)]
struct NewImage {
    offer_id: u64,
    path: String,
    mime: String,
    name: String,
    size: u32,
    created_by_user_id: Option<u64>,
}

pub async fn latest(reads: &Reads, offer: &Offer) -> laravel::Result<Option<OfferDeck>> {
    reads
        .query::<OfferDeck>()
        .filter(OfferDeck::offer_id.eq(offer.id))
        .order_by(OfferDeck::version.desc())
        .first()
        .await
}

/// The version the client sees; the offer must be sent too.
pub async fn shared(reads: &Reads, offer: &Offer) -> laravel::Result<Option<OfferDeck>> {
    reads
        .query::<OfferDeck>()
        .filter(OfferDeck::offer_id.eq(offer.id) & OfferDeck::shared_at.is_not_null())
        .first()
        .await
}

pub async fn images(reads: &Reads, offer: &Offer) -> laravel::Result<Vec<OfferImage>> {
    reads
        .query::<OfferImage>()
        .filter(OfferImage::offer_id.eq(offer.id))
        .order_by(OfferImage::id)
        .get()
        .await
}

/// A new version. What is wrong with a slide answers as a validation error of `slides`.
pub async fn save(
    ws: &CurrentWorkspace,
    offer: &Offer,
    title: &str,
    slides: Vec<Slide>,
    css: Option<&str>,
) -> laravel::Result<OfferDeck> {
    let (slides, css) = match checked(slides, css) {
        Ok(checked) => checked,
        Err(refusal) => invalid!(slides => refusal),
    };
    ensure_marks(&ws.reads(), offer, &slides).await?;
    let slides = serde_json::to_string(&slides)?;

    db::transaction(async |_| {
        ws.lock(offer).await?;
        let version = latest(&ws.reads(), offer).await?.map_or(0, |last| last.version) + 1;
        let deck = ws
            .create(NewDeck {
                offer_id: offer.id,
                version,
                title: title.to_owned(),
                slides: slides.clone(),
                css: css.clone(),
                created_by_user_id: Some(ws.user_id()),
            })
            .await?;
        for old in ws
            .query::<OfferDeck>()
            .filter(OfferDeck::offer_id.eq(offer.id) & OfferDeck::shared_at.is_null())
            .filter(OfferDeck::version.le(version.saturating_sub(KEEP)))
            .get()
            .await?
        {
            ws.force_delete(&old).await?;
        }
        Ok(deck)
    })
    .await
}

/// Shows this version, and only this one, to the client.
pub async fn share(ws: &CurrentWorkspace, offer: &Offer, deck: &OfferDeck) -> laravel::Result<()> {
    // A package may have left the offer since the slides were saved.
    ensure_marks(&ws.reads(), offer, &deck.slide_list()?).await?;
    db::transaction(async |_| {
        ws.lock(offer).await?;
        unshare(ws, offer).await?;
        let shared = Shared {
            shared_at: Some(laravel::now().into()),
            shared_by_user_id: Some(ws.user_id()),
        };
        ws.update(deck, shared).await?;
        Ok(())
    })
    .await
}

pub async fn hide(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<()> {
    db::transaction(async |_| {
        ws.lock(offer).await?;
        unshare(ws, offer).await
    })
    .await
}

async fn unshare(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<()> {
    for deck in ws
        .query::<OfferDeck>()
        .filter(OfferDeck::offer_id.eq(offer.id) & OfferDeck::shared_at.is_not_null())
        .get()
        .await?
    {
        let hidden = Shared {
            shared_at: None,
            shared_by_user_id: None,
        };
        ws.update(&deck, hidden).await?;
    }
    Ok(())
}

pub async fn add_image(ws: &CurrentWorkspace, offer: &Offer, file: UploadedFile) -> laravel::Result<OfferImage> {
    let Some(mime) = file.content_type().filter(|mime| IMAGE_TYPES.contains(mime)) else {
        invalid!(file => lang::get!("Only png, jpg, webp or gif images."));
    };
    let mime = mime.to_owned();
    let name: String = file.client_name().chars().take(200).collect();
    let size = u32::try_from(file.size()).unwrap_or(u32::MAX);
    db::transaction(async |_| {
        ws.lock(offer).await?;
        let known = ws
            .query::<OfferImage>()
            .filter(OfferImage::offer_id.eq(offer.id))
            .count()
            .await?;
        if known >= MAX_IMAGES {
            invalid!(file => lang::get!("An offer takes :max images at most.", max = MAX_IMAGES));
        }
        let path = file.store(format!("offers/{}", offer.id)).disk(DISK).await?;
        ws.create(NewImage {
            offer_id: offer.id,
            path,
            mime: mime.clone(),
            name: name.clone(),
            size,
            created_by_user_id: Some(ws.user_id()),
        })
        .await
    })
    .await
}

/// The latest version for the team's page of the offer.
pub async fn present(ws: &CurrentWorkspace, offer: &Offer) -> laravel::Result<Option<Value>> {
    let reads = ws.reads();
    let Some(deck) = latest(&reads, offer).await? else {
        return Ok(None);
    };
    let shared = shared(&reads, offer).await?;
    let by = match deck.created_by_user_id {
        Some(id) => User::find(id).await?,
        None => None,
    };
    Ok(Some(json!({
        "id": deck.id,
        "version": deck.version,
        "title": deck.title,
        "slides": deck.slide_list()?.len(),
        "by": by.as_ref().map(|user| &user.name),
        "by_agent": by.as_ref().is_some_and(|user| user.is_agent),
        "created_at": deck.created_at.as_ref().map(iso8601),
        "url": url(offer, &deck),
        "shared_version": shared.as_ref().map(|shared| shared.version),
        "shared_url": shared.as_ref().map(|shared| url(offer, shared)),
    })))
}

/// The numbers of the slides with an amount written by hand.
pub fn typed_prices(slides: &[Slide]) -> Vec<usize> {
    (1..)
        .zip(slides)
        .filter(|(_, slide)| TYPED_PRICE.is_match(&slide.html))
        .map(|(number, _)| number)
        .collect()
}

fn url(offer: &Offer, deck: &OfferDeck) -> String {
    format!("/offers/{}/presentation/{}", offer.id, deck.id)
}

fn checked(slides: Vec<Slide>, css: Option<&str>) -> Result<(Vec<Slide>, Option<String>), String> {
    let mut clean = Vec::with_capacity(slides.len());
    for (number, slide) in (1..).zip(slides) {
        let html = html::clean(&slide.html, number)?;
        let words = html::words(&html);
        if words > MAX_WORDS {
            return Err(lang::get!(
                "Slide :number: it has :words words and does not fit. :max at most; split it into several.",
                number = number,
                words = words,
                max = MAX_WORDS
            ));
        }
        clean.push(Slide {
            title: slide.title.trim().to_owned(),
            layout: slide.layout,
            html,
        });
    }
    let css = match css.filter(|css| !css.trim().is_empty()) {
        Some(css) => Some(html::css(css, "css")?),
        None => None,
    };
    let bytes = clean.iter().map(|slide| slide.html.len()).sum::<usize>() + css.as_ref().map_or(0, String::len);
    if bytes > MAX_BYTES {
        return Err(lang::get!(
            "The presentation is too heavy. Upload the images to the offer and use :mark instead of pasting them.",
            mark = "{{imagen:ID}}"
        ));
    }
    Ok((clean, css))
}

async fn ensure_marks(reads: &Reads, offer: &Offer, slides: &[Slide]) -> laravel::Result<()> {
    let html: String = slides.iter().map(|slide| format!("{}\n", slide.html)).collect();
    let facts = Facts::load(reads, offer).await?;
    let unknown = facts.unknown(&html);
    if !unknown.is_empty() {
        let marks: Vec<String> = unknown.iter().map(|mark| format!("{{{{{mark}}}}}")).collect();
        invalid!(slides => lang::get!(
            "These marks do not exist in offer :number: :marks.",
            number = offer.number,
            marks = marks.join(", ")
        ));
    }
    if let Err(refusal) = filled(&facts, slides).await? {
        invalid!(slides => refusal);
    }
    Ok(())
}

/// The slides with their marks filled, checked again: a table put inside an SVG changes how a browser
/// reads what comes after it.
pub(super) async fn filled(facts: &Facts, slides: &[Slide]) -> laravel::Result<Result<Vec<String>, String>> {
    let sources: Vec<&str> = slides.iter().map(|slide| slide.html.as_str()).collect();
    if facts.weight(&sources.concat(), MAX_FILLED_BYTES) > MAX_FILLED_BYTES {
        return Ok(Err(lang::get!(
            "The presentation is too heavy with its marks filled: repeat fewer images."
        )));
    }
    let images = facts.embedded(&sources).await?;
    Ok((1..)
        .zip(sources)
        .map(|(number, source)| html::clean(&facts.fill(source, &images), number))
        .collect())
}
