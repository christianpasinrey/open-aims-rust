//! The offer tools of the AIMS MCP server, from HaTRuM's fork. They call the functions the pages call.

mod named;
mod offers_deck_get;
mod offers_deck_save;
mod present;

use crate::mcp::Tool;

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(offers_deck_get::OffersDeckGet),
        Box::new(offers_deck_save::OffersDeckSave),
    ]
}
