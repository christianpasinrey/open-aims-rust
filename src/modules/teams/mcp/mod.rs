mod labels_delete;
mod labels_update;
pub(crate) mod named;
mod teams_create;
mod teams_list;
mod teams_members;
mod teams_update;

use crate::mcp::Tool;

/// The teams module's MCP tools: PHP's in its listing order, then the fork's.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(teams_create::TeamsCreate),
        Box::new(teams_list::TeamsList),
        Box::new(teams_update::TeamsUpdate),
        Box::new(teams_members::TeamsMembers),
        Box::new(labels_update::LabelsUpdate),
        Box::new(labels_delete::LabelsDelete),
    ]
}
