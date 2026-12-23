//! The fork's `ViewsDelete`: the page's delete of one's own view, in two steps.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::own_named_view;
use crate::mcp::validation::{Rules, confirmed, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::views::write::delete_view;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Delete a saved issue view for good (only its author may; issues are not touched). Two steps: a call without `confirm: true` deletes NOTHING and says which view would go — read it to the user, then repeat with `confirm: true`. Pick the view by name or id from `views-list`.";

const RULES: Rules = &[("view", "required|string|max:200"), ("confirm", "sometimes|boolean")];

pub struct ViewsDelete;

#[async_trait]
impl Tool for ViewsDelete {
    fn name(&self) -> &'static str {
        "views-delete"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "view": { "description": "View name (case ignored) or id.", "type": "string" },
        "confirm": { "description": "true only after the user confirmed what a first call without it read back.", "type": "boolean" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["view"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(views_delete(ctx, &arguments)).await)
    }
}

async fn views_delete(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ViewsDelete, arguments)?;
    let view = own_named_view(&ws, &args.get("view").map(php_string).unwrap_or_default()).await?;
    if !confirmed(&args) {
        let audience = if view.scope == "personal" {
            String::new()
        } else {
            format!(" {}", laravel::lang::get!("Everyone who uses it will stop seeing it."))
        };
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been deleted. The view “:name” (:scope) would go, and it cannot be undone.:audience Confirm it with the user and repeat with view: “:id” and confirm: true.",
            name = view.name,
            scope = view.scope,
            audience = audience,
            id = view.id
        )));
    }
    delete_view(&ws, &view).await?;
    Ok(json!({
        "summary": laravel::lang::get!("View “:name” deleted.", name = view.name),
        "deleted": { "id": view.id, "name": view.name },
    }))
}
