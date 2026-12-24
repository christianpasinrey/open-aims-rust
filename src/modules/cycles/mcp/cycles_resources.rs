//! The fork's `CyclesResources`: the links of a sprint. The writes are the page's.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_cycle;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::cycles::models::{Cycle, CycleResource};
use crate::modules::cycles::resources::{add_link, remove};
use crate::modules::media::forms::LinkForm;
use crate::modules::media::mcp::{Resource, named_resource};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List, add or remove the LINKS attached to a cycle (a sprint) — the \"Recursos\" box of the sprint page (specs, dashboards, recordings…). `action`: \"list\", \"add\" (needs `name` and an http/https `url`) or \"remove\" (pick the link by `resource` = its name, url or id from \"list\"). Files are uploaded and removed on the web only. Address the sprint with `team_key` (optional with one team) and `cycle` (number or \"current\").";

const RULES: Rules = &[
    ("action", "required|in:list,add,remove"),
    ("team_key", "nullable|string|max:16"),
    ("cycle", "nullable"),
    ("name", "required_if:action,add|nullable|string|max:200"),
    ("url", "required_if:action,add|nullable|string|url:http,https|max:1024"),
    ("resource", "required_if:action,remove|nullable|string|max:1024"),
];

pub struct CyclesResources;

#[async_trait]
impl Tool for CyclesResources {
    fn name(&self) -> &'static str {
        "cycles-resources"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "action": { "description": "\"list\", \"add\" or \"remove\".", "enum": ["list", "add", "remove"], "type": "string" },
        "team_key": { "description": "Team key (e.g. \"ENG\"). Optional when the workspace has a single team.", "type": "string" },
        "cycle": { "description": "Sprint number within the team (e.g. \"3\") or \"current\" for the sprint running today. Defaults to \"current\".", "type": "string" },
        "name": { "description": "add: link title.", "type": "string" },
        "url": { "description": "add: http(s) URL.", "type": "string" },
        "resource": { "description": "remove: the link's name, url or id (from \"list\").", "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["action"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(cycles_resources(ctx, &arguments)).await)
    }
}

async fn cycles_resources(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&CyclesResources, arguments)?;
    let (team, cycle) = named_cycle(&ws, &args).await?;
    let owner = laravel::lang::get!(":team sprint :number", team = team.key, number = cycle.number);
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();

    let done = match text("action").as_str() {
        "add" => {
            let link = add_link(
                &ws,
                &cycle,
                LinkForm {
                    name: text("name"),
                    url: text("url"),
                },
            )
            .await?;
            Some(laravel::lang::get!(
                "Link “:link” saved on :owner.",
                link = link.name,
                owner = owner
            ))
        }
        "remove" => {
            let all = resources_of(&ws, &cycle).await?;
            let link = named_resource(&all, php_trim(&text("resource")), &owner)?;
            link.require_link()?;
            remove(&ws, &cycle, link.id).await?;
            Some(laravel::lang::get!(
                "Link “:link” (:url) removed from :owner.",
                link = link.name,
                url = link.url.as_deref().unwrap_or_default(),
                owner = owner
            ))
        }
        _ => None,
    };
    let resources = resources_of(&ws, &cycle).await?;
    Ok(json!({
        "summary": done.unwrap_or_else(|| laravel::lang::get!(
            "Resources of :owner: :count.",
            owner = owner,
            count = resources.len()
        )),
        "resources": resources.iter().map(Resource::json).collect::<Vec<_>>(),
    }))
}

async fn resources_of(ws: &CurrentWorkspace, cycle: &Cycle) -> laravel::Result<Vec<Resource>> {
    let rows = ws
        .query::<CycleResource>()
        .filter(CycleResource::cycle_id.eq(cycle.id))
        .order_by(CycleResource::id)
        .get()
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| Resource {
            id: row.id,
            kind: row.kind,
            name: row.name,
            url: row.url,
        })
        .collect())
}
