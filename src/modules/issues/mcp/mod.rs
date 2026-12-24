pub mod board;
mod board_issue;
mod board_issues;
mod filters;
pub mod graph;
mod inbox_list;
mod issues_archive;
mod issues_comment;
mod issues_create;
mod issues_delete;
mod issues_get;
mod issues_link;
mod issues_list;
mod issues_resources;
pub mod issues_start;
mod issues_transition;
mod issues_update;
pub mod labels_ensure;
mod labels_list;
pub mod lookup;
mod stories_save;

use crate::mcp::Tool;

/// The issues module's MCP tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(inbox_list::InboxList),
        Box::new(issues_list::IssuesList),
        Box::new(issues_get::IssuesGet),
        Box::new(board_issues::BoardIssues),
        Box::new(board_issue::BoardIssue),
        Box::new(issues_create::IssuesCreate),
        Box::new(issues_update::IssuesUpdate),
        Box::new(issues_transition::IssuesTransition),
        Box::new(issues_start::IssuesStart),
        Box::new(issues_archive::IssuesArchive),
        Box::new(issues_delete::IssuesDelete),
        Box::new(issues_comment::IssuesComment),
        Box::new(stories_save::StoriesSave),
        // After issues-comment, where PHP lists it.
        Box::new(issues_link::IssuesLink),
        Box::new(issues_resources::IssuesResources),
        Box::new(labels_list::LabelsList),
        Box::new(labels_ensure::LabelsEnsure),
    ]
}
