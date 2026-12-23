pub mod actions;
mod app;
pub mod config;
mod console;
pub mod core;
pub mod guides;
pub mod http;
pub mod leaked_password;
pub mod mail;
pub mod mcp;
pub mod models;
pub mod modules;
pub mod oauth;
pub mod palette;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod testing;
pub mod theme;

pub use app::{configure, create, mcp_registry, password_defaults};
