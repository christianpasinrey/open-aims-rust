//! Mails about offers, in the language of the interface.

use laravel::mail::{Mailable, Message};

use crate::mail::layout::{Layout, app_link, one_line};

/// To the client's contacts, when an offer is sent.
#[derive(Clone, Debug)]
pub struct OfferSentMail {
    pub number: String,
    pub title: String,
}

impl Mailable for OfferSentMail {
    fn build(&self) -> laravel::Result<Message> {
        Layout {
            subject: one_line(&format!("Nueva oferta {}: {}", self.number, self.title)),
            heading: "Tienes una oferta nueva",
            intro: "Revisa cada paquete y acepta los que quieras. Puedes aceptarlos por separado.".to_owned(),
            badge: Some(&self.number),
            headline: &self.title,
            meta: vec![],
            status: None,
            action_url: app_link(&format!("/portal/ofertas/{}", self.number)),
            action_text: "Ver la oferta",
            footnote: None,
        }
        .message()
    }
}

/// To the team, when a client accepts or rejects a package.
#[derive(Clone, Debug)]
pub struct PackageDecidedMail {
    pub accepted: bool,
    pub package_title: String,
    pub offer_number: String,
    pub offer_id: u64,
    pub client_name: String,
    /// Before VAT, already written in euros.
    pub price: String,
}

impl Mailable for PackageDecidedMail {
    fn build(&self) -> laravel::Result<Message> {
        let verb = if self.accepted { "ha aceptado" } else { "ha rechazado" };
        let (heading, path, action_text) = if self.accepted {
            ("Paquete aceptado", "/plan".to_owned(), "Ver el plan de desarrollo")
        } else {
            (
                "Paquete rechazado",
                format!("/offers/{}", self.offer_id),
                "Ver la oferta",
            )
        };
        Layout {
            subject: one_line(&format!("{} {verb} «{}»", self.client_name, self.package_title)),
            heading,
            intro: format!(
                "{} {verb} el paquete «{}» ({} sin IVA) de la oferta {}.",
                self.client_name, self.package_title, self.price, self.offer_number
            ),
            badge: Some(&self.offer_number),
            headline: &self.package_title,
            meta: vec![],
            status: None,
            action_url: app_link(&path),
            action_text,
            footnote: None,
        }
        .message()
    }
}
