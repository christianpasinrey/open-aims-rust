//! The support form a client embeds in their own app, from HaTRuM's fork: what their users send becomes
//! an issue of the project.

mod files;
mod identity;
mod images;
mod intake;
pub mod mails;
pub mod models;
pub mod notify;
pub mod routes;
mod settings;
mod ticket;
mod widget;

pub(crate) use ticket::present;
