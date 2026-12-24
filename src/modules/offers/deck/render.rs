//! The presentation as a page of its own: the slides plus the player around them.

use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::marks::Facts;
use super::store;
use crate::core::workspace::Reads;
use crate::modules::offers::models::{Offer, OfferDeck};
use crate::theme::Theme;

/// Embedded because the page may load nothing.
static FONT: LazyLock<String> =
    LazyLock::new(|| STANDARD.encode(include_bytes!("../../../../resources/decks/geist.woff2")));

pub async fn page(reads: &Reads, offer: &Offer, deck: &OfferDeck) -> laravel::Result<Response> {
    let nonce = laravel::str::random(32);
    let theme = laravel::resolve::<Theme>().await?;
    let slides = deck.slide_list()?;
    let facts = Facts::load(reads, offer).await?;
    // Saved before this check, or the offer changed since: nothing unchecked is shown.
    let filled = match store::filled(&facts, &slides).await? {
        Ok(filled) => filled,
        Err(refusal) => return Err(laravel::abort_with(409, refusal)),
    };
    let slides: Vec<Value> = slides
        .iter()
        .zip(filled)
        .map(|(slide, html)| {
            json!({
                "title": slide.title,
                "layout": slide.layout,
                "html": html,
            })
        })
        .collect();
    let html = view(
        "decks.show",
        data! {
            title => deck.title,
            nonce => nonce,
            font => FONT.as_str(),
            css => deck.css,
            slides => slides,
            paper => theme.slides.paper,
            text => theme.slides.text,
            accent => theme.slides.accent,
            on_accent => theme.slides.on_accent,
        },
    )
    .render()?;

    // Opaque origin, only the player's own script, nothing loaded from or sent outside.
    // `allow-modals` is for the print dialog of "Guardar en PDF".
    let policy = format!(
        "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-modals; default-src 'none'; \
         script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; \
         form-action 'none'; frame-ancestors 'self'"
    );
    Ok(html
        .into_response()
        .with_header("content-type", "text/html; charset=UTF-8")
        .with_header("x-content-type-options", "nosniff")
        .with_header("referrer-policy", "no-referrer")
        .with_header("cache-control", "private, no-store")
        .with_header("content-security-policy", policy))
}
