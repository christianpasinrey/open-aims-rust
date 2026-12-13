//! The graph tools of the AIMS MCP server (PHP: `App\Modules\Graphs\Mcp\Tools\Graphs*`).
//!
//! `graphs-attach` writes through [`ingest`](super::ingest::ingest) after the owner, the payload and
//! its edges are checked outside the transaction. No tool checks the caller's role (decision D75: as
//! in PHP, a guest attaches, replaces and deletes any graph of the workspace). `graphs-list` and `graphs-get`
//! read through [`read`](super::read); `graphs-delete` writes through
//! [`lifecycle::delete_graph`](super::lifecycle::delete_graph). `graphs-map` asks
//! [`map_query`](super::map_query) and [`scope`](super::scope), `graphs-impact`
//! [`impact`](super::impact).

mod graphs_attach;
mod graphs_delete;
mod graphs_get;
mod graphs_impact;
mod graphs_list;
mod graphs_map;
mod graphs_schema;

use crate::mcp::Tool;

/// The graph tools ported so far, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(graphs_schema::GraphsSchema),
        Box::new(graphs_attach::GraphsAttach),
        Box::new(graphs_list::GraphsList),
        Box::new(graphs_get::GraphsGet),
        Box::new(graphs_delete::GraphsDelete),
        Box::new(graphs_map::GraphsMap),
        Box::new(graphs_impact::GraphsImpact),
    ]
}
