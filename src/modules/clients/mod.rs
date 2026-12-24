//! The clients of a workspace, from HaTRuM's fork: their data, their projects and who of them signs in
//! to the portal.

mod access;
mod list;
mod lookup;
pub mod mails;
pub(crate) mod mcp;
pub mod models;
pub mod notify;
mod portal;
mod preview;
mod projects;
pub mod routes;
mod show;
mod write;

pub use mcp::tools;
