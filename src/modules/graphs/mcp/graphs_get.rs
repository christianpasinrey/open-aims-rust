//! PHP: `App\Modules\Graphs\Mcp\Tools\GraphsGet`.
//!
//! The workspace, the id rule, the graph through the door ([`graph_by_id`]: another workspace's id
//! answers `Graph {id} not found.` as a missing one), then its references and edges through
//! [`graph_detail`]: a constant number of queries. A node the door does not show (a corrupt row
//! pointing at another workspace's node) renders its fields `null`, as PHP's scoped relation does.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::graphs::models::Graph;
use crate::modules::graphs::owner::describe_owners;
use crate::modules::graphs::read::{graph_by_id, graph_detail};
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Fetch one graph with every reference (canonical key, kind, file, \
     namespace, class, function, signature, visibility, resource, context, role, change, \
     description, purpose, summary) and every edge as canonical keys. Use the keys as edge \
     endpoints in graphs-attach to link new graphs to nodes that already exist.";

const RULES: Rules = &[("id", "required|integer|min:1")];

pub struct GraphsGet;

#[async_trait]
impl Tool for GraphsGet {
    fn name(&self) -> &'static str {
        "graphs-get"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "id": { "description": "Graph id from graphs-list or graphs-attach.", "type": "integer" },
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
        ToolError::output(Box::pin(graphs_get(ctx, &arguments)).await)
    }
}

/// The graph a validated `id` names (PHP: `Graph::find((int) $data['id'])`), or the tool's
/// `Graph {id} not found.` with the id as sent.
pub(super) async fn found_graph(
    ws: &crate::core::workspace::CurrentWorkspace,
    id: Option<&Value>,
) -> Result<Graph, ToolError> {
    let key = id.map(php_int).and_then(|id| u64::try_from(id).ok());
    let graph = match key {
        Some(key) => graph_by_id(ws, key).await?,
        None => None,
    };
    graph.ok_or_else(|| not_found(id))
}

pub(super) fn not_found(id: Option<&Value>) -> ToolError {
    ToolError::message(format!("Graph {} not found.", id.map(php_string).unwrap_or_default()))
}

async fn graphs_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&GraphsGet, arguments)?;
    let graph = found_graph(&ws, args.get("id")).await?;

    let key = (graph.owner_type.clone(), graph.owner_id);
    let described = describe_owners(&ws, std::slice::from_ref(&key)).await?;
    let detail = graph_detail(&ws, &graph).await?;
    let references: Vec<Value> = detail
        .references
        .into_iter()
        .map(|(reference, node)| {
            let node = node.as_ref();
            json!({
                "key": node.map(|node| node.key.clone()),
                "kind": node.map(|node| node.kind.clone()),
                "file": node.and_then(|node| node.file_path.clone()),
                "namespace": node.and_then(|node| node.namespace.clone()),
                "class": node.and_then(|node| node.class_name.clone()),
                "function": node.and_then(|node| node.function_name.clone()),
                "signature": node.and_then(|node| node.signature.clone()),
                "visibility": node.and_then(|node| node.visibility.clone()),
                "resource_type": node.and_then(|node| node.resource_type.clone()),
                "resource_name": node.and_then(|node| node.resource_name.clone()),
                "context": reference.context,
                "role": reference.role,
                "change": reference.change,
                "description": reference.description,
                "purpose": reference.purpose,
                "summary": reference.summary,
                "meta": reference.meta,
            })
        })
        .collect();
    let edges: Vec<Value> = detail
        .edges
        .into_iter()
        .map(|drawn| {
            json!({
                "from": drawn.from,
                "to": drawn.to,
                "relation": drawn.edge.relation,
                "label": drawn.edge.label,
            })
        })
        .collect();
    Ok(json!({
        "id": graph.id,
        "owner": described.get(&key).cloned().unwrap_or(Value::Null),
        "title": graph.title,
        "summary": graph.summary,
        "stage": graph.stage,
        "repo": graph.repo,
        "ref": graph.ref_,
        "version": graph.version,
        "updated_at": graph.updated_at.as_ref().map(iso8601),
        "references": references,
        "edges": edges,
    }))
}
