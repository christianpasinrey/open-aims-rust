use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_string;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::mcp::lookup::{Guess, named_by_text};
use crate::modules::review::deliveries::{NotPending, approve, send_back, waiting_for};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Approve or return the pending delivery of an issue. Humans only: agents get an error (quality is signed off by a person). `decision`: \"approve\" completes the issue; \"return\" needs `feedback` and sends it back to whoever did it. Spanish `summary`.";

const RULES: Rules = &[
    ("identifier", "required|string|max:255"),
    ("decision", "required|in:approve,return"),
    ("feedback", "required_if:decision,return|nullable|string|max:10000"),
];

pub struct ReviewsDecide;

#[async_trait]
impl Tool for ReviewsDecide {
    fn name(&self) -> &'static str {
        "reviews-decide"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": {"type": "string"},
                "decision": {"enum": ["approve", "return"], "type": "string"},
                "feedback": {"description": "Required to return: what to change.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["identifier", "decision"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(reviews_decide(ctx, &arguments)).await)
    }
}

async fn reviews_decide(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    if ctx.user.is_agent {
        return Err(ToolError::message(laravel::lang::get!(
            "A person approves or returns a delivery. Leave your review as a comment with issues-comment."
        )));
    }
    require_editor(&ws)?;
    let args = validate(&ReviewsDecide, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let named = named_by_text(&ws, &text("identifier"), Guess::Never).await?;
    let identifier = named.identifier();
    let delivery = waiting_for(&ws, &named.issue).await?.ok_or_else(|| {
        ToolError::message(laravel::lang::get!(
            ":identifier has no delivery waiting for review.",
            identifier = identifier
        ))
    })?;
    let decision = text("decision");
    let summary = if decision == "approve" {
        approve(&ws, &delivery, args.filled("feedback").map(php_string))
            .await
            .map_err(NotPending::or_failure)?;
        laravel::lang::get!(
            "Delivery of :identifier approved; the task is done.",
            identifier = identifier
        )
    } else {
        send_back(&ws, &delivery, &text("feedback"))
            .await
            .map_err(NotPending::or_failure)?;
        laravel::lang::get!(
            "Delivery of :identifier returned with your comments.",
            identifier = identifier
        )
    };

    Ok(json!({ "identifier": identifier, "decision": decision, "summary": summary }))
}
