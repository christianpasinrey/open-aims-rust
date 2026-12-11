//! PHP: `App\Modules\Workspaces\Mcp\Tools\Search`.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::mcp::validation::{Rules, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::Team;

const DESCRIPTION: &str = "Full-text search across issues, projects, and cycles in the active \
     workspace. Returns up to `limit` matches sorted by relevance proxy (recency).";

const RULES: Rules = &[
    ("query", "required|string|min:1|max:200"),
    ("limit", "nullable|integer|min:1|max:50"),
];

pub struct Search;

#[async_trait]
impl Tool for Search {
    fn name(&self) -> &'static str {
        "search"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "query": { "description": "Search term (matched against title and description).", "type": "string" },
                "limit": { "description": "Maximum results (1..50, default 10).", "type": "integer" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["query"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(search(ctx, &arguments).await)
    }
}

/// PHP's pattern for the search term: `%`, then the text with `%` and `_` escaped by a backslash,
/// then `%`. The backslash itself is not escaped (a PHP quirk carried over): MySQL's default
/// `LIKE` escape reads one in the text as escaping the next character, and a trailing one makes the
/// final `%` literal. The pattern is bound as a parameter, never part of the SQL text.
fn like_pattern(term: &str) -> String {
    format!("%{}%", term.replace('%', "\\%").replace('_', "\\_"))
}

async fn search(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&Search, arguments)?;

    let term = args.get("query").map(php_string).unwrap_or_default();
    let limit = u64::try_from(args.get("limit").map_or(10, php_int)).unwrap_or(0);
    let pattern = like_pattern(&term);

    let teams = ws.query::<Team>().get().await?;
    let key_of = |team_id: u64| {
        teams
            .iter()
            .find(|team| team.id == team_id)
            .map_or("?", |team| team.key.as_str())
    };

    let issues = ws
        .query::<Issue>()
        .filter(Issue::archived_at.is_null() & (Issue::title.like(&pattern) | Issue::description.like(&pattern)))
        .order_by(Issue::updated_at.desc())
        .limit(limit)
        .get()
        .await?;
    let projects = ws
        .query::<Project>()
        .filter(Project::name.like(&pattern) | Project::description.like(&pattern))
        .order_by(Project::updated_at.desc())
        .limit(limit)
        .get()
        .await?;
    let cycles = ws
        .query::<Cycle>()
        .filter(Cycle::name.like(&pattern) | Cycle::description.like(&pattern))
        .order_by(Cycle::starts_at.desc())
        .limit(limit)
        .get()
        .await?;

    let mut results: Vec<Value> = Vec::new();
    for issue in &issues {
        let identifier = format!("{}-{}", key_of(issue.team_id), issue.number);
        results.push(json!({
            "kind": "issue",
            "identifier": identifier,
            "title": issue.title,
            "url": format!("/issues/{identifier}"),
        }));
    }
    for project in &projects {
        results.push(json!({
            "kind": "project",
            "identifier": project.slug,
            "title": project.name,
            "url": format!("/projects/{}", project.slug),
        }));
    }
    for cycle in &cycles {
        let key = key_of(cycle.team_id);
        results.push(json!({
            "kind": "cycle",
            "identifier": format!("{key}#{}", cycle.number),
            "title": cycle.name,
            "url": format!("/cycles/{}?team={key}", cycle.number),
        }));
    }
    results.truncate(usize::try_from(limit).unwrap_or(0));

    Ok(json!({ "results": results }))
}
