use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_string;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::mcp::lookup::{Guess, named_by_text};
use crate::modules::review::deliveries::NotPending;
use crate::modules::review::variants;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Record which variant of an intent wins and WHY (humans only). Approves the winner, cancels the other variants (their deliveries, mockups and videos stay as part of the record) and completes the intent. `winner`: the variant letter (\"B\") or identifier. Spanish `summary`.";

const RULES: Rules = &[
    ("identifier", "required|string|max:255"),
    ("winner", "required|string|max:255"),
    ("rationale", "required|string|max:10000"),
];

pub struct DecisionsRecord;

#[async_trait]
impl Tool for DecisionsRecord {
    fn name(&self) -> &'static str {
        "decisions-record"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": {"description": "The intent issue.", "type": "string"},
                "winner": {"description": "Variant letter (\"B\") or identifier.", "type": "string"},
                "rationale": {"description": "Why this one: what you saw that decided it.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["identifier", "winner", "rationale"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(decisions_record(ctx, &arguments)).await)
    }
}

async fn decisions_record(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    if ctx.user.is_agent {
        return Err(ToolError::message(laravel::lang::get!(
            "A person takes the decision. Leave your recommendation as a comment with issues-comment."
        )));
    }
    require_editor(&ws)?;
    let args = validate(&DecisionsRecord, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let named = named_by_text(&ws, &text("identifier"), Guess::Never).await?;
    let identifier_of = |number: u64| format!("{}-{number}", named.team.key);

    let variants = variants::of(&ws, &named.issue).await?;
    let wanted = text("winner").trim().to_uppercase();
    let winner = variants.iter().find(|variant| {
        variant.variant_label.as_ref() == Some(&wanted) || identifier_of(variant.number).to_uppercase() == wanted
    });
    let Some(winner) = winner else {
        let known: Vec<String> = variants
            .iter()
            .map(|variant| {
                let letter = variant.variant_label.as_deref().unwrap_or_default();
                format!("{letter} ({})", identifier_of(variant.number))
            })
            .collect();
        return Err(ToolError::message(laravel::lang::get!(
            "There is no variant “:name”. Variants: :variants",
            name = text("winner"),
            variants = known.join(", ")
        )));
    };
    variants::decide(&ws, &named.issue, winner, &text("rationale"))
        .await
        .map_err(NotPending::or_failure)?;

    let identifier = identifier_of(winner.number);
    Ok(json!({
        "intent": named.identifier(),
        "winner": identifier,
        "summary": laravel::lang::get!(
            "Decided: variant :letter (:identifier) wins. The others are cancelled and what they handed in stays on record.",
            letter = winner.variant_label.as_deref().unwrap_or_default(),
            identifier = identifier
        ),
    }))
}
