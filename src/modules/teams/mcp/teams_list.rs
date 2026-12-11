//! PHP: `App\Modules\Teams\Mcp\Tools\TeamsList`.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str =
    "List the teams in the active workspace (key, name, color, and a live count of issues in each team).";

pub struct TeamsList;

#[async_trait]
impl Tool for TeamsList {
    fn name(&self) -> &'static str {
        "teams-list"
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
        ToolError::output(teams_list(ctx, &arguments).await)
    }
}

async fn teams_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;

    let teams = ws.query::<Team>().order_by(Team::name).get().await?;

    let mut data = Vec::with_capacity(teams.len());
    for team in &teams {
        // PHP's `withCount('issues')` carries `Issue`'s scopes: soft-deleted issues do not count,
        // archived ones do. Model queries select no aggregate column, so this is one `COUNT(*)`
        // per team through the door, as `GET /workspace/teams` does.
        let issue_count = ws.query::<Issue>().filter(Issue::team_id.eq(team.id)).count().await?;
        data.push(json!({
            "key": team.key,
            "name": team.name,
            "color": team.color,
            "issue_count": issue_count,
        }));
    }
    Ok(json!({ "data": data }))
}
