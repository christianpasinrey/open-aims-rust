//! PHP: `App\Modules\Workspaces\Mcp\Tools\Current`.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::resolve::{WORKSPACE_SLUG_DESCRIPTION, available_workspaces, resolve_workspace, workspace_slug};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::models::Team;
use crate::modules::workspaces::models::WorkspaceMember;

const DESCRIPTION: &str = "Orientation tool — call this FIRST. Returns the active workspace (id, name, slug), \
     the teams it contains (key + name + icon), its member count, and `available_workspaces`: EVERY \
     workspace the authenticated user can reach, each with {slug, name, is_active}. When \
     `available_workspaces` holds more than one entry the caller MUST pass an explicit `workspace_slug` \
     on every later tool call, because omitting it falls back to the first membership by id, which may \
     not be the workspace the user means.";

pub struct Current;

#[async_trait]
impl Tool for Current {
    fn name(&self) -> &'static str {
        "current"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
        })
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(current(ctx, &arguments).await)
    }
}

async fn current(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let workspace = ws.workspace();

    let teams = ws.query::<Team>().order_by(Team::name).get().await?;
    let member_count = ws.query::<WorkspaceMember>().count().await?;
    let available = available_workspaces(ctx).await?;

    Ok(json!({
        "id": workspace.id,
        "name": workspace.name,
        "slug": workspace.slug,
        "member_count": member_count,
        "teams": teams.iter().map(|team| json!({
            "key": team.key,
            "name": team.name,
            "icon": team.icon,
            "color": team.color,
            "description": team.description,
        })).collect::<Vec<_>>(),
        "available_workspaces": available.iter().map(|other| json!({
            "slug": other.slug,
            "name": other.name,
            "is_active": other.id == workspace.id,
        })).collect::<Vec<_>>(),
        "you": {
            "name": ctx.user.name,
            "is_agent": ctx.user.is_agent,
            "hint": ctx.user.is_agent.then(|| laravel::lang::get!(
                "You are an agent: ask for work with issues-next, ask with issues-ask and follow the instructions they give you."
            )),
        },
        "agent_instructions": workspace.agent_instructions,
    }))
}
