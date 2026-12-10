pub mod actions;
mod app;
pub mod config;
mod console;
pub mod core;
pub mod events;
pub mod http;
pub mod listeners;
pub mod mail;
pub mod mcp;
pub mod models;
pub mod modules;
pub mod oauth;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod testing;

pub use app::{configure, create, mcp_registry, password_defaults};
