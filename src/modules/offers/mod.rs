//! Offers to a client, from HaTRuM's fork: packages of work with a price that the client accepts or
//! rejects one by one, and the plan the accepted ones are developed in.

pub mod contents;
pub mod coverage;
pub mod deck;
pub mod editor;
pub mod gate;
mod list;
mod lookup;
pub mod mails;
mod mcp;
pub mod models;
pub mod money;
pub mod notify;
mod packages;
pub mod plan;
pub mod routes;
pub mod send;
mod show;
mod write;

pub use mcp::tools;
