use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::agents::identity::agents;
use crate::modules::agents::models::AgentProfile;
use crate::modules::agents::queue::Queues;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "The AI agents of the workspace (Claude Code, Grok…): name, what they do, when they last connected, and their queue — issues queued, in progress and waiting for a human reply. To hand work to an agent, assign the issue to it by name (issues-update assignee=\"Claude Code\"); it picks it up with issues-next. Agents plan for each other too: issues-handoff passes work on with a note, agents-queue-order sets the order. Starts with a Spanish `summary`.";

pub struct AgentsList;

#[async_trait]
impl Tool for AgentsList {
    fn name(&self) -> &'static str {
        "agents-list"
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
        ToolError::output(Box::pin(agents_list(ctx, &arguments)).await)
    }
}

async fn agents_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let agents = agents(&ws).await?;
    let profiles = ws.query::<AgentProfile>().get().await?;
    let queues = Queues::load(&ws, agents.iter().map(|agent| agent.id).collect()).await?;

    let mut said = Vec::new();
    let mut rows = Vec::new();
    for agent in &agents {
        let lane = queues.lane(agent.id);
        let profile = profiles.iter().find(|profile| profile.user_id == agent.id);
        said.push(laravel::lang::get!(
            ":name: :working in progress, :queued queued, :waiting waiting for an answer",
            name = agent.name,
            working = lane.working.len(),
            queued = lane.queued.len(),
            waiting = lane.waiting.len()
        ));
        rows.push(json!({
            "name": agent.name,
            "description": profile.and_then(|profile| profile.description.as_ref()),
            "last_seen_at": agent.last_seen_at.as_ref().map(iso8601),
            "webhook": profile.is_some_and(|profile| profile.webhook_url.is_some()),
            "queued": queues.identifiers(&lane.queued),
            "working": queues.identifiers(&lane.working),
            "waiting_for_reply": queues.identifiers(&lane.waiting),
            "in_review": queues.identifiers(&lane.in_review),
        }));
    }
    let summary = if said.is_empty() {
        laravel::lang::get!("There are no agents in this workspace. They are created in Agents.")
    } else {
        format!("{}.", said.join("; "))
    };

    Ok(json!({ "summary": summary, "agents": rows }))
}
