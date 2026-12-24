//! The presentation of an offer: HTML slides an agent writes, shown like a slide show. Each save is a
//! new version, and the client only ever sees the one a person chose to show, once the offer is sent.

pub mod handlers;
mod html;
mod marks;
pub mod render;
pub mod store;

/// What an agent needs to know to write a good one.
pub const GUIDE: &str = include_str!("../../../../resources/decks/guide.md");
