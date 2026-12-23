//! PHP: `App\Modules\Cycles\Mcp\Tools\CyclesCreate`.
//!
//! The write is [`create_cycle`], the function the web route calls: the team's row is locked before
//! the highest number is read (decision D33), so two creates cannot take the same number. Where the
//! tool and the page differ, PHP's tool wins and says so in the arguments: a blank `name` or
//! `description` is kept as typed (the page's middleware turns it into null), the dates are a
//! timestamp each (the wall clock as written, the offset dropped as PHP stores it: `wall_clock_timestamp`), and a number the column cannot hold is the
//! failure PHP's insert is (`-32603`). Recorded deviations: a number already taken answers "The
//! number has already been taken." (PHP: `-32603`, the unique key), and a team that has used the
//! last number says so (PHP: `-32603`).

use async_trait::async_trait;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use super::{cycle_url, team_by_key};
use crate::mcp::validation::{Rules, php_int, php_string, validate, wall_clock_timestamp};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::cycles::write::{NewCycleError, NewCycleInput, create_cycle, in_range, out_of_range_text};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Create a new cycle for a team. A CYCLE IS A SPRINT: a fixed time window (starts_at → \
     ends_at) that a team commits a set of issues to. Typical use: create the cycle for the sprint window, then \
     attach issues to it with `issues-create` or `issues-update` passing `cycle_number` (plus the same \
     `team_key`) — cycles are addressed as (team_key, number), never by id. Use `cycles-get` for sprint review \
     and planning: it returns progress totals, per-assignee breakdown and the issues in the cycle. \
     Auto-numbers within the team if no number is supplied. Defaults the name to \"Sprint N\" if missing.";

const RULES: Rules = &[
    ("team_key", "required|string|max:16"),
    ("starts_at", "required|date"),
    ("ends_at", "required|date|after_or_equal:starts_at"),
    ("name", "nullable|string|max:200"),
    ("number", "nullable|integer|min:1"),
    ("description", "nullable|string"),
];

pub struct CyclesCreate;

#[async_trait]
impl Tool for CyclesCreate {
    fn name(&self) -> &'static str {
        "cycles-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team_key": { "description": "Team the sprint belongs to, e.g. \"ENG\".", "type": "string" },
                "starts_at": { "description": "YYYY-MM-DD. First day of the sprint window.", "type": "string" },
                "ends_at": { "description": "YYYY-MM-DD. Last day of the sprint window.", "type": "string" },
                "name": { "description": "Defaults to \"Sprint N\".", "type": "string" },
                "number": {
                    "description": "Sprint number within the team. Auto-incremented if omitted. This is the \
                                    `cycle_number` you pass to `issues-create` / `issues-update` to attach issues.",
                    "type": "integer",
                },
                "description": { "description": "Sprint goal / commitment for this window.", "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["team_key", "starts_at", "ends_at"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(cycles_create(ctx, &arguments)).await)
    }
}

async fn cycles_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&CyclesCreate, arguments)?;
    let team = team_by_key(&ws, &args.get("team_key").map(php_string).unwrap_or_default()).await?;

    // PHP hands the number to an `unsigned int` column: past it the insert fails (`-32603`).
    let number = match args.get("number").map(php_int) {
        Some(number) => Some(u32::try_from(number).map_err(|_| ToolError::failed("cycle number beyond the column"))?),
        None => None,
    };
    // A day the column cannot hold is the web route's refusal (final security review M4; PHP's insert
    // fails with `-32603`). The rule accepted the text, so it starts with its `YYYY-MM-DD`.
    for (field, label) in [("starts_at", "starts at"), ("ends_at", "ends at")] {
        let day = args
            .get(field)
            .map(php_string)
            .and_then(|text| text.get(..10)?.parse::<Date>().ok());
        if day.is_some_and(|day| !in_range(day)) {
            return Err(ToolError::message(out_of_range_text(label)));
        }
    }
    // A date the rule accepted that this port cannot read is a failure too, as an insert PHP cannot make.
    let instant = |field: &str| {
        args.get(field)
            .map(php_string)
            .and_then(|text| wall_clock_timestamp(&text))
            .ok_or_else(|| ToolError::failed(format!("unreadable {field}")))
    };

    let created = create_cycle(
        &ws,
        &team,
        NewCycleInput {
            name: args.get("name").map(php_string),
            number,
            dates: Some((instant("starts_at")?, instant("ends_at")?)),
            description: args.get("description").map(php_string),
        },
    )
    .await?;
    match created {
        Ok(cycle) => Ok(json!({
            "team_key": team.key,
            "number": cycle.number,
            "name": cycle.name,
            "url": cycle_url(cycle.number, &team.key),
        })),
        Err(NewCycleError::NumberTaken) => Err(ToolError::message("The number has already been taken.")),
        Err(NewCycleError::NoNumberLeft) => Err(ToolError::message("No cycle number is left for this team.")),
        Err(NewCycleError::NoDatesLeft) => Err(ToolError::message("No dates are left for this team's next sprint.")),
    }
}
