//! PHP: `App\Modules\Graphs\Mcp\Tools\GraphsImpact`.
//!
//! The workspace, the rules, the graph through the door (another workspace's id answers `Graph {id}
//! not found.` as a missing one), then [`analyse`] at `depth` (default 2).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::graphs_get::found_graph;
use crate::mcp::validation::{Rules, php_int, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::graphs::impact::analyse;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Impact of a graph on the workspace map — call it right after \
     graphs-attach stage=planned. Seeds are the references the graph marks modified or removed. \
     Returns: affected nodes (whoever calls, reads, listens to, renders, extends, implements or \
     tests a seed, plus readers of data a seed writes and listeners of events it dispatches) with \
     their distance and the relation that reaches them; counts by context and role; tests_to_run; \
     collisions with open issues, milestones or projects whose graphs touch the same nodes; and \
     signature_changes against what other graphs recorded. depth 1–3 (default 2).";

const RULES: Rules = &[
    ("graph_id", "required|integer|min:1"),
    ("depth", "nullable|integer|min:1|max:3"),
];

pub struct GraphsImpact;

#[async_trait]
impl Tool for GraphsImpact {
    fn name(&self) -> &'static str {
        "graphs-impact"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "graph_id": { "description": "Graph to analyse (usually the planned one).", "type": "integer" },
                "depth": { "description": "How many steps to follow: 1 to 3, default 2.", "type": "integer" },
                "workspace_slug": { "description": "Workspace slug; see `current`.", "type": "string" },
            },
            "type": "object",
            "required": ["graph_id"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(graphs_impact(ctx, &arguments)).await)
    }
}

async fn graphs_impact(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&GraphsImpact, arguments)?;
    let graph = found_graph(&ws, args.get("graph_id")).await?;
    let depth = args.get("depth").map_or(2, php_int);
    let depth = u8::try_from(depth.clamp(1, 3)).unwrap_or(2);
    Ok(analyse(&ws, &graph, depth).await?)
}
