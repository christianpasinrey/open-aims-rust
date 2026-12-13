//! PHP: `App\Modules\Graphs\Mcp\Tools\GraphsAttach`.
//!
//! The workspace, then the owner rules, then the owner, then the payload (PHP's `Arr::only` of the
//! eight graph keys), its edges and what PHP's write would fail on (D61), and only then the write.
//! Each refusal is a tool error with PHP's text; a payload problem reads `Invalid graph: …`.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::graphs::ingest::{ingest, unknown_endpoints};
use crate::modules::graphs::models::{GraphEdge, GraphReference};
use crate::modules::graphs::owner::{OwnerGone, describe_owners, gone_text, resolve_owner};
use crate::modules::graphs::payload::{InvalidGraph, unwritable, validate as validate_payload};
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Attach a graph of code references to an issue, project or milestone. \
     Nodes are canonical per workspace (file, class, function, resource), so graphs from \
     different work merge into one map. Sending a graph again with the same title for the same \
     owner REPLACES it and bumps its version. Graph: title, summary, stage (planned before \
     coding | implemented after | observed for existing code), repo (e.g. \"open-aims\"), ref \
     (branch or commit). Every reference needs: id, file (repo-relative path), context, role, \
     change (added|modified|removed|read), description, purpose, summary and functions (may be \
     empty). With class: namespace and class_type too. Every function needs: name, signature, \
     visibility, summary. resources[] (tables, columns, routes, events…) need id, type, name, \
     description, change. edges[]: from/to as reference id, \"refId#function\", resource id or \
     an existing canonical key; relation in calls, reads, writes, dispatches, listens, renders, \
     extends, implements, uses, tests, routes_to, migrates. Read aims://guides/graphs for \
     vocabularies and a full example.";

const RULES: Rules = &[
    ("owner_type", "required|string|in:issue,project,milestone"),
    ("owner", "required|string|max:255"),
    ("project_slug", "nullable|string|max:200"),
];

/// The payload keys PHP passes on (`Arr::only`).
const PAYLOAD_KEYS: [&str; 8] = [
    "title",
    "summary",
    "stage",
    "repo",
    "ref",
    "references",
    "resources",
    "edges",
];

pub struct GraphsAttach;

#[async_trait]
impl Tool for GraphsAttach {
    fn name(&self) -> &'static str {
        "graphs-attach"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "owner_type": { "description": "issue | project | milestone", "type": "string" },
                "owner": {
                    "description": "Issue identifier (\"DER-69\"), project slug, or milestone id / name (a \
                         name needs project_slug).",
                    "type": "string",
                },
                "project_slug": {
                    "description": "Project of the milestone when owner is a milestone name.",
                    "type": "string",
                },
                "title": { "description": "Unique per owner; the same title replaces the graph.", "type": "string" },
                "summary": { "description": "What this work changes, in one or two sentences.", "type": "string" },
                "stage": { "description": "planned | implemented | observed", "type": "string" },
                "repo": { "description": "Repository prefix for node keys, e.g. \"open-aims\".", "type": "string" },
                "ref": { "description": "Branch or commit the references point at.", "type": "string" },
                "references": {
                    "description": "Code references: {id, file, context, role, change, description, \
                         purpose, summary, functions[], namespace?, class?, class_type?, extends?, \
                         implements?[], language?}. functions[]: {name, signature, visibility, summary, \
                         change?, lines?[start,end], side_effects?[], throws?[]}.",
                    "type": "array",
                },
                "resources": {
                    "description": "Non-code nodes: {id, type, name, description, change}.",
                    "type": "array",
                },
                "edges": { "description": "{from, to, relation, label?}.", "type": "array" },
                "workspace_slug": {
                    "description": "Workspace slug. Omit only when the user belongs to a single workspace \
                         — when omitted the FIRST membership by id is used, which may not be the one the \
                         user means. Get valid slugs from `current`.",
                    "type": "string",
                },
            },
            "type": "object",
            "required": ["owner_type", "owner", "title", "summary", "stage", "repo", "ref", "references"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &[
            "title",
            "summary",
            "stage",
            "repo",
            "ref",
            "references",
            "resources",
            "edges",
            "workspace_slug",
        ]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(graphs_attach(ctx, arguments)).await)
    }
}

fn invalid(problems: Vec<String>) -> ToolError {
    ToolError::message(InvalidGraph(problems).to_string())
}

async fn graphs_attach(ctx: &McpContext, arguments: Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(&arguments)?).await?;
    let args = validate(&GraphsAttach, &arguments)?;
    let owner_type = args.get("owner_type").map(php_string).unwrap_or_default();
    let owner_text = args.get("owner").map(php_string).unwrap_or_default();
    let project_slug = args.get("project_slug").map(php_string);
    drop(args);

    let owner = resolve_owner(&ws, &owner_type, &owner_text, project_slug.as_deref())
        .await?
        .map_err(ToolError::message)?;

    // `Arr::only` without a copy: the arguments are this call's own, so the other keys are dropped
    // and the payload keeps the order the client wrote (final security review I1: a deep copy of up
    // to 2 MiB of JSON per call).
    let mut payload = arguments;
    if let Value::Object(fields) = &mut payload {
        fields.retain(|key, _| PAYLOAD_KEYS.contains(&key.as_str()));
    }
    let graph_payload = validate_payload(&payload).map_err(|invalid| ToolError::message(invalid.to_string()))?;
    let problems = unknown_endpoints(&ws, &graph_payload).await?;
    if !problems.is_empty() {
        return Err(invalid(problems));
    }
    let problems = unwritable(&graph_payload, &payload);
    if !problems.is_empty() {
        return Err(invalid(problems));
    }

    let graph = match ingest(&ws, &owner, &graph_payload, ctx.user.id).await {
        Ok(graph) => graph,
        Err(error) if error.downcast_ref::<OwnerGone>().is_some() => {
            return Err(ToolError::message(gone_text(
                &owner_type,
                &owner_text,
                project_slug.as_deref(),
            )));
        }
        Err(error) => return Err(error.into()),
    };

    let key = (graph.owner_type.clone(), graph.owner_id);
    let described = describe_owners(&ws, std::slice::from_ref(&key)).await?;
    let references = ws
        .query::<GraphReference>()
        .filter(GraphReference::graph_id.eq(graph.id))
        .count()
        .await?;
    let edges = ws
        .query::<GraphEdge>()
        .filter(GraphEdge::graph_id.eq(graph.id))
        .count()
        .await?;
    Ok(json!({
        "id": graph.id,
        "owner": described.get(&key).cloned().unwrap_or(Value::Null),
        "title": graph.title,
        "stage": graph.stage,
        "version": graph.version,
        "references": references,
        "edges": edges,
    }))
}
