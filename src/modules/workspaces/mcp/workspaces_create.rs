//! PHP: `App\Modules\Workspaces\Mcp\Tools\WorkspacesCreate`.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::core::workspace::JOIN_POLICIES;
use crate::mcp::validation::{php_string, php_trim};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::models::Team;
use crate::modules::teams::provisioner::{DEFAULT_STATES, NewTeam};
use crate::modules::workspaces::provisioner::{
    DEFAULT_JOIN_POLICY, MAX_OWNED_WORKSPACES, create_with_first_team, has_reached_limit,
};

const DESCRIPTION: &str = "Create a NEW workspace owned by the authenticated user. This is the only tool that does not operate inside an existing workspace — it makes one. A workspace is unusable without a team, so an initial team (with the six default workflow states) is created alongside it; name it with `team_name` / `team_key` or it takes the workspace name. The slug is generated, never chosen: use the `slug` in the response as `workspace_slug` on every later call. Creating a workspace is not how you switch boards — to work in one that already exists, call `workspaces-list` and pass its slug instead.";
const MAX_NAME_CHARS: usize = 60;

pub struct WorkspacesCreate;

#[async_trait]
impl Tool for WorkspacesCreate {
    fn name(&self) -> &'static str {
        "workspaces-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "name": { "description": "Workspace name (<=60 chars). The slug is derived from it and made unique.", "type": "string" },
                "join_policy": { "description": "How other users get in: 'open' (anyone joins), 'request' (they ask, an admin approves — the default), 'private' (invite only).", "type": "string" },
                "team_name": { "description": "Name of the initial team. Defaults to the workspace name.", "type": "string" },
                "team_key": { "description": "Uppercase key (<=8) prefixing issue identifiers, e.g. ENG → ENG-1. Auto-generated from the team name if omitted.", "type": "string" },
            },
            "type": "object",
            "required": ["name"],
        })
    }

    /// PHP runs no `Validator`: it reads every argument with `$request->get(..)` and checks it by hand.
    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["name", "join_policy", "team_name", "team_key"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(workspaces_create(ctx, &arguments).await)
    }
}

async fn workspaces_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    // `trim((string) $request->get('name'))`, as in `teams-create`.
    let name = match arguments.get("name") {
        Some(Value::Array(_) | Value::Object(_)) => return Err(ToolError::failed("name is not a string")),
        Some(name) => php_string(name),
        None => String::new(),
    };
    let name = php_trim(&name);
    if name.is_empty() {
        return Err(ToolError::message("name is required."));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(ToolError::message("name must be 60 characters or fewer."));
    }

    // Anything but a string is ignored in the other three, and so is an empty one.
    let text = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
    };
    let join_policy = text("join_policy").unwrap_or(DEFAULT_JOIN_POLICY);
    if !JOIN_POLICIES.contains(&join_policy) {
        return Err(ToolError::message(format!(
            "Unknown join_policy '{join_policy}'. Use one of: {}.",
            JOIN_POLICIES.join(", ")
        )));
    }
    if has_reached_limit(ctx.user.id).await? {
        return Err(ToolError::message(format!(
            "You already own the maximum of {MAX_OWNED_WORKSPACES} workspaces. Delete one or use an existing workspace (see `workspaces-list`)."
        )));
    }

    let team_name = text("team_name")
        .map(php_trim)
        .filter(|team_name| !team_name.is_empty());
    let team = NewTeam {
        name: team_name.unwrap_or(name).to_owned(),
        key: text("team_key").map(str::to_owned),
        color: None,
        icon: None,
    };
    let ws = create_with_first_team(ctx.user.id, name, join_policy, team, &DEFAULT_STATES).await?;
    let team = ws.query::<Team>().order_by(Team::id).first().await?;
    let workspace = ws.workspace();

    Ok(json!({
        "id": workspace.id,
        "name": workspace.name,
        "slug": workspace.slug,
        "join_policy": workspace.join_policy,
        "role": ws.role(),
        "team": team.map(|team| json!({ "key": team.key, "name": team.name })),
        "next": format!("Pass workspace_slug='{}' on every call meant for this workspace.", workspace.slug),
    }))
}
