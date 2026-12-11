mod issues_create;
mod issues_list;

use crate::mcp::Tool;

/// The issues module's MCP tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(issues_list::IssuesList), Box::new(issues_create::IssuesCreate)]
}
