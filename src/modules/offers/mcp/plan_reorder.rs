use async_trait::async_trait;
use serde_json::{Value, json};

use super::present::{blocked_reason, texts};
use crate::core::text::slug;
use crate::mcp::names::{has_words, listed, spelled};
use crate::mcp::validation::{Rules, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::mcp::named::clients;
use crate::modules::offers::plan::{DevelopmentPlan, PlanStatus, Planned, reorder};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Set the team's priority in the development plan (the accepted packages, see plan-get). `packages` lists packages in the wanted order, first = most urgent: by title words, or by their current number in plan-get (\"3\"). Packages you leave out keep their relative order after the ones you list. Dependencies always come first: a package can never be placed before one it depends on, so the result may differ from what you asked — the `summary` says so. Returns the new plan.";

const RULES: Rules = &[
    ("packages", "required|array|min:1|max:200"),
    ("packages.*", "string|max:255"),
];

pub struct PlanReorder;

#[async_trait]
impl Tool for PlanReorder {
    fn name(&self) -> &'static str {
        "plan-reorder"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "packages": {"description": "Packages in the wanted order: title words, or their current number in plan-get.", "items": {"type": "string"}, "type": "array"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["packages"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(plan_reorder(ctx, &arguments)).await)
    }
}

/// The packages the summary tells.
const SPOKEN: usize = 8;

async fn plan_reorder(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let arguments = spelled(arguments, &["packages"]);
    let args = validate(&PlanReorder, &arguments)?;
    let Some(plan) = DevelopmentPlan::load(&ws, &[]).await? else {
        return Err(ToolError::message(laravel::lang::get!(
            "The plan is empty: the clients have not accepted any package yet."
        )));
    };
    let clients = clients(&ws).await?;
    let client_of = |row: &Planned<'_>| {
        let client = clients.get(&row.offer.client_id);
        client.map(|client| client.display_name()).unwrap_or_default()
    };
    let label = |row: &Planned<'_>| format!("«{}» ({}, {})", row.package.title, row.offer.number, client_of(row));

    let planned = plan.ordered();
    // The numbers `plan-get` shows: finished packages hidden.
    let visible: Vec<&Planned<'_>> = planned.iter().filter(|row| row.status != PlanStatus::Done).collect();
    let mut wanted: Vec<u64> = Vec::new();
    for reference in texts(&args, "packages") {
        let reference = php_trim(&reference);
        let row = if let Ok(number) = reference.parse::<usize>() {
            number
                .checked_sub(1)
                .and_then(|at| visible.get(at).copied())
                .ok_or_else(|| {
                    ToolError::message(laravel::lang::get!(
                        "The plan has :count packages to do; there is no number :number.",
                        count = visible.len(),
                        number = number
                    ))
                })?
        } else {
            let mut matches: Vec<&Planned<'_>> = planned
                .iter()
                .filter(|row| slug(&row.package.title) == slug(reference))
                .collect();
            if matches.is_empty() {
                matches = planned
                    .iter()
                    .filter(|row| {
                        let text = format!("{} {} {}", row.package.title, client_of(row), row.offer.number);
                        has_words(&text, reference)
                    })
                    .collect();
            }
            match matches.as_slice() {
                [row] => *row,
                [] => {
                    return Err(ToolError::message(laravel::lang::get!(
                        "No package of the plan matches “:text”. The plan: :packages.",
                        text = reference,
                        packages = listed((1..).zip(&visible).map(|(at, row)| format!("{at}. {}", label(row))))
                    )));
                }
                several => {
                    return Err(ToolError::message(laravel::lang::get!(
                        "Several packages of the plan match “:text”: :packages. Use its number in plan-get.",
                        text = reference,
                        packages = listed(several.iter().map(|row| label(row)))
                    )));
                }
            }
        };
        if wanted.contains(&row.package.id) {
            return Err(ToolError::message(laravel::lang::get!(
                "You named :package twice.",
                package = label(row)
            )));
        }
        wanted.push(row.package.id);
    }
    let mut order = wanted.clone();
    order.extend(
        planned
            .iter()
            .map(|row| row.package.id)
            .filter(|id| !wanted.contains(id)),
    );
    reorder(&ws, &order).await?;

    let plan = DevelopmentPlan::load(&ws, &[]).await?;
    let planned = plan.as_ref().map(DevelopmentPlan::ordered).unwrap_or_default();
    let result: Vec<u64> = planned
        .iter()
        .map(|row| row.package.id)
        .filter(|id| wanted.contains(id))
        .collect();
    let packages: Vec<Value> = (1..)
        .zip(&planned)
        .map(|(order, row)| {
            json!({
                "order": order,
                "id": row.package.id,
                "title": row.package.title,
                "client": client_of(row),
                "offer": row.offer.number,
                "status": row.status,
                "blocked_reason": blocked_reason(&row.blocked_by),
            })
        })
        .collect();
    let told: Vec<String> = (1..)
        .zip(&planned)
        .take(SPOKEN)
        .map(|(order, row)| format!("{order}. {}", row.package.title))
        .collect();
    let mut summary = laravel::lang::get!("Plan reordered: :packages.", packages = told.join("; "));
    if result != wanted {
        summary.push(' ');
        summary += &laravel::lang::get!(
            "Dependencies force some packages to go first, so the order is not exactly the one asked for."
        );
    }
    Ok(json!({ "summary": summary, "packages": packages }))
}
