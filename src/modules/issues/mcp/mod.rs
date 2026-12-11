pub mod board;
mod board_issue;
mod board_issues;
mod filters;
pub mod graph;
mod inbox_list;
mod issues_create;
mod issues_get;
mod issues_link;
mod issues_list;
mod issues_transition;
mod issues_update;
mod labels_list;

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
        // ---- Phase 2 task 7: issues-update, issues-transition ----
        Box::new(issues_update::IssuesUpdate),
        Box::new(issues_transition::IssuesTransition),
        // ---- end task 7 ----
        // ---- Phase 2 task 7: issues-link (PHP lists it after issues-comment) ----
        Box::new(issues_link::IssuesLink),
        // ---- end task 7 ----
        Box::new(labels_list::LabelsList),
    ]
}
