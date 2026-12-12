mod current;
pub mod members;
pub mod resolve;
mod search;

use crate::mcp::Tool;

/// The workspaces module's MCP tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(current::Current), Box::new(search::Search)]
}
