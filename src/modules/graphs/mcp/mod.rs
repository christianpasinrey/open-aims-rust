//! The graph tools of the AIMS MCP server (PHP: `App\Modules\Graphs\Mcp\Tools\Graphs*`).
//!
//! `graphs-attach` writes through [`ingest`](super::ingest::ingest) after the owner, the payload and
//! its edges are checked outside the transaction. No tool checks the caller's role (decision D75: as
//! in PHP, a guest attaches, replaces and deletes any graph of the workspace).

mod graphs_attach;
mod graphs_schema;

use crate::mcp::Tool;

/// The graph tools ported so far, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(graphs_schema::GraphsSchema),
        Box::new(graphs_attach::GraphsAttach),
    ]
}
