pub mod board;
mod board_issue;
mod board_issues;
mod filters;
pub mod graph;
mod inbox_list;
mod issues_create;
mod issues_get;
mod issues_list;
mod labels_list;
// ---- Task 2.8 ----
mod issues_archive;
mod issues_comment;
mod issues_delete;
pub mod issues_start;
pub mod labels_ensure;
mod lookup;
// ---- end Task 2.8 ----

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
        // ---- Task 2.8 ----
        Box::new(issues_start::IssuesStart),
        Box::new(issues_archive::IssuesArchive),
        Box::new(issues_delete::IssuesDelete),
        Box::new(issues_comment::IssuesComment),
        // ---- end Task 2.8 ----
        Box::new(labels_list::LabelsList),
        // ---- Task 2.8 ----
        Box::new(labels_ensure::LabelsEnsure),
        // ---- end Task 2.8 ----
    ]
}
