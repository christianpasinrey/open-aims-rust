//! Agents, from HaTRuM's fork: teammates that work over MCP with their own tokens. They take work
//! from their queue, ask a person when they must, and are told by a webhook when something changes.

pub mod handoff;
pub mod identity;
mod manage;
mod mcp;
pub mod models;
pub mod notify;
mod page;
pub mod queue;
pub mod routes;
pub mod webhook_target;
pub mod who_answers;

pub use mcp::tools;
