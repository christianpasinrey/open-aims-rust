mod teams_create;
mod teams_list;

use crate::mcp::Tool;

/// The teams module's MCP tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(teams_create::TeamsCreate), Box::new(teams_list::TeamsList)]
}
