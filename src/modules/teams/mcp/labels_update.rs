//! The fork's `LabelsUpdate`: the labels page's edit.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_label;
use crate::mcp::validation::{Rules, hex_color, php_string, php_trim, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::labels::handlers::{EditLabel, save_label};
use crate::modules::workspaces::mcp::resolve::require_admin;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use laravel::validation::{InvalidInput, Sometimes};

const DESCRIPTION: &str = "Rename a label or change its color or description (workspace owners/admins only, like the web). Pick the label by `label` = its current name (case ignored) or id from `labels-list`; pass `team_key` when several teams have a label with that name. Issues keep the label. To create labels use `labels-ensure`; to delete one, `labels-delete`.";

const RULES: Rules = &[
    ("label", "required|string|max:80"),
    ("team_key", "nullable|string|max:80"),
    ("name", "sometimes|required|string|max:80"),
    ("color", "sometimes|required|string|max:9|regex:/^#?[0-9A-Fa-f]{3,8}$/"),
    ("description", "sometimes|nullable|string|max:255"),
];

pub struct LabelsUpdate;

#[async_trait]
impl Tool for LabelsUpdate {
    fn name(&self) -> &'static str {
        "labels-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "label": { "description": "Current label name (case ignored) or its id.", "type": "string" },
        "team_key": { "description": "Team key, needed only when several teams have a label with that name.", "type": "string" },
        "name": { "description": "New name.", "type": "string" },
        "color": { "description": "Hex color, e.g. \"#22c55e\".", "type": "string" },
        "description": { "description": "New description. Empty string clears it.", "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["label"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(labels_update(ctx, &arguments)).await)
    }
}

async fn labels_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let args = validate(&LabelsUpdate, arguments)?;
    let (team, label) = named_label(&ws, &args).await?;
    if !["name", "color", "description"]
        .iter()
        .any(|field| args.present(field).is_some())
    {
        return Err(ToolError::message(laravel::lang::get!(
            "There is nothing to change: pass at least one of :fields.",
            fields = "name, color, description"
        )));
    }
    let edit = EditLabel {
        name: args.get("name").map_or(Sometimes::Missing, |name| {
            Sometimes::Present(php_trim(&php_string(name)).to_owned())
        }),
        color: args
            .get("color")
            .map_or(Sometimes::Missing, |color| Sometimes::Present(hex_color(color))),
        description: args
            .present("description")
            .map_or(Sometimes::Missing, |text| Sometimes::Present(text_or_null(text))),
    };
    let saved = save_label(&ws, &label, edit).await.map_err(|error| {
        if error.downcast_ref::<InvalidInput>().is_some() {
            ToolError::message(laravel::lang::get!(
                ":team already has a label with that name. Nothing has changed.",
                team = team.key
            ))
        } else {
            error.into()
        }
    })?;
    Ok(json!({
        "summary": laravel::lang::get!("Label “:label” of :team updated.", label = saved.name, team = team.key),
        "label": {
            "id": saved.id,
            "team_key": team.key,
            "name": saved.name,
            "color": saved.color,
            "description": saved.description,
        },
    }))
}
