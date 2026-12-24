use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_int;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::changes::queries::Map;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "The change map of the workspace, from its GitHub pull requests: collisions (open pull requests that touch the same files, with their issues) and activity by module over `days` (default 30): pull requests, open ones, files, lines, share of test files and pull requests that change code without tests. Says so when GitHub is not connected. Read `summary` aloud.";

const RULES: Rules = &[("days", "nullable|integer|min:1|max:180")];

pub struct ChangesMap;

#[async_trait]
impl Tool for ChangesMap {
    fn name(&self) -> &'static str {
        "changes-map"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "days": {"description": "Days to look back, 1 to 180 (default 30).", "type": "integer"},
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
        ToolError::output(Box::pin(changes_map(ctx, &arguments)).await)
    }
}

const DEFAULT_DAYS: i64 = 30;
const MODULES_READ: usize = 3;

async fn changes_map(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&ChangesMap, arguments)?;
    let days = args.filled("days").map_or(DEFAULT_DAYS, php_int);
    let map = Map::of(&ws, days).await?;

    let mut answer = map.json();
    answer["summary"] = json!(summary(&map));
    Ok(answer)
}

fn summary(map: &Map) -> String {
    if !map.connected {
        return laravel::lang::get!(
            "GitHub is not connected to this workspace, so the change map has no data. Connect it in the workspace settings, under GitHub."
        );
    }
    if map.pulls == 0 {
        return laravel::lang::get!(
            "No pull requests in the last :days days. Repositories connected: :repos.",
            days = map.days,
            repos = map.repos
        );
    }
    let modules: Vec<&str> = map.modules.iter().take(MODULES_READ).map(String::as_str).collect();
    let mut said = laravel::lang::get!(
        "Last :days days: pull requests: :total, open: :open.",
        days = map.days,
        total = map.pulls,
        open = map.open
    );
    said.push(' ');
    said.push_str(&match map.collisions {
        0 => laravel::lang::get!("No open branches collide."),
        count => laravel::lang::get!("Collisions between open branches: :count.", count = count),
    });
    if !modules.is_empty() {
        said.push(' ');
        said.push_str(&laravel::lang::get!(
            "Most movement: :modules.",
            modules = modules.join(", ")
        ));
    }
    said
}
