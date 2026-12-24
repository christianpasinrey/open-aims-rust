use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_draft;
use super::present::told;
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, confirmed, php_trim, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::offers::money::spoken_euros;
use crate::modules::offers::send::{contacts, frozen, send};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Send a DRAFT offer to the client: it is frozen (no more edits) and every active portal contact of the client gets an EMAIL to accept or reject each package. Outward and irreversible, so two steps: a call without `confirm: true` sends NOTHING and returns exactly what would be sent and to which addresses (or why it cannot be sent yet) — read it back to the user and ask. Only then call again with the exact offer number (\"2026-001\") and `confirm: true`; an offer named by title words is never sent in that same call. A client without portal contacts gets no email: invite one with clients-invite.";

const RULES: Rules = &[("offer", "required|string|max:200"), ("confirm", "sometimes|boolean")];

pub struct OffersSend;

#[async_trait]
impl Tool for OffersSend {
    fn name(&self) -> &'static str {
        "offers-send"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "offer": {"description": "Offer number (\"2026-001\"). Title words or id only preview.", "type": "string"},
                "confirm": {"description": "true only after the user confirmed what a first call without it read back.", "type": "boolean"},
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
        ToolError::output(Box::pin(offers_send(ctx, &arguments)).await)
    }
}

async fn offers_send(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let arguments = spelled(arguments, &["offer"]);
    let args = validate(&OffersSend, &arguments)?;
    let reference = text_of(&args, "offer");
    let offer = named_draft(&ws, &reference).await?;
    frozen(&ws, &offer).await.map_err(ToolError::refusal)?;

    let preview = told(&ws, &offer).await?;
    let emails: Vec<String> = contacts(&offer)
        .await?
        .into_iter()
        .map(|contact| contact.email)
        .collect();
    if !confirmed(&args) || php_trim(&reference) != offer.number {
        let packages: Vec<String> = preview.packages.iter().map(|package| package.text()).collect();
        let to = if emails.is_empty() {
            laravel::lang::get!(
                "Nobody of the client has access to the portal: it would be marked as sent but NO email would arrive (invite a contact with clients-invite)."
            )
        } else {
            laravel::lang::get!("An email would go to: :emails.", emails = emails.join(", "))
        };
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been sent. Offer :number “:title” would go to :client: :packages; total :subtotal plus VAT (:total with VAT). :recipients After that it cannot be changed. Confirm it with the user and repeat with offer: “:number” and confirm: true.",
            number = offer.number,
            title = offer.title,
            client = preview.client,
            packages = packages.join("; "),
            subtotal = spoken_euros(preview.totals.subtotal_cents),
            total = spoken_euros(preview.totals.total_cents),
            recipients = to
        )));
    }

    let notified = send(&ws, &offer).await.map_err(ToolError::refusal)?;
    let offer = told(&ws, &offer).await?;
    let summary = if notified == 0 {
        laravel::lang::get!(
            "Offer :number sent, but nobody of the client has access to the portal: no email has gone out. Invite a contact with clients-invite.",
            number = offer.number
        )
    } else {
        laravel::lang::get!(
            "Offer :number sent to :client. Email to: :emails.",
            number = offer.number,
            client = offer.client,
            emails = emails.join(", ")
        )
    };
    Ok(json!({ "summary": summary, "notified": emails, "offer": offer }))
}
