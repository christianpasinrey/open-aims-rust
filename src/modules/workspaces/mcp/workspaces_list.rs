//! PHP: `App\Modules\Workspaces\Mcp\Tools\WorkspacesList`.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::core::workspace::{member_counts_of, memberships_of};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::workspaces::mcp::resolve::available_workspaces;

const DESCRIPTION: &str = "List every workspace the authenticated user belongs to (id, name, slug, the user's role, and member count). Use this when the user has more than one workspace, or to discover a slug to pass as `workspace_slug`. The `current` tool also returns this list as `available_workspaces`.";

pub struct WorkspacesList;

#[async_trait]
impl Tool for WorkspacesList {
    fn name(&self) -> &'static str {
        "workspaces-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    async fn call(&self, ctx: &McpContext, _arguments: Value) -> ToolOutput {
        ToolError::output(workspaces_list(ctx).await)
    }
}

async fn workspaces_list(ctx: &McpContext) -> Result<Value, ToolError> {
    let roles: HashMap<u64, String> = memberships_of(ctx.user.id)
        .await?
        .into_iter()
        .map(|membership| (membership.workspace_id, membership.role.clone()))
        .collect();
    let member_counts = member_counts_of(ctx.user.id).await?;

    let data: Vec<Value> = available_workspaces(ctx)
        .await?
        .iter()
        .map(|workspace| {
            json!({
                "id": workspace.id,
                "name": workspace.name,
                "slug": workspace.slug,
                "role": roles.get(&workspace.id),
                "member_count": member_counts.get(&workspace.id),
            })
        })
        .collect();

    Ok(json!({ "data": data }))
}
