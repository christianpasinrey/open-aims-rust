//! The three cycle tools of the AIMS MCP server (PHP: `App\Modules\Cycles\Mcp\Tools\Cycles*`).
//!
//! `cycles-create` calls [`create_cycle`](crate::modules::cycles::write::create_cycle), the function
//! the web route calls, so the numbering and its lock are one implementation. Where PHP lists
//! everything a team has, this port stops at a bound (recorded in `docs/framework-notes.md`, "Task
//! 3.10"): [`MAX_CYCLES`] cycles in a list and [`MAX_ISSUES`] issues in a cycle (the cycle page's own
//! limit).

mod cycles_create;
mod cycles_get;
mod cycles_list;

use laravel::time::Timestamp;

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::{Tool, ToolError};
use crate::modules::cycles::lookup::team_from_query;
use crate::modules::cycles::models::Cycle;
use crate::modules::teams::models::Team;

/// Cycles `cycles-list` returns for a team: the newest starts. PHP returns every cycle.
pub const MAX_CYCLES: u64 = 500;
/// Issues `cycles-get` reads from a cycle, in PHP's order. PHP reads every issue.
/// The one 500-issue cap of the issue lists (the project, milestone and cycle pages and this tool).
pub use crate::modules::projects::lookup::ISSUE_LIMIT as MAX_ISSUES;

/// The cycle tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(cycles_list::CyclesList),
        Box::new(cycles_get::CyclesGet),
        Box::new(cycles_create::CyclesCreate),
    ]
}

/// The team of the workspace the key names (upper-cased as PHP does), or PHP's "Team '{key}' not
/// found." with the key as typed. A key of another workspace is a key nobody has.
async fn team_by_key(ws: &CurrentWorkspace, key: &str) -> Result<Team, ToolError> {
    match team_from_query(ws, Some(key)).await? {
        Ok(team) => Ok(team),
        Err(_) => Err(ToolError::message(format!("Team '{key}' not found."))),
    }
}

/// `starts_at <= now && ends_at >= now`: what the tools call current, whatever `completed_at` says.
fn spans(cycle: &Cycle, now: Timestamp) -> bool {
    cycle.starts_at <= now && cycle.ends_at >= now
}

fn cycle_url(number: u32, team_key: &str) -> String {
    format!("/cycles/{number}?team={team_key}")
}
