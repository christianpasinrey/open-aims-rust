//! PHP: `App\Modules\Graphs\Mcp\Tools\GraphsDelete`.
//!
//! The workspace, the rules, the graph through the door (another workspace's id answers as a missing
//! one), then `confirm`, which must be JSON `true` exactly (D74, PHP's strict `!== true`: `1` and
//! `"1"` pass the `boolean` rule and still get the confirmation text). The write is
//! [`delete_graph`]: one root transaction that locks the graph first; a graph deleted since the
//! read answers `Graph {id} not found.` and nothing is written. Guests are
//! refused before anything is read.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::graphs_get::{found_graph, not_found};
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::graphs::lifecycle::delete_graph;
use crate::modules::workspaces::mcp::resolve::{require_editor, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Delete a graph with its references and edges. Canonical nodes stay, \
     because other graphs may still use them. Requires confirm=true.";

const RULES: Rules = &[("id", "required|integer|min:1"), ("confirm", "nullable|boolean")];

pub struct GraphsDelete;

#[async_trait]
impl Tool for GraphsDelete {
    fn name(&self) -> &'static str {
        "graphs-delete"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "id": { "description": "Graph id.", "type": "integer" },
                "confirm": { "description": "Must be true.", "type": "boolean" },
                "workspace_slug": { "description": "Workspace slug; see `current`.", "type": "string" },
            },
            "type": "object",
            "required": ["id"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(graphs_delete(ctx, &arguments)).await)
    }
}

async fn graphs_delete(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&GraphsDelete, arguments)?;
    let graph = found_graph(&ws, args.get("id")).await?;
    if args.get("confirm") != Some(&Value::Bool(true)) {
        return Err(ToolError::message(format!(
            "Pass confirm=true to delete graph {} ('{}').",
            graph.id, graph.title
        )));
    }
    if !delete_graph(&ws, &graph).await? {
        return Err(not_found(args.get("id")));
    }
    Ok(json!({ "deleted": true, "id": graph.id, "title": graph.title }))
}
