use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_int;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::review::metrics::Metrics;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Quality metrics of the workspace (not velocity): deliveries approved, % approved first time, average review rounds, median hours from intent to decision, issues reopened after done, and pending reviews. `days` window, default 30. Spanish `summary`.";

const RULES: Rules = &[("days", "nullable|integer|min:1|max:365")];

pub struct MetricsGet;

#[async_trait]
impl Tool for MetricsGet {
    fn name(&self) -> &'static str {
        "metrics-get"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "days": {"description": "Window in days (default 30).", "type": "integer"},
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
        ToolError::output(Box::pin(metrics_get(ctx, &arguments)).await)
    }
}

async fn metrics_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&MetricsGet, arguments)?;
    let metrics = Metrics::of(&ws, args.get("days").map_or(30, php_int)).await?;
    let mut answer = json!({ "summary": metrics.sentence() });
    if let (Some(answer), Value::Object(numbers)) = (answer.as_object_mut(), metrics.json()) {
        answer.extend(numbers);
    }
    Ok(answer)
}
