use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_string;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::mcp::lookup::{Guess, named_by_text};
use crate::modules::review::ideas::{self, Kind};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Decide on a pending idea. People only. decision: \"tarea\" (goes to Pendiente), \"historia\" (user story, goes to the Backlog) or \"descartar\" (cancelled; give the reason so agents learn).";

const RULES: Rules = &[
    ("identifier", "required|string|max:255"),
    ("decision", "required|in:tarea,historia,descartar"),
    ("reason", "nullable|string|max:2000"),
];

pub struct IdeasDecide;

#[async_trait]
impl Tool for IdeasDecide {
    fn name(&self) -> &'static str {
        "ideas-decide"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": {"description": "Idea identifier, e.g. \"LAM-40\".", "type": "string"},
                "decision": {"enum": ["tarea", "historia", "descartar"], "type": "string"},
                "reason": {"description": "Why it is discarded.", "type": "string"},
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
        ToolError::output(Box::pin(ideas_decide(ctx, &arguments)).await)
    }
}

async fn ideas_decide(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    if ctx.user.is_agent {
        return Err(ToolError::message(laravel::lang::get!(
            "A person decides on the ideas. You propose them with ideas-propose."
        )));
    }
    require_editor(&ws)?;
    let args = validate(&IdeasDecide, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let named = named_by_text(&ws, &text("identifier"), Guess::Never).await?;
    let identifier = named.identifier();
    let kind = Kind::parse(&text("decision"));
    let done = match kind {
        Some(kind) => ideas::accept(&ws, &named.issue, &ctx.user, kind).await?,
        None => ideas::discard(&ws, &named.issue, &ctx.user, Some(&text("reason"))).await?,
    };
    if !done {
        return Err(ToolError::message(laravel::lang::get!(
            ":identifier is not an idea waiting for a decision.",
            identifier = identifier
        )));
    }

    Ok(json!({ "identifier": identifier, "summary": ideas::outcome(kind, &identifier) }))
}
