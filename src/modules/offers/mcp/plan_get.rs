use async_trait::async_trait;
use serde_json::{Value, json};

use super::present::{blocked_reason, plan_label};
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, php_bool, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::mcp::named::{clients, named_client};
use crate::modules::offers::plan::{DevelopmentPlan, PlanStatus};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "The development plan: every package the clients ACCEPTED, in the order it should be built (dependencies first, then the team's priority). Each package has a status — ready, in_progress, blocked (with `blocked_reason`: which package it waits for and whether that one is unfinished or not yet accepted by the client) or done — and its task progress. Tasks of a blocked package cannot be started or put in a sprint. Filter by `client` (words of the name). Starts with a short `summary` to read aloud.";

const RULES: Rules = &[
    ("client", "nullable|string|max:200"),
    ("include_done", "nullable|boolean"),
];

pub struct PlanGet;

#[async_trait]
impl Tool for PlanGet {
    fn name(&self) -> &'static str {
        "plan-get"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "client": {"description": "Words of the client name (accents ignored), or its id.", "type": "string"},
                "include_done": {"description": "Also list finished packages (default false).", "type": "boolean"},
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
        ToolError::output(Box::pin(plan_get(ctx, &arguments)).await)
    }
}

/// The packages the summary tells.
const SPOKEN: usize = 6;

async fn plan_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let arguments = spelled(arguments, &["client"]);
    let args = validate(&PlanGet, &arguments)?;
    let client = if args.filled("client").is_some() {
        Some(named_client(&ws, &text_of(&args, "client")).await?)
    } else {
        None
    };
    let done_too = args.get("include_done").is_some_and(php_bool);
    let clients = clients(&ws).await?;
    let plan = DevelopmentPlan::load(&ws, &[]).await?;
    let mut planned = plan.as_ref().map(DevelopmentPlan::ordered).unwrap_or_default();
    planned.retain(|row| {
        (done_too || row.status != PlanStatus::Done)
            && client.as_ref().is_none_or(|client| client.id == row.offer.client_id)
    });

    let mut lines = Vec::new();
    let packages: Vec<Value> = (1..)
        .zip(&planned)
        .map(|(order, row)| {
            let of = clients
                .get(&row.offer.client_id)
                .map(|client| client.display_name())
                .unwrap_or_default();
            let reason = blocked_reason(&row.blocked_by);
            let whose = if client.is_none() {
                format!(" ({of})")
            } else {
                String::new()
            };
            let mut line = format!("{order}. {}{whose}: {}", row.package.title, plan_label(row.status));
            if let Some(reason) = &reason {
                line += &format!(", {reason}");
            }
            if row.total > 0 {
                line += &laravel::lang::get!(
                    ", :completed of :total tasks done",
                    completed = row.completed,
                    total = row.total
                );
            }
            lines.push(line);
            json!({
                "order": order,
                "id": row.package.id,
                "title": row.package.title,
                "client": of,
                "offer": row.offer.number,
                "status": row.status,
                "blocked_reason": reason,
                "progress": { "total": row.total, "completed": row.completed },
                "lead_time_days": row.package.lead_time_days,
                "price_cents": row.package.price_cents,
            })
        })
        .collect();

    let whose = client.map_or_else(String::new, |client| {
        laravel::lang::get!(" for :client", client = client.display_name())
    });
    let summary = if packages.is_empty() {
        laravel::lang::get!("There are no accepted packages left to develop:whose.", whose = whose)
    } else {
        let blocked = planned.iter().filter(|row| row.status == PlanStatus::Blocked).count();
        let mut head = laravel::lang::choice!(
            packages.len(),
            ":count package in the plan:whose",
            ":count packages in the plan:whose",
            whose = whose
        );
        if blocked > 0 {
            head += &laravel::lang::choice!(blocked, ", :count blocked", ", :count blocked");
        }
        let more = packages.len().saturating_sub(SPOKEN);
        lines.truncate(SPOKEN);
        if more > 0 {
            lines.push(laravel::lang::get!("And :count more", count = more));
        }
        format!("{head}. {}.", lines.join(". "))
    };
    Ok(json!({ "summary": summary, "count": packages.len(), "packages": packages }))
}
