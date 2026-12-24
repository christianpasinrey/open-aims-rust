//! `{{marks}}` in a slide, filled from the offer each time it is shown: a presentation can never quote
//! a price the offer does not have. They are Spanish because the slides are.

use std::collections::HashMap;
use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::storage;
use laravel::time::civil::Date;
use regex::{Captures, Regex};

use crate::core::workspace::Reads;
use crate::modules::clients::models::Client;
use crate::modules::offers::models::{Offer, OfferImage, OfferPackage};
use crate::modules::offers::money::spoken_euros;

pub const DISK: &str = "local";

const MONTHS: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];

static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\s*([^{}]+?)\s*\}\}").expect("a valid pattern"));
static OF_PACKAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^paquete:(\d+)\.(titulo|descripcion|precio|plazo)$").expect("a valid pattern"));

/// The facts of an offer the marks stand for.
pub struct Facts {
    offer: Offer,
    client: String,
    packages: Vec<OfferPackage>,
    images: HashMap<u64, OfferImage>,
}

impl Facts {
    pub async fn load(reads: &Reads, offer: &Offer) -> laravel::Result<Self> {
        let client = reads
            .query::<Client>()
            .filter(Client::id.eq(offer.client_id))
            .first()
            .await?;
        let packages = reads
            .query::<OfferPackage>()
            .filter(OfferPackage::offer_id.eq(offer.id))
            .order_by(OfferPackage::position)
            .order_by(OfferPackage::id)
            .get()
            .await?;
        let images = reads
            .query::<OfferImage>()
            .filter(OfferImage::offer_id.eq(offer.id))
            .get()
            .await?;
        Ok(Self {
            client: client.map(|client| client.display_name()).unwrap_or_default(),
            packages: packages.into_iter().map(|package| as_quoted(offer, package)).collect(),
            images: images.into_iter().map(|image| (image.id, image)).collect(),
            offer: offer.clone(),
        })
    }

    /// The marks of `html` that mean nothing for this offer.
    pub fn unknown(&self, html: &str) -> Vec<String> {
        let mut unknown: Vec<String> = Vec::new();
        for found in MARK.captures_iter(html) {
            let mark = &found[1];
            let known = match image_id(mark) {
                Some(id) => self.images.contains_key(&id),
                None => self.value(mark).is_some(),
            };
            if !known && !unknown.iter().any(|other| other == mark) {
                unknown.push(mark.to_owned());
            }
        }
        unknown
    }

    /// The images `slides` use, as `data:` URLs: the page loads nothing.
    pub async fn embedded(&self, slides: &[&str]) -> laravel::Result<HashMap<u64, String>> {
        let mut embedded = HashMap::new();
        let used = slides
            .iter()
            .flat_map(|html| MARK.captures_iter(html))
            .filter_map(|found| image_id(&found[1]));
        for id in used {
            if let Some(image) = self.images.get(&id)
                && !embedded.contains_key(&id)
            {
                let bytes = storage::disk(DISK)?.get(&image.path).await?;
                embedded.insert(id, format!("data:{};base64,{}", image.mime, STANDARD.encode(bytes)));
            }
        }
        Ok(embedded)
    }

    /// How many bytes the marks of `html` become: one repeated mark can stand for megabytes. Counting
    /// stops past `limit`.
    pub fn weight(&self, html: &str, limit: u64) -> u64 {
        let mut bytes = 0;
        for found in MARK.captures_iter(html) {
            bytes += match image_id(&found[1]) {
                Some(id) => self
                    .images
                    .get(&id)
                    .map_or(0, |image| u64::from(image.size).div_ceil(3) * 4),
                None => self.value(&found[1]).map_or(0, |value| value.len() as u64),
            };
            if bytes > limit {
                break;
            }
        }
        bytes
    }

    pub fn fill(&self, html: &str, embedded: &HashMap<u64, String>) -> String {
        MARK.replace_all(html, |found: &Captures<'_>| {
            let value = match image_id(&found[1]) {
                Some(id) => embedded.get(&id).cloned(),
                None => self.value(&found[1]),
            };
            value.unwrap_or_else(|| "—".to_owned())
        })
        .into_owned()
    }

    fn value(&self, mark: &str) -> Option<String> {
        if let Some(found) = OF_PACKAGE.captures(mark) {
            let at: usize = found[1].parse().ok()?;
            let package = self.packages.get(at.checked_sub(1)?)?;
            return Some(match &found[2] {
                "titulo" => escape(&package.title),
                "descripcion" => escape(package.description.as_deref().unwrap_or_default()),
                "precio" => euros(package.price_cents),
                _ => package.lead_time_days.map_or_else(|| "por acordar".to_owned(), days),
            });
        }
        let net: u64 = self.packages.iter().map(|package| package.price_cents).sum();
        let vat: u64 = self
            .packages
            .iter()
            .map(|package| package.vat_cents(self.offer.vat_rate))
            .sum();
        Some(match mark {
            "cliente" => escape(&self.client),
            "oferta.numero" => escape(&self.offer.number),
            "oferta.titulo" => escape(&self.offer.title),
            "validez" => self.offer.valid_until.map_or_else(
                || "sin fecha de caducidad".to_owned(),
                |last| format!("válida hasta el {}", spoken(last)),
            ),
            "iva" => format!("{} %", self.offer.vat_rate),
            "total" => euros(net),
            "total_iva" => euros(net + vat),
            "paquetes" => self.price_table(net),
            _ => return None,
        })
    }

    fn price_table(&self, net: u64) -> String {
        let rows: String = self
            .packages
            .iter()
            .map(|package| {
                format!(
                    "<tr><td>{}</td><td>{}</td><td class=\"num\">{}</td></tr>",
                    escape(&package.title),
                    package.lead_time_days.map(days).unwrap_or_default(),
                    euros(package.price_cents)
                )
            })
            .collect();
        format!(
            "<table class=\"paquetes\"><thead><tr><th>Paquete</th><th>Plazo</th><th class=\"num\">Precio sin IVA</th></tr></thead><tbody>{rows}</tbody><tfoot><tr><td>Total</td><td></td><td class=\"num\">{}</td></tr></tfoot></table>",
            euros(net)
        )
    }
}

/// Once the offer is sent, what was frozen on sending: the same the client reads and accepts.
fn as_quoted(offer: &Offer, mut package: OfferPackage) -> OfferPackage {
    if !offer.is_draft() && package.snapshot.is_some() {
        let frozen = package.frozen();
        package.title = frozen.title;
        package.description = frozen.description;
        package.price_cents = frozen.price_cents;
        package.lead_time_days = frozen.lead_time_days;
    }
    package
}

fn image_id(mark: &str) -> Option<u64> {
    mark.strip_prefix("imagen:")?.parse().ok()
}

fn days(days: u16) -> String {
    if days == 1 {
        "1 día".to_owned()
    } else {
        format!("{days} días")
    }
}

/// `1.200 €`, `999,50 €`, never cut between the figure and its unit.
fn euros(cents: u64) -> String {
    spoken_euros(cents).replace(' ', "\u{a0}")
}

/// `3 de enero de 2027`
fn spoken(day: Date) -> String {
    format!(
        "{} de {} de {}",
        day.day(),
        MONTHS[usize::from(day.month().unsigned_abs()) - 1],
        day.year()
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}
