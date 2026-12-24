use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_string;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::projects::mcp::named::named_project;
use crate::modules::review::ideas;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Ideas proposed for the projects and what was decided: pendiente, tarea, historia or descartada (with the reason). Read it before ideas-propose so you do not propose again what was turned down.";

const RULES: Rules = &[
    ("project_slug", "nullable|string|max:255"),
    ("status", "nullable|in:todas,pendiente,tarea,historia,descartada"),
];

pub struct IdeasList;

#[async_trait]
impl Tool for IdeasList {
    fn name(&self) -> &'static str {
        "ideas-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project_slug": {"description": "Only this project.", "type": "string"},
                "status": {"enum": ["todas", "pendiente", "tarea", "historia", "descartada"], "description": "Default: todas.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(ideas_list(ctx, &arguments)).await)
    }
}

const MOST: usize = 200;
const LONGEST_WHY: usize = 400;

async fn ideas_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&IdeasList, arguments)?;
    let project_id = match args.filled("project_slug").map(php_string) {
        Some(slug) => Some(named_project(&ws, &slug).await?.project.id),
        None => None,
    };
    let status = args.filled("status").map(php_string);
    let status = status.as_deref().filter(|status| *status != "todas");
    let shown: Vec<Value> = ideas::shown(&ws, ideas::all(&ws, project_id).await?)
        .await?
        .iter()
        .filter(|idea| status.is_none_or(|status| idea.status == status))
        .take(MOST)
        .map(|idea| idea.json(LONGEST_WHY))
        .collect();

    Ok(json!({ "count": shown.len(), "ideas": shown }))
}
