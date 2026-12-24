//! The offer tools of the AIMS MCP server, from HaTRuM's fork. They call the functions the pages call.

mod briefing;
mod fields;
mod named;
mod offers_create;
mod offers_deck_get;
mod offers_deck_save;
mod offers_get;
mod offers_list;
mod offers_packages_add;
mod offers_packages_add_sprint;
mod offers_packages_remove;
mod offers_packages_update;
mod offers_send;
mod offers_update;
mod plan_get;
mod plan_reorder;
mod present;

use crate::mcp::Tool;

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(briefing::Briefing),
        Box::new(offers_list::OffersList),
        Box::new(offers_get::OffersGet),
        Box::new(offers_create::OffersCreate),
        Box::new(offers_update::OffersUpdate),
        Box::new(offers_packages_add::OffersPackagesAdd),
        Box::new(offers_packages_update::OffersPackagesUpdate),
        Box::new(offers_packages_add_sprint::OffersPackagesAddSprint),
        Box::new(offers_packages_remove::OffersPackagesRemove),
        Box::new(offers_send::OffersSend),
        Box::new(offers_deck_get::OffersDeckGet),
        Box::new(offers_deck_save::OffersDeckSave),
        Box::new(plan_get::PlanGet),
        Box::new(plan_reorder::PlanReorder),
    ]
}
