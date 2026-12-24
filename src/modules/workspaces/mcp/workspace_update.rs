//! The fork's `WorkspaceUpdate`: the name and the colour of the settings page.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::resolve::require_admin;
use crate::mcp::validation::{Rules, php_string, php_trim, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::workspaces::handlers::workspaces::EditWorkspace;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use laravel::validation::Sometimes;

const DESCRIPTION: &str = "Rename the workspace or change its color, like its general settings page (workspace owners/admins only). The slug (used in `workspace_slug`) does not change. Pass only what changes.";

const RULES: Rules = &[
    ("name", "sometimes|required|string|max:60"),
    ("color", "sometimes|nullable|string|max:9|regex:/^#?[0-9A-Fa-f]{3,8}$/"),
];

pub struct WorkspaceUpdate;

#[async_trait]
impl Tool for WorkspaceUpdate {
    fn name(&self) -> &'static str {
        "workspace-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "name": { "description": "New workspace name (max 60).", "type": "string" },
        "color": { "description": "Hex color, e.g. \"#6366f1\". Empty string removes it.", "type": "string" },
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
        ToolError::output(Box::pin(workspace_update(ctx, &arguments)).await)
    }
}

async fn workspace_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let args = validate(&WorkspaceUpdate, arguments)?;
    if args.present("name").is_none() && args.present("color").is_none() {
        return Err(ToolError::message(laravel::lang::get!(
            "There is nothing to change: pass at least one of :fields.",
            fields = "name, color"
        )));
    }
    let edit = EditWorkspace {
        name: args.get("name").map_or(Sometimes::Missing, |name| {
            Sometimes::Present(php_trim(&php_string(name)).to_owned())
        }),
        color: args
            .present("color")
            .map_or(Sometimes::Missing, |color| Sometimes::Present(text_or_null(color))),
        telegram_enabled: Sometimes::Missing,
        telegram_chat_id: Sometimes::Missing,
    };
    let workspace = ws.update_workspace_with(move |locked| edit.apply(locked)).await?;
    Ok(json!({
        "summary": laravel::lang::get!("Workspace “:name” updated.", name = workspace.name),
        "workspace": {
            "slug": workspace.slug,
            "name": workspace.name,
            "color": workspace.settings.as_ref().and_then(|settings| settings.get("color")),
        },
    }))
}
