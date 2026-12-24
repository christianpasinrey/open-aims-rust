use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_offer;
use super::present::told;
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::offers::deck::{GUIDE, handlers, store};
use crate::modules::workspaces::mcp::resolve::{
    WORKSPACE_SLUG_DESCRIPTION, require_editor, resolve_workspace, workspace_slug,
};

const DESCRIPTION: &str = "The presentation (slides) of an offer and everything needed to write one: how slides work and the {{marks}} (`guide`), the offer with its packages, the latest version, the images already uploaded and a signed link to upload more. READ THIS before offers-deck-save.";

const RULES: Rules = &[("offer", "required|string|max:200")];

pub struct OffersDeckGet;

#[async_trait]
impl Tool for OffersDeckGet {
    fn name(&self) -> &'static str {
        "offers-deck-get"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "offer": {"description": "Offer number (\"2026-001\"), words of its title, or its id.", "type": "string"},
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
        ToolError::output(Box::pin(offers_deck_get(ctx, &arguments)).await)
    }
}

async fn offers_deck_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&OffersDeckGet, arguments)?;
    let offer = named_offer(&ws, &args.get("offer").map(php_string).unwrap_or_default()).await?;
    let reads = ws.reads();
    let deck = store::latest(&reads, &offer).await?;
    let shown = store::shared(&reads, &offer).await?.map(|shared| shared.version);
    let upload = handlers::upload_url(&ws, &offer)?;
    let (summary, deck) = match deck {
        None => (
            laravel::lang::get!("Offer :number has no presentation yet.", number = offer.number),
            None,
        ),
        Some(deck) => {
            let slides = deck.slide_list()?;
            let summary = laravel::lang::get!(
                "Presentation of :number, version :version, slides: :count.",
                number = offer.number,
                version = deck.version,
                count = slides.len()
            );
            let deck = json!({
                "version": deck.version,
                "title": deck.title,
                "css": deck.css,
                "slides": slides,
                "shown_to_client": shown,
            });
            (summary, Some(deck))
        }
    };
    let images: Vec<Value> = store::images(&reads, &offer)
        .await?
        .iter()
        .map(|image| json!({ "mark": format!("{{{{imagen:{}}}}}", image.id), "name": image.name }))
        .collect();
    Ok(json!({
        "summary": summary,
        "guide": GUIDE,
        "offer": told(&ws, &offer).await?,
        "deck": deck,
        "images": images,
        "upload": {
            "url": upload,
            "how": laravel::lang::get!("POST multipart, field `file` (png, jpg, webp or gif, up to 2 MB). It needs no token; the link expires in 30 minutes. It answers with the id."),
            "curl": format!("curl -sS -F file=@captura.png \"{upload}\""),
        },
    }))
}
