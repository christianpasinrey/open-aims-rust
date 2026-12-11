//! PHP: `App\Modules\Teams\Mcp\Tools\TeamsCreate`.

use async_trait::async_trait;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use crate::mcp::validation::{php_string, php_trim};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::provisioner::{NewTeam, create_team, key_exists, normalize_key};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Create a team in the active workspace (owner/admin only). Seeds the default workflow \
     states. Auto-generates a key from the name if none is given.";

pub struct TeamsCreate;

#[async_trait]
impl Tool for TeamsCreate {
    fn name(&self) -> &'static str {
        "teams-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "name": { "description": "Team name.", "type": "string" },
                "key": { "description": "Optional uppercase key (<=8). Auto-generated if omitted.", "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["name"],
        })
    }

    /// PHP runs no `Validator`: it reads `name` and `key` with `$request->get(..)` and checks them by hand.
    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["name", "key", "workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(teams_create(ctx, &arguments).await)
    }
}

async fn teams_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    if !matches!(ws.role(), "owner" | "admin") {
        return Err(ToolError::message("Only owners or admins can create teams."));
    }

    // `trim((string) $request->get('name'))`: a list or an object is PHP's "Array to string
    // conversion", which Laravel turns into an exception.
    let name = match arguments.get("name") {
        Some(Value::Array(_) | Value::Object(_)) => return Err(ToolError::failed("name is not a string")),
        Some(name) => php_string(name),
        None => String::new(),
    };
    let name = php_trim(&name);
    if name.is_empty() {
        return Err(ToolError::message("name is required."));
    }

    // Only a string key counts; anything else is ignored and the key is generated from the name.
    let key = arguments.get("key").and_then(Value::as_str);
    let stored_key = key.filter(|key| !key.is_empty()).map(normalize_key);
    let taken = |key: &str| ToolError::message(format!("Team key '{key}' already exists in this workspace."));
    if let Some(stored) = &stored_key
        && key_exists(&ws, stored).await?
    {
        return Err(taken(stored));
    }

    let created = create_team(
        &ws,
        NewTeam {
            name: name.to_owned(),
            key: key.map(str::to_owned),
            color: None,
            icon: None,
        },
    )
    .await;
    let team = match (created, &stored_key) {
        (Ok(team), _) => team,
        // A concurrent create took the key between the check and the insert.
        (Err(error), Some(stored)) if error.downcast_ref::<InvalidInput>().is_some() => return Err(taken(stored)),
        (Err(error), _) => return Err(error.into()),
    };

    Ok(json!({ "key": team.key, "name": team.name }))
}
