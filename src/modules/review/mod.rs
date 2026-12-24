//! The review of the work, from HaTRuM's fork: acceptance criteria, questions a person answers,
//! deliveries they approve or return, variants to choose from, ideas to accept, and `/decide`,
//! where all of it waits.

pub mod criteria;
pub mod deliveries;
pub mod evidence;
mod handlers;
pub mod ideas;
mod mcp;
pub mod metrics;
pub mod models;
mod page;
pub mod panel;
pub mod questions;
pub mod routes;
pub mod variants;

pub use mcp::tools;
