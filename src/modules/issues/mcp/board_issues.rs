//! PHP: `App\Modules\Issues\Mcp\Tools\BoardIssues`.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::board::Board;
use super::filters;
use crate::mcp::validation::{Rules, php_int, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::identifier;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List issues for a client that renders an interface (a panel, a board): \
     each row carries ids and colours for its state, team and labels, the priority as a number, \
     and an absolute `url`. Same filters as `issues-list`, plus `view: \"mine\"` (assigned to \
     the caller) and `query` (title text, or an identifier like \"LAM-275\"). No plan summaries. \
     Agents reading for content should prefer `issues-list`.";

const RULES: Rules = &[
    ("view", "nullable|string|in:mine,all"),
    ("query", "nullable|string|max:200"),
    ("team", "nullable|string|max:16"),
    (
        "state",
        "nullable|string|in:triage,backlog,unstarted,started,completed,canceled",
    ),
    ("assignee", "nullable|string"),
    ("priority", "nullable|integer|min:0|max:4"),
    ("labels", "nullable|array|max:100"),
    ("labels.*", "string"),
    ("project", "nullable|string"),
    ("cycle_number", "nullable|integer|min:1"),
    ("limit", "nullable|integer|min:1|max:200"),
];

/// Priority 1 (urgent) first and 0 (no priority) last: PHP's `CASE WHEN priority = 0 THEN 5 ELSE priority END`.
const PRIORITY_ORDER: [u8; 5] = [1, 2, 3, 4, 0];

pub struct BoardIssues;

#[async_trait]
impl Tool for BoardIssues {
    fn name(&self) -> &'static str {
        "board-issues"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "view": {
                    "description": "\"mine\" = assigned to the caller; \"all\" (default).",
                    "type": "string",
                },
                "query": {
                    "description": "Text to find in the title, or an identifier such as \"LAM-275\".",
                    "type": "string",
                },
                "team": { "description": "Team key (e.g. \"LAM\"). Omit for all teams.", "type": "string" },
                "state": {
                    "description": "Lifecycle type: triage|backlog|unstarted|started|completed|canceled",
                    "type": "string",
                },
                "assignee": {
                    "description": "\"me\", \"unassigned\", a numeric user id, or an email.",
                    "type": "string",
                },
                "priority": { "description": "0=No priority, 1=Urgent, 2=High, 3=Medium, 4=Low", "type": "integer" },
                "labels": {
                    "description": "Label names; AND across labels.",
                    "items": { "type": "string" },
                    "type": "array",
                },
                "project": { "description": "Project slug.", "type": "string" },
                "cycle_number": { "description": "Cycle number.", "type": "integer" },
                "limit": { "description": "Max results, default 50, at most 200.", "type": "integer" },
                "workspace_slug": { "description": "Optional workspace override.", "type": "string" },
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
        ToolError::output(board_issues(ctx, &arguments).await)
    }
}

async fn board_issues(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&BoardIssues, arguments)?;

    let mut issues = ws.query::<Issue>().filter(Issue::archived_at.is_null());

    if args.get("view").map(php_string).as_deref() == Some("mine") {
        issues = issues.filter(Issue::assignee_user_id.eq(ctx.user.id));
    }

    issues = filters::apply(&ws, ctx.user.id, &args, issues).await?;

    let search = args.get("query").map(php_string).unwrap_or_default();
    let search = php_trim(&search);
    if !search.is_empty() {
        issues = issues.filter(search_condition(&ws, search));
    }

    let limit = args.get("limit").map_or(50, php_int);
    let issues = issues
        .in_order_of(Issue::priority, PRIORITY_ORDER)
        .order_by(Issue::updated_at.desc())
        .limit(u64::try_from(limit).unwrap_or(0))
        .get()
        .await?;

    let board = Board::load(&ws, &issues).await?;
    let rows: Vec<Value> = issues.iter().map(|issue| board.row(issue)).collect();
    Ok(json!({ "count": issues.len(), "issues": rows }))
}

/// Title contains the text, or the identifier is exactly the one typed. `%`, `_` and `!` match
/// themselves (the text comes from a search box).
///
/// PHP writes `LOWER(title) LIKE ? ESCAPE '!'` over the lower-cased, `!`-escaped text. The
/// framework's `contains` binds the pattern and escapes `%`, `_` and `\` with a backslash, which
/// matches the same literal text; the column's `_ci` collation already ignores case, so the
/// `LOWER` adds nothing.
fn search_condition(ws: &crate::core::workspace::CurrentWorkspace, search: &str) -> laravel::db::Condition {
    let by_title = Issue::title.contains(search);
    match identifier::parse(search) {
        Some((key, number)) => {
            let teams = ws.query::<Team>().filter(Team::key.eq(key)).select_column(Team::id);
            by_title | (Issue::number.eq(number) & Issue::team_id.is_in(teams))
        }
        None => by_title,
    }
}
