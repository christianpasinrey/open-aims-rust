use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_offer;
use crate::mcp::validation::{Rules, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::offers::deck::store::{self, LAYOUTS};
use crate::modules::offers::models::Slide;
use crate::modules::workspaces::mcp::resolve::{
    WORKSPACE_SLUG_DESCRIPTION, require_editor, resolve_workspace, workspace_slug,
};

const DESCRIPTION: &str = "Save the presentation of an offer: HTML slides shown like a PowerPoint. READ offers-deck-get FIRST (it has the guide). Pass all `slides`, or `position` with ONE slide to replace just that one. Each save is a new version. The client does NOT see it: a person reviews it on the offer page and decides to show it. Prices and lead times only through {{marks}}.";

const RULES: Rules = &[
    ("offer", "required|string|max:200"),
    ("title", "nullable|string|max:200"),
    ("slides", "required|array|min:1|max:40"),
    ("position", "nullable|integer|min:1"),
    ("css", "nullable|string|max:100000"),
];

pub struct OffersDeckSave;

#[async_trait]
impl Tool for OffersDeckSave {
    fn name(&self) -> &'static str {
        "offers-deck-save"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "offer": {"description": "Offer number (\"2026-001\"), words of its title, or its id.", "type": "string"},
                "title": {"description": "Title of the presentation. Defaults to the previous one, or the offer title.", "type": "string"},
                "slides": {
                    "items": {
                        "properties": {
                            "title": { "description": "Short name of the slide, for navigation.", "type": "string" },
                            "layout": { "enum": LAYOUTS, "description": "Default: normal.", "type": "string" },
                            "html": { "description": "Content of the slide. No scripts, forms or external files.", "type": "string" },
                        },
                        "type": "object",
                        "required": ["title", "html"],
                    },
                    "type": "array",
                },
                "position": {"description": "Replace only this slide (1-based) of the latest version.", "type": "integer"},
                "css": {"description": "Extra CSS for the whole presentation. Omit to keep the previous one.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["offer", "slides"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(offers_deck_save(ctx, &arguments)).await)
    }
}

async fn offers_deck_save(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&OffersDeckSave, arguments)?;
    let given = args.items("slides");
    let offer = named_offer(&ws, &args.get("offer").map(php_string).unwrap_or_default()).await?;
    let last = store::latest(&ws.reads(), &offer).await?;

    let slides = match args.get("position").map(php_int) {
        None => (1..)
            .zip(given)
            .map(|(number, slide)| slide_from(slide, number, "normal"))
            .collect::<Result<Vec<_>, _>>()?,
        Some(position) => {
            let mut slides = match &last {
                Some(last) => last.slide_list()?,
                None => Vec::new(),
            };
            let count = slides.len();
            let at = usize::try_from(position - 1).unwrap_or(usize::MAX);
            let (Some(old), [slide]) = (slides.get_mut(at), given.as_slice()) else {
                return Err(ToolError::message(laravel::lang::get!(
                    "To change one slide pass `position` (1 to :count) and exactly one in `slides`.",
                    count = count
                )));
            };
            *old = slide_from(slide, at + 1, &old.layout)?;
            slides
        }
    };
    let title = args
        .get("title")
        .map(php_string)
        .or_else(|| last.as_ref().map(|last| last.title.clone()))
        .unwrap_or_else(|| offer.title.clone());
    let css = match args.present("css") {
        Some(css) => Some(php_string(css)),
        None => last.and_then(|last| last.css),
    };

    let deck = store::save(&ws, &offer, &title, slides, css.as_deref())
        .await
        .map_err(ToolError::refusal)?;
    let slides = deck.slide_list()?;
    let typed: Vec<String> = store::typed_prices(&slides).iter().map(usize::to_string).collect();
    Ok(json!({
        "summary": laravel::lang::get!(
            "Presentation of :number saved, version :version, slides: :count. The client does not see it until a person shows it from the offer.",
            number = offer.number,
            version = deck.version,
            count = slides.len()
        ),
        "version": deck.version,
        "review_url": laravel::url::to(&format!("/offers/{}", offer.id)),
        "warning": (!typed.is_empty()).then(|| laravel::lang::get!(
            "There are amounts typed by hand in slide :slides. If they are prices of the offer, use :marks.",
            slides = typed.join(", "),
            marks = "{{paquete:N.precio}}, {{total}}, {{paquetes}}"
        )),
    }))
}

fn slide_from(slide: &Value, number: usize, layout: &str) -> Result<Slide, ToolError> {
    let text = |key: &str| {
        slide
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
    };
    let (Some(title), Some(html)) = (text("title"), text("html")) else {
        return Err(ToolError::message(laravel::lang::get!(
            "Slide :number: it needs a `title` and its `html`, both text.",
            number = number
        )));
    };
    if title.chars().count() > 200 {
        return Err(ToolError::message(laravel::lang::get!(
            "Slide :number: the title is longer than 200 characters.",
            number = number
        )));
    }
    let layout = match slide.get("layout") {
        None | Some(Value::Null) => layout,
        Some(given) => given.as_str().filter(|given| LAYOUTS.contains(given)).ok_or_else(|| {
            ToolError::message(laravel::lang::get!(
                "Slide :number: `layout` is one of :layouts.",
                number = number,
                layouts = LAYOUTS.join(", ")
            ))
        })?,
    };
    Ok(Slide {
        title: title.to_owned(),
        layout: layout.to_owned(),
        html: html.to_owned(),
    })
}
