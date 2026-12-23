//! The fork's `CyclesUpdate`. Unlike the page (D36) it refuses an end before the start.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::{cycle_json, named_cycle};
use crate::mcp::validation::{Rules, Validated, date_of, php_bool, php_string, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::cycles::list::date_string;
use crate::modules::cycles::write::{CycleChanges, in_range, midnight, out_of_range_text};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use laravel::time::Timestamp;
use laravel::validation::Sometimes;

const DESCRIPTION: &str = "Edit a cycle (a sprint): rename it, change its goal (`description`) or move its dates. Address it with `team_key` (optional when the workspace has one team) and `cycle` — the sprint number or \"current\". Pass only the fields to change. `reopen: true` reopens a sprint closed by mistake with `cycles-close` (issues moved at close stay where they went). To close a sprint use `cycles-close`; to move issues in or out use `issues-update` with `cycle_number`.";

const RULES: Rules = &[
    ("team_key", "nullable|string|max:16"),
    ("cycle", "nullable"),
    ("name", "sometimes|required|string|max:255"),
    ("description", "sometimes|nullable|string"),
    ("starts_at", "sometimes|required|date"),
    ("ends_at", "sometimes|required|date"),
    ("reopen", "sometimes|boolean"),
];

pub struct CyclesUpdate;

#[async_trait]
impl Tool for CyclesUpdate {
    fn name(&self) -> &'static str {
        "cycles-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team_key": { "description": "Team key (e.g. \"ENG\"). Optional when the workspace has a single team.", "type": "string" },
        "cycle": { "description": "Sprint number within the team (e.g. \"3\") or \"current\" for the sprint running today. Defaults to \"current\".", "type": "string" },
        "name": { "description": "New sprint name.", "type": "string" },
        "description": { "description": "Sprint goal / commitment. Pass an empty string to clear it.", "type": "string" },
        "starts_at": { "description": "YYYY-MM-DD. New first day.", "type": "string" },
        "ends_at": { "description": "YYYY-MM-DD. New last day (not before starts_at).", "type": "string" },
        "reopen": { "description": "true to reopen a sprint that was closed with cycles-close.", "type": "boolean" },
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
        ToolError::output(Box::pin(cycles_update(ctx, &arguments)).await)
    }
}

async fn cycles_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&CyclesUpdate, arguments)?;
    let (team, cycle) = named_cycle(&ws, &args).await?;

    let reopen = args.get("reopen").is_some_and(php_bool);
    if reopen && cycle.completed_at.is_none() {
        return Err(ToolError::message(laravel::lang::get!(
            ":team sprint :number “:name” is not closed. Nothing has changed.",
            team = team.key,
            number = cycle.number,
            name = cycle.name
        )));
    }
    let changes = CycleChanges {
        name: args
            .get("name")
            .map(php_string)
            .map_or(Sometimes::Missing, Sometimes::Present),
        description: args
            .present("description")
            .map_or(Sometimes::Missing, |text| Sometimes::Present(text_or_null(text))),
        starts_at: day(&args, "starts_at", "starts at")?,
        ends_at: day(&args, "ends_at", "ends at")?,
        completed_at: if reopen {
            Sometimes::Present(None)
        } else {
            Sometimes::Missing
        },
    };
    let given = ["name", "description", "starts_at", "ends_at"]
        .iter()
        .any(|field| args.present(field).is_some());
    if !given && !reopen {
        return Err(ToolError::message(laravel::lang::get!(
            "There is nothing to change: pass at least one of :fields.",
            fields = "name, description, starts_at, ends_at, reopen"
        )));
    }
    let starts = changes.starts_at.present().copied().unwrap_or(cycle.starts_at);
    let ends = changes.ends_at.present().copied().unwrap_or(cycle.ends_at);
    if ends < starts {
        return Err(ToolError::message(laravel::lang::get!(
            "The end date (:end) is before the start date (:start). Nothing has changed.",
            end = date_string(&ends),
            start = date_string(&starts)
        )));
    }

    let cycle = ws.update(&cycle, changes).await?;
    Ok(json!({
        "summary": laravel::lang::get!(
            ":team sprint :number “:name” updated.",
            team = team.key,
            number = cycle.number,
            name = cycle.name
        ),
        "cycle": cycle_json(&team, &cycle),
    }))
}

fn day(args: &Validated<'_>, field: &str, label: &str) -> Result<Sometimes<Timestamp>, ToolError> {
    match args.get(field) {
        None => Ok(Sometimes::Missing),
        Some(value) => match date_of(value) {
            Some(day) if in_range(day) => Ok(Sometimes::Present(midnight(day))),
            _ => Err(ToolError::message(out_of_range_text(label))),
        },
    }
}
