use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, validate};
use crate::mcp::validation::{php_int, php_string};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::mcp::lookup::{Guess, named_by_text};
use crate::modules::review::variants;
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Try several versions instead of debating: creates 2–5 variants (A, B, C…) of an intent as sub-issues with its acceptance criteria, each optionally assigned (`assignees`: names, e.g. agents, one per variant). Each variant is built and handed in (issues-submit) like any issue; then a human compares them on \"Para decidir\" and the winner is recorded with decisions-record. Spanish `summary`.";

const RULES: Rules = &[
    ("identifier", "required|string|max:255"),
    ("count", "nullable|integer|min:2|max:5"),
    ("assignees", "nullable|array|max:5"),
    ("assignees.*", "nullable|string|max:255"),
    ("brief", "nullable|string|max:5000"),
];

pub struct VariantsCreate;

#[async_trait]
impl Tool for VariantsCreate {
    fn name(&self) -> &'static str {
        "variants-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": {"description": "The intent issue, e.g. \"LAM-275\".", "type": "string"},
                "count": {"description": "How many variants, 2–5 (default: one per assignee, or 3).", "type": "integer"},
                "assignees": {"description": "One per variant: agent name, email or \"me\".", "items": {"type": "string"}, "type": "array"},
                "brief": {"description": "Extra direction for all variants (what to explore).", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["identifier"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(variants_create(ctx, &arguments)).await)
    }
}

const USUAL: usize = 3;

async fn variants_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&VariantsCreate, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let named = named_by_text(&ws, &text("identifier"), Guess::Never).await?;
    let mut assignees = Vec::new();
    for name in args.items("assignees") {
        let name = if name.is_null() {
            String::new()
        } else {
            php_string(name)
        };
        assignees.push(workspace_member(&ws, Some(&name), ctx.user.id).await?.map_err(|()| {
            ToolError::message(laravel::lang::get!(
                "“:name” is not in this workspace. See the names with agents-list.",
                name = name
            ))
        })?);
    }
    let count = match args.filled("count").map(php_int) {
        Some(count) => usize::try_from(count).unwrap_or(USUAL),
        None if assignees.is_empty() => USUAL,
        None => assignees.len(),
    };
    let made = variants::create(
        &ws,
        &named.team,
        &named.issue,
        count,
        &assignees,
        args.filled("brief").map(php_string).as_deref(),
    )
    .await?
    .map_err(|refusal| ToolError::Message(refusal.message()))?;

    let names: Vec<String> = made
        .iter()
        .map(|variant| format!("{}-{}", named.team.key, variant.number))
        .collect();
    Ok(json!({
        "intent": named.identifier(),
        "variants": made
            .iter()
            .zip(&names)
            .map(|(variant, name)| json!({ "label": variant.variant_label, "identifier": name }))
            .collect::<Vec<_>>(),
        "summary": laravel::lang::get!(
            ":count variants of :identifier: :names.",
            count = made.len(),
            identifier = named.identifier(),
            names = names.join(", ")
        ),
    }))
}
