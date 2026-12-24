//! The offer a call names: its number, its id or words of its title. Never a guess.

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::names::{has_words, listed};
use crate::mcp::validation::php_trim;
use crate::modules::clients::mcp::named::clients;
use crate::modules::offers::models::Offer;

pub(super) async fn named_offer(ws: &CurrentWorkspace, reference: &str) -> Result<Offer, ToolError> {
    let reference = php_trim(reference);
    let mut offers = ws.query::<Offer>().order_by(Offer::number.desc()).get().await?;
    let exact = offers
        .iter()
        .position(|offer| offer.number == reference)
        .or_else(|| offers.iter().position(|offer| offer.id.to_string() == reference));
    if let Some(at) = exact {
        return Ok(offers.swap_remove(at));
    }
    // "001", "2026 1": the digits of a number, as said.
    let digits: String = reference.chars().filter(char::is_ascii_digit).collect();
    let matches: Vec<&Offer> = offers
        .iter()
        .filter(|offer| {
            has_words(&format!("{} {}", offer.title, offer.number), reference)
                || (digits.len() >= 3 && offer.number.replace('-', "").ends_with(&digits))
        })
        .collect();
    match matches.as_slice() {
        [offer] => Ok((*offer).clone()),
        [] => Err(ToolError::message(laravel::lang::get!(
            "No offer matches “:text”. Use offers-list to see their numbers.",
            text = reference
        ))),
        several => {
            let clients = clients(ws).await?;
            Err(ToolError::message(laravel::lang::get!(
                "Several offers match “:text”: :candidates. Which one? Repeat with its number.",
                text = reference,
                candidates = listed(several.iter().map(|offer| {
                    let client = clients.get(&offer.client_id).map(|client| client.display_name());
                    format!("{} «{}» ({})", offer.number, offer.title, client.unwrap_or_default())
                }))
            )))
        }
    }
}
