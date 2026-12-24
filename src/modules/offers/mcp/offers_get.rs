use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_offer;
use super::present::{
    Totals, blocked_reason, client_of, day_of, decision_label, plan_label, project_of, status, status_label,
    titles_needed,
};
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::offers::contents::OfferWork;
use crate::modules::offers::lookup::packages_of;
use crate::modules::offers::models::ACCEPTED;
use crate::modules::offers::money::spoken_euros;
use crate::modules::offers::plan::{DevelopmentPlan, PlanStatus};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "One offer (presupuesto) with its packages: title, price and lead time, the client's decision (pending | accepted | rejected), the packages it depends on, task progress and — for accepted packages — the development plan status (ready | in_progress | blocked | done) with the reason when blocked. Totals in cents: subtotal, VAT, total and accepted. Find it by `offer`: its number (\"2026-001\"), words of its title, or its id. Starts with a short `summary` to read aloud.";

const RULES: Rules = &[("offer", "required|string|max:200")];

pub struct OffersGet;

#[async_trait]
impl Tool for OffersGet {
    fn name(&self) -> &'static str {
        "offers-get"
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
        ToolError::output(Box::pin(offers_get(ctx, &arguments)).await)
    }
}

async fn offers_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let arguments = spelled(arguments, &["offer"]);
    let args = validate(&OffersGet, &arguments)?;
    let offer = named_offer(&ws, &text_of(&args, "offer")).await?;
    let packages = packages_of(&ws, &offer).await?;
    let mut needs = titles_needed(&ws, &offer, &packages).await?;
    let loaded = OfferWork::load(&ws.reads(), &offer, &packages).await?;
    let contents = loaded.contents();
    let plan = DevelopmentPlan::load(&ws, &[]).await?;
    let planned = plan.as_ref().map(DevelopmentPlan::ordered).unwrap_or_default();

    let mut lines = Vec::new();
    let rows: Vec<Value> = packages
        .iter()
        .map(|package| {
            let row = planned.iter().find(|row| row.package.id == package.id);
            let tasks = contents.leaves(package);
            let completed = contents
                .work()
                .kinds(&tasks)
                .filter(|kind| *kind == "completed")
                .count();

            let mut about = vec![package.title.clone(), spoken_euros(package.price_cents)];
            if let Some(days) = package.lead_time_days.filter(|days| *days > 0) {
                about.push(laravel::lang::choice!(days, ":count day", ":count days"));
            }
            about.push(decision_label(&package.status));
            if let Some(row) = row.filter(|row| row.status != PlanStatus::Ready) {
                about.push(plan_label(row.status));
            }
            lines.push(about.join(", "));
            json!({
                "id": package.id,
                "title": package.title,
                "price_cents": package.price_cents,
                "lead_time_days": package.lead_time_days,
                "status": package.status,
                "decided_at": package.decided_at.as_ref().map(day_of),
                "depends_on": needs.remove(&package.id).unwrap_or_default(),
                "tasks": { "total": tasks.len(), "completed": completed },
                "plan_status": row.map(|row| row.status),
                "blocked_reason": row.and_then(|row| blocked_reason(&row.blocked_by)),
            })
        })
        .collect();

    let totals = Totals::of(&offer, &packages);
    let accepted: u64 = packages
        .iter()
        .filter(|package| package.status == ACCEPTED)
        .map(|package| package.price_cents)
        .sum();
    let client = client_of(&ws, &offer).await?;
    let mut summary = laravel::lang::get!(
        "Offer :number “:title” for :client, :status. Total :subtotal plus VAT (:total with VAT)",
        number = offer.number,
        title = offer.title,
        client = client,
        status = status_label(status(&offer)),
        subtotal = spoken_euros(totals.subtotal_cents),
        total = spoken_euros(totals.total_cents)
    );
    if accepted > 0 {
        summary += &laravel::lang::get!(", accepted :amount", amount = spoken_euros(accepted));
    }
    summary += ". ";
    summary += &if lines.is_empty() {
        laravel::lang::get!("No packages.")
    } else {
        laravel::lang::get!("Packages: :packages.", packages = lines.join("; "))
    };
    Ok(json!({
        "summary": summary,
        "offer": {
            "id": offer.id,
            "number": offer.number,
            "title": offer.title,
            "client": client,
            "project": project_of(&ws, &offer).await?,
            "status": status(&offer),
            "sent_at": offer.sent_at.as_ref().map(day_of),
            "valid_until": offer.valid_until,
            "vat_rate": offer.vat_rate,
            "totals": {
                "subtotal_cents": totals.subtotal_cents,
                "vat_cents": totals.vat_cents,
                "total_cents": totals.total_cents,
                "accepted_cents": accepted,
            },
            "packages": rows,
            "url": format!("/offers/{}", offer.id),
        },
    }))
}
