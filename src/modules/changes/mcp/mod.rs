mod changes_map;
mod issues_changes;

use crate::mcp::Tool;

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(changes_map::ChangesMap),
        Box::new(issues_changes::IssuesChanges),
    ]
}
