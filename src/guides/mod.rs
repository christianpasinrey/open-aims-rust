//! The MCP server's own documents, which belong to no module: the guides of `resources/list` and the
//! prompts of `prompts/list` (PHP's `App\Mcp\Resources` and `App\Mcp\Prompts`).

mod diagrams;
mod documentation;
mod graphs;
mod planning;
mod prompts;

use crate::mcp::{Prompt, Resource};

/// A static markdown document.
struct Guide {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    uri: &'static str,
    text: &'static str,
}

impl Resource for Guide {
    fn name(&self) -> &'static str {
        self.name
    }

    fn title(&self) -> &'static str {
        self.title
    }

    fn description(&self) -> &'static str {
        self.description
    }

    fn uri(&self) -> &'static str {
        self.uri
    }

    fn mime_type(&self) -> &'static str {
        "text/markdown"
    }

    fn text(&self) -> String {
        self.text.to_owned()
    }
}

/// In PHP's listing order.
pub fn resources() -> Vec<Box<dyn Resource>> {
    vec![
        Box::new(documentation::GUIDE),
        Box::new(planning::GUIDE),
        Box::new(diagrams::GUIDE),
        Box::new(graphs::GUIDE),
    ]
}

/// In PHP's listing order.
pub fn prompts() -> Vec<Box<dyn Prompt>> {
    vec![
        Box::new(prompts::PlanSprint),
        Box::new(prompts::BreakdownEpic),
        Box::new(prompts::WriteIssue),
    ]
}
