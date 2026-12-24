//! PHP: `App\Modules\Cycles\Mcp\Tools\CyclesList`.
//!
//! The filters run in SQL as PHP's do; `is_current` ignores `completed_at` (a cycle closed early
//! that still spans now is "current" in the row and absent from the `current` view). Newest start
//! first, ties by id (PHP leaves them open). The list holds at most [`MAX_CYCLES`](super::MAX_CYCLES) cycles: past
//! it `count` is still the number of matching cycles and `truncated: true` is added (PHP lists every cycle).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::{MAX_CYCLES, cycle_url, spans, start_of_day, team_by_key};
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::cycles::list::date_string;
use crate::modules::cycles::models::Cycle;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List cycles (sprints) for a team. View filter selects subset: all, current (in-progress \
     now), upcoming (starts in the future), completed. Call `cycles-get` with (team_key, number) for progress \
     totals and the issues in a cycle.";

const RULES: Rules = &[
    ("team_key", "required|string|max:16"),
    ("view", "nullable|string|in:all,current,upcoming,completed"),
];

pub struct CyclesList;

#[async_trait]
impl Tool for CyclesList {
    fn name(&self) -> &'static str {
        "cycles-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team_key": { "type": "string" },
                "view": { "description": "all|current|upcoming|completed", "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["team_key"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(cycles_list(ctx, &arguments)).await)
    }
}

async fn cycles_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&CyclesList, arguments)?;
    let team = team_by_key(&ws, &args.get("team_key").map(php_string).unwrap_or_default()).await?;

    let now = laravel::now().timestamp();
    let view = args.get("view").map(php_string).unwrap_or_else(|| "all".to_owned());
    let matching = || {
        let cycles = ws.query::<Cycle>().filter(Cycle::team_id.eq(team.id));
        match view.as_str() {
            "current" => cycles.filter(
                Cycle::completed_at.is_null() & Cycle::starts_at.le(now) & Cycle::ends_at.ge(start_of_day(now)),
            ),
            "upcoming" => cycles.filter(Cycle::starts_at.gt(now)),
            "completed" => cycles.filter(Cycle::completed_at.is_not_null() | Cycle::ends_at.lt(start_of_day(now))),
            _ => cycles,
        }
    };
    // One row more than the bound says whether the list was cut; `count` stays the number of matching cycles.
    let mut cycles = matching()
        .order_by(Cycle::starts_at.desc())
        .order_by(Cycle::id)
        .limit(MAX_CYCLES + 1)
        .get()
        .await?;
    let truncated = cycles.len() as u64 > MAX_CYCLES;
    cycles.truncate(MAX_CYCLES as usize);
    let count = if truncated {
        matching().count().await?
    } else {
        cycles.len() as u64
    };

    let mut answer = json!({
        "team_key": team.key,
        "count": count,
        "cycles": cycles.iter().map(|cycle| json!({
            "number": cycle.number,
            "name": cycle.name,
            "starts_at": date_string(&cycle.starts_at),
            "ends_at": date_string(&cycle.ends_at),
            "completed_at": cycle.completed_at.as_ref().map(iso8601),
            "is_current": spans(cycle, now),
            "url": cycle_url(cycle.number, &team.key),
        })).collect::<Vec<_>>(),
    });
    if truncated {
        answer["truncated"] = json!(true);
    }
    Ok(answer)
}
