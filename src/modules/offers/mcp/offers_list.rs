use async_trait::async_trait;
use serde_json::{Value, json};

use std::collections::HashMap;

use super::present::{Totals, day_of, status, status_label};
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, php_int, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::mcp::named::{clients, named_client};
use crate::modules::offers::models::{ACCEPTED, Offer, OfferPackage, PENDING, REJECTED};
use crate::modules::offers::money::spoken_euros;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List offers (presupuestos) sent or drafted for clients, newest first: number (e.g. 2026-001), title, client, status (draft | sent = open for the client's decisions | expired), amounts in cents before and after VAT, the accepted amount, and how many packages are pending, accepted or rejected. Filter by `client` (words of the name) and `status`. Starts with a short `summary` to read aloud. Call offers-get with the number for the packages.";

const RULES: Rules = &[
    ("client", "nullable|string|max:200"),
    ("status", "nullable|string|in:draft,sent,expired,all"),
    ("limit", "nullable|integer|min:1|max:50"),
];

pub struct OffersList;

#[async_trait]
impl Tool for OffersList {
    fn name(&self) -> &'static str {
        "offers-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "client": {"description": "Words of the client name (accents ignored), or its id.", "type": "string"},
                "status": {"enum": ["draft", "sent", "expired", "all"], "description": "Default all.", "type": "string"},
                "limit": {"description": "Max offers (default 20, max 50).", "type": "integer"},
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
        ToolError::output(Box::pin(offers_list(ctx, &arguments)).await)
    }
}

/// The offers the summary tells.
const SPOKEN: usize = 5;

async fn offers_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let arguments = spelled(arguments, &["client"]);
    let args = validate(&OffersList, &arguments)?;
    let limit = args.get("limit").map_or(20, php_int);
    let wanted = text_of(&args, "status");

    let mut offers = ws.query::<Offer>().order_by(Offer::number.desc()).get().await?;
    let mut of_client = None;
    if args.filled("client").is_some() {
        let client = named_client(&ws, &text_of(&args, "client")).await?;
        offers.retain(|offer| offer.client_id == client.id);
        of_client = Some(client.display_name());
    }
    offers.retain(|offer| matches!(wanted.as_str(), "" | "all") || status(offer) == wanted);
    offers.truncate(usize::try_from(limit).unwrap_or(20));

    let clients = clients(&ws).await?;
    let mut packages: HashMap<u64, Vec<OfferPackage>> = HashMap::new();
    for package in ws
        .query::<OfferPackage>()
        .filter(OfferPackage::offer_id.is_in(offers.iter().map(|offer| offer.id).collect::<Vec<_>>()))
        .get()
        .await?
    {
        packages.entry(package.offer_id).or_default().push(package);
    }

    let mut lines = Vec::new();
    let mut rows = Vec::new();
    for offer in &offers {
        let packages = packages.remove(&offer.id).unwrap_or_default();
        let totals = Totals::of(offer, &packages);
        let count = |status: &str| packages.iter().filter(|package| package.status == status).count();
        let (pending, accepted, rejected) = (count(PENDING), count(ACCEPTED), count(REJECTED));
        let accepted_cents: u64 = packages
            .iter()
            .filter(|package| package.status == ACCEPTED)
            .map(|package| package.price_cents)
            .sum();
        let client = clients
            .get(&offer.client_id)
            .map(|client| client.display_name())
            .unwrap_or_default();

        let mut decisions = Vec::new();
        if accepted > 0 {
            decisions.push(laravel::lang::choice!(accepted, ":count accepted", ":count accepted"));
        }
        if pending > 0 {
            decisions.push(laravel::lang::choice!(pending, ":count pending", ":count pending"));
        }
        if rejected > 0 {
            decisions.push(laravel::lang::choice!(rejected, ":count rejected", ":count rejected"));
        }
        let mut line = laravel::lang::get!(
            ":number “:title” for :client: :status, :amount plus VAT",
            number = offer.number,
            title = offer.title,
            client = client,
            status = status_label(status(offer)),
            amount = spoken_euros(totals.subtotal_cents)
        );
        if !decisions.is_empty() {
            line += &laravel::lang::get!(", packages: :decisions", decisions = decisions.join(", "));
        }
        lines.push(line);
        rows.push(json!({
            "id": offer.id,
            "number": offer.number,
            "title": offer.title,
            "client": client,
            "status": status(offer),
            "sent_at": offer.sent_at.as_ref().map(day_of),
            "valid_until": offer.valid_until,
            "vat_rate": offer.vat_rate,
            "subtotal_cents": totals.subtotal_cents,
            "total_cents": totals.total_cents,
            "accepted_cents": accepted_cents,
            "counts": { "pending": pending, "accepted": accepted, "rejected": rejected },
        }));
    }

    let whose = of_client.map_or_else(String::new, |client| {
        laravel::lang::get!(" for :client", client = client)
    });
    let summary = if rows.is_empty() {
        laravel::lang::get!("There are no offers:whose.", whose = whose)
    } else {
        let more = rows.len().saturating_sub(SPOKEN);
        lines.truncate(SPOKEN);
        if more > 0 {
            lines.push(laravel::lang::get!("And :count more", count = more));
        }
        let count = laravel::lang::choice!(rows.len(), ":count offer", ":count offers");
        format!("{count}{whose}. {}.", lines.join(". "))
    };
    Ok(json!({ "summary": summary, "count": rows.len(), "offers": rows }))
}
