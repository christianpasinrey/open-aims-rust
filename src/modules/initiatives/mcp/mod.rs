//! The initiative tools of the AIMS MCP server (PHP: `App\Modules\Initiatives\Mcp\Tools\*`).
//!
//! `initiatives-create` calls [`create_initiative`](crate::modules::initiatives::write::create_initiative),
//! the function the web route calls, with PHP's tool slug (`SlugStyle::Mcp`: `Str::slug(name)-xxxxxx`,
//! no probe, no completion stamp). The owner is checked here, as the page checks it there.

mod initiatives_create;
mod initiatives_list;
mod initiatives_projects;
mod initiatives_update;
mod named;

use crate::mcp::Tool;

/// The initiative tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(initiatives_list::InitiativesList),
        Box::new(initiatives_create::InitiativesCreate),
        Box::new(initiatives_update::InitiativesUpdate),
        Box::new(initiatives_projects::InitiativesProjects),
    ]
}

fn initiative_url(slug: &str) -> String {
    format!("/initiatives/{slug}")
}
