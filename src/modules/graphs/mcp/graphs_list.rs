//! PHP: `App\Modules\Graphs\Mcp\Tools\GraphsList`.
//!
//! The workspace, the owner rules and the owner (as `graphs-attach`), then the owner's graphs through
//! [`owner_graphs`]: ordered by title in the column's collation, at most
//! [`MAX_OWNER_GRAPHS`](crate::modules::graphs::read::MAX_OWNER_GRAPHS) of them (D69; `count` stays
//! exact and `truncated: true` is added only when the list was cut). A constant number of queries.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::graphs::owner::{describe_owners, resolve_owner};
use crate::modules::graphs::read::owner_graphs;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List the graphs attached to an issue, project or milestone: id, title, \
     stage, version, repo, ref, summary, contexts and reference / edge counts. Compact on \
     purpose — call graphs-get for the references themselves.";

const RULES: Rules = &[
    ("owner_type", "required|string|in:issue,project,milestone"),
    ("owner", "required|string|max:255"),
    ("project_slug", "nullable|string|max:200"),
];

pub struct GraphsList;

#[async_trait]
impl Tool for GraphsList {
    fn name(&self) -> &'static str {
        "graphs-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "owner_type": { "description": "issue | project | milestone", "type": "string" },
                "owner": {
                    "description": "Issue identifier, project slug, or milestone id / name.",
                    "type": "string",
                },
                "project_slug": {
                    "description": "Project of the milestone when owner is a milestone name.",
                    "type": "string",
                },
                "workspace_slug": { "description": "Workspace slug; see `current`.", "type": "string" },
            },
            "type": "object",
            "required": ["owner_type", "owner"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(graphs_list(ctx, &arguments)).await)
    }
}

async fn graphs_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&GraphsList, arguments)?;
    let owner_type = args.get("owner_type").map(php_string).unwrap_or_default();
    let owner_text = args.get("owner").map(php_string).unwrap_or_default();
    let project_slug = args.get("project_slug").map(php_string);
    let owner = resolve_owner(&ws, &owner_type, &owner_text, project_slug.as_deref())
        .await?
        .map_err(ToolError::message)?;

    let key = (owner.owner_type().to_owned(), owner.owner_id());
    let listed = owner_graphs(&ws, owner.owner_type(), owner.owner_id()).await?;
    let described = describe_owners(&ws, std::slice::from_ref(&key)).await?;
    let truncated = listed.truncated();
    let graphs: Vec<Value> = listed
        .graphs
        .into_iter()
        .map(|listed| {
            let graph = listed.graph;
            json!({
                "id": graph.id,
                "title": graph.title,
                "stage": graph.stage,
                "version": graph.version,
                "repo": graph.repo,
                "ref": graph.ref_,
                "summary": graph.summary,
                "contexts": listed.contexts,
                "references": listed.references,
                "edges": listed.edges,
                "updated_at": graph.updated_at.as_ref().map(iso8601),
            })
        })
        .collect();
    let mut answer = json!({
        "owner": described.get(&key).cloned().unwrap_or(Value::Null),
        "count": listed.count,
        "graphs": graphs,
    });
    if truncated {
        answer["truncated"] = json!(true);
    }
    Ok(answer)
}
