//! The fork's `CyclesClose`: the page's close, in two steps.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::{cycle_json, named_cycle};
use super::not_created;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, confirmed, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::cycles::models::Cycle;
use crate::modules::cycles::planner::{CarryTo, CloseError, close, next_open, unblocked, unfinished_issues};
use crate::modules::cycles::write::closed_text;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Close a cycle (a sprint), exactly like the \"Cerrar sprint\" button. Unfinished issues (not completed or canceled) must go somewhere, so `carry_to` is required: \"next\" moves them to the following open sprint (one is created from the team cadence if none exists), \"backlog\" takes them out of any sprint. Issues blocked by an unfinished offer-package dependency always go to the backlog. Two steps: a call without `confirm: true` changes NOTHING and returns exactly what would happen — read it to the user, then repeat with `confirm: true`. Undo with `cycles-update` and `reopen: true` (moved issues stay where they went).";

const RULES: Rules = &[
    ("team_key", "nullable|string|max:16"),
    ("cycle", "nullable"),
    ("carry_to", "required|in:next,backlog"),
    ("confirm", "sometimes|boolean"),
];

pub struct CyclesClose;

#[async_trait]
impl Tool for CyclesClose {
    fn name(&self) -> &'static str {
        "cycles-close"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team_key": { "description": "Team key (e.g. \"ENG\"). Optional when the workspace has a single team.", "type": "string" },
        "cycle": { "description": "Sprint number within the team (e.g. \"3\") or \"current\" for the sprint running today. Defaults to \"current\".", "type": "string" },
        "carry_to": { "description": "Where unfinished issues go: \"next\" = the following open sprint (created if missing), \"backlog\" = no sprint.", "enum": ["next", "backlog"], "type": "string" },
        "confirm": { "description": "true only after the user confirmed what a first call without it read back.", "type": "boolean" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["carry_to"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(cycles_close(ctx, &arguments)).await)
    }
}

async fn cycles_close(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&CyclesClose, arguments)?;
    let (team, cycle) = named_cycle(&ws, &args).await?;
    let already_closed = || {
        ToolError::message(laravel::lang::get!(
            ":team sprint :number “:name” is already closed.",
            team = team.key,
            number = cycle.number,
            name = cycle.name
        ))
    };
    if cycle.completed_at.is_some() {
        return Err(already_closed());
    }
    let carry = args.get("carry_to").map(php_string).unwrap_or_default();
    let carry_to = if carry == "next" {
        CarryTo::Next
    } else {
        CarryTo::Backlog
    };
    if !confirmed(&args) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been closed. :what Confirm it with the user and repeat with team_key: “:team”, cycle: “:number”, carry_to: “:carry” and confirm: true.",
            what = what_would_happen(&ws, &team, &cycle, carry_to).await?,
            team = team.key,
            number = cycle.number,
            carry = carry
        )));
    }

    let closed = match close(&ws, &team, &cycle, carry_to).await? {
        Ok(closed) => closed,
        Err(CloseError::AlreadyClosed) => return Err(already_closed()),
        Err(CloseError::NoNextSprint(error)) => return Err(not_created(error)),
    };
    let undo = laravel::lang::get!(
        "To undo it: cycles-update with cycle: “:number” and reopen: true.",
        number = cycle.number
    );
    let cycle = ws
        .query::<Cycle>()
        .filter(Cycle::id.eq(cycle.id))
        .first()
        .await?
        .ok_or_else(|| ToolError::failed("the sprint just closed is gone"))?;
    Ok(json!({
        "summary": format!("{} {undo}", closed_text(&cycle, &closed)),
        "cycle": cycle_json(&team, &cycle),
        "moved": closed.moved,
        "to_backlog": closed.to_backlog,
        "next": closed.next.as_ref().map(|next| cycle_json(&team, next)),
    }))
}

async fn what_would_happen(
    ws: &CurrentWorkspace,
    team: &Team,
    cycle: &Cycle,
    carry_to: CarryTo,
) -> Result<String, ToolError> {
    let what = laravel::lang::get!(
        "It would close “:name” (:team sprint :number).",
        name = cycle.name,
        team = team.key,
        number = cycle.number
    );
    let unfinished = unfinished_issues(ws, cycle).await?;
    let blocked = match carry_to {
        CarryTo::Next => unfinished.len() - unblocked(ws, &unfinished).await?.len(),
        CarryTo::Backlog => 0,
    };
    let unfinished = unfinished.len() - blocked;
    let mut then = if unfinished + blocked == 0 {
        laravel::lang::get!("It has no unfinished issues.")
    } else if carry_to == CarryTo::Backlog {
        laravel::lang::get!(
            "Unfinished issues: :count. They would go back to the backlog.",
            count = unfinished
        )
    } else if let Some(next) = next_open(ws, cycle).await? {
        laravel::lang::get!(
            "Unfinished issues: :count. They would move to “:next”.",
            count = unfinished,
            next = next.name
        )
    } else {
        laravel::lang::get!(
            "Unfinished issues: :count. They would move to a new sprint, created with the team's cadence.",
            count = unfinished
        )
    };
    if blocked > 0 {
        let stay = laravel::lang::get!(
            "Blocked by a dependency of their offer: :count. They would go back to the backlog.",
            count = blocked
        );
        then = if unfinished == 0 {
            stay
        } else {
            format!("{then} {stay}")
        };
    }
    Ok(format!("{what} {then}"))
}
