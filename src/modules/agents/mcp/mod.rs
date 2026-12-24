mod agents_list;
mod agents_queue_order;
mod issues_ask;
mod issues_handoff;
mod issues_next;

use crate::mcp::Tool;

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(agents_list::AgentsList),
        Box::new(issues_next::IssuesNext),
        Box::new(issues_ask::IssuesAsk),
        Box::new(issues_handoff::IssuesHandoff),
        Box::new(agents_queue_order::AgentsQueueOrder),
    ]
}
