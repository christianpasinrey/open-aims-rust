use async_trait::async_trait;
use serde_json::{Value, json};

use super::fields::{last_day, small};
use super::present::told;
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, php_trim, text_of, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::mcp::named::named_client;
use crate::modules::offers::editor::{NewOffer, create};
use crate::modules::projects::mcp::named::{live_projects, project_among};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Create a draft offer (presupuesto) for a client. It gets the next number (e.g. \"2026-004\") and starts empty: add packages with offers-packages-add, then send it with offers-send. `client` is its id or words of its name or email (several matches are an error that lists them). Optional `project`: one of THAT client's projects, by slug or name (it cannot be changed later). `vat_rate` is a percentage (default 21). `valid_until` is a date (YYYY-MM-DD). Nothing is emailed. Returns the offer and a `summary`.";

const RULES: Rules = &[
    ("client", "required|string|max:200"),
    ("title", "required|string|max:200"),
    ("intro", "nullable|string|max:20000"),
    ("project", "nullable|string|max:200"),
    ("vat_rate", "nullable|integer|min:0|max:100"),
    ("valid_until", "nullable|string|max:32"),
];

pub struct OffersCreate;

#[async_trait]
impl Tool for OffersCreate {
    fn name(&self) -> &'static str {
        "offers-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "client": {"description": "Client id, or words of its name or email.", "type": "string"},
                "title": {"description": "Offer title, e.g. \"Fase 2 — reservas\".", "type": "string"},
                "intro": {"description": "Introductory text the client reads (markdown).", "type": "string"},
                "project": {"description": "Optional: one of the client's projects, by slug or name.", "type": "string"},
                "vat_rate": {"description": "VAT percentage, 0–100 (default 21).", "type": "integer"},
                "valid_until": {"description": "Last day the client can decide, YYYY-MM-DD.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["client", "title"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(offers_create(ctx, &arguments)).await)
    }
}

async fn offers_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let arguments = spelled(arguments, &["client"]);
    let args = validate(&OffersCreate, &arguments)?;
    let client = named_client(&ws, &text_of(&args, "client")).await?;
    let project_id = if args.filled("project").is_some() {
        let mut own = live_projects(&ws).await?;
        own.retain(|project| project.client_id == Some(client.id));
        Some(project_among(&own, &text_of(&args, "project"))?.project.id)
    } else {
        None
    };
    let input = NewOffer {
        client_id: client.id,
        project_id,
        title: php_trim(&text_of(&args, "title")).to_owned(),
        intro: args.get("intro").and_then(text_or_null),
        vat_rate: small(&args, "vat_rate"),
        valid_until: last_day(&args)?,
    };
    let offer = create(&ws, input).await.map_err(ToolError::refusal)?;
    let offer = told(&ws, &offer).await?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "Offer :number “:title” created as a draft for :client, VAT :vat %. Add packages with offers-packages-add.",
            number = offer.number,
            title = offer.title,
            client = offer.client,
            vat = offer.vat_rate
        ),
        "offer": offer,
    }))
}
