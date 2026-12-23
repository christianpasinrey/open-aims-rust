mod board_overview;
mod current;
pub mod members;
pub mod resolve;
mod search;
mod workspace_invite;
mod workspace_requests;
mod workspace_update;
mod workspaces_create;
mod workspaces_list;

pub use board_overview::{MAX_PROJECTS, MAX_STATES, MAX_TEAMS, MAX_WORKSPACES};

use crate::mcp::Tool;

/// The workspaces module's MCP tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(current::Current),
        Box::new(board_overview::BoardOverview),
        Box::new(workspaces_list::WorkspacesList),
        Box::new(workspaces_create::WorkspacesCreate),
        Box::new(search::Search),
        Box::new(workspace_update::WorkspaceUpdate),
        Box::new(workspace_invite::WorkspaceInvite),
        Box::new(workspace_requests::WorkspaceRequests),
    ]
}
