mod board_overview;
mod current;
pub mod members;
pub mod resolve;
mod search;

pub use board_overview::{MAX_ACTIVE_CYCLES, MAX_PROJECTS, MAX_TEAMS, MAX_WORKSPACES};

use crate::mcp::Tool;

/// The workspaces module's MCP tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(current::Current),
        Box::new(board_overview::BoardOverview),
        Box::new(search::Search),
    ]
}
