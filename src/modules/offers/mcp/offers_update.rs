use async_trait::async_trait;
use serde_json::{Value, json};

use super::fields::{last_day, small};
use super::named::named_draft;
use super::present::told;
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, php_trim, text_of, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::offers::editor::{OfferSettings, update};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Change a DRAFT offer's header: title, intro, vat_rate (percentage) or valid_until (YYYY-MM-DD; empty string clears it). Only the fields you pass change. A sent offer is frozen and is refused. `offer` is its number (\"2026-001\"), words of its title, or its id (several matches are an error that lists them). Packages are edited with offers-packages-*. Returns the offer and a `summary`.";

const RULES: Rules = &[
    ("offer", "required|string|max:200"),
    ("title", "sometimes|required|string|max:200"),
    ("intro", "nullable|string|max:20000"),
    ("vat_rate", "nullable|integer|min:0|max:100"),
    ("valid_until", "nullable|string|max:32"),
];

pub struct OffersUpdate;

#[async_trait]
impl Tool for OffersUpdate {
    fn name(&self) -> &'static str {
        "offers-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "offer": {"description": "Offer number (\"2026-001\"), words of its title, or its id.", "type": "string"},
                "title": {"type": "string"},
                "intro": {"description": "Introductory text the client reads (markdown).", "type": "string"},
                "vat_rate": {"description": "VAT percentage, 0–100.", "type": "integer"},
                "valid_until": {"description": "YYYY-MM-DD, or \"\" to remove the deadline.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["offer"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(offers_update(ctx, &arguments)).await)
    }
}

async fn offers_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let arguments = spelled(arguments, &["offer"]);
    let args = validate(&OffersUpdate, &arguments)?;
    let offer = named_draft(&ws, &text_of(&args, "offer")).await?;
    let changed: Vec<&str> = ["title", "intro", "vat_rate", "valid_until"]
        .into_iter()
        .filter(|field| args.present(field).is_some())
        .collect();
    if changed.is_empty() {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing to change: pass title, intro, vat_rate or valid_until."
        )));
    }
    let settings = OfferSettings {
        title: match args.present("title") {
            Some(_) => php_trim(&text_of(&args, "title")).to_owned(),
            None => offer.title.clone(),
        },
        intro: args.present("intro").map_or(offer.intro.clone(), text_or_null),
        vat_rate: small(&args, "vat_rate").unwrap_or(offer.vat_rate),
        valid_until: match args.present("valid_until") {
            Some(_) => last_day(&args)?,
            None => offer.valid_until,
        },
    };
    update(&ws, &offer, settings).await.map_err(ToolError::refusal)?;
    let offer = told(&ws, &offer).await?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "Offer :number “:title” updated (:fields).",
            number = offer.number,
            title = offer.title,
            fields = changed.join(", ")
        ),
        "offer": offer,
    }))
}
