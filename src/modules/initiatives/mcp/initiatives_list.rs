//! PHP: `App\Modules\Initiatives\Mcp\Tools\InitiativesList`.
//!
//! A fixed number of queries whatever the page holds: the initiatives, the links of exactly those,
//! the live projects among the linked ones, and their owners. `project_count` counts the live
//! projects of this workspace (a link to a trashed project, or to one of another workspace, counts for
//! nothing); an owner who is not a member is not named (decision D46). Caps, as PHP: `limit` is 1 to
//! 100 (default 50); name order, the id breaking PHP's ties.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use serde_json::{Value, json};

use super::initiative_url;
use crate::mcp::validation::{Rules, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::initiatives::models::{Initiative, InitiativeProject};
use crate::modules::projects::models::Project;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "List initiatives in the workspace. Optional state filter (planned, active, completed, \
     canceled). Each row carries `project_count`; use `projects-list` for the projects themselves and \
     `projects-get` to confirm which initiative a given project rolls up to.";

const RULES: Rules = &[
    ("state", "nullable|string|in:planned,active,completed,canceled"),
    ("limit", "nullable|integer|min:1|max:100"),
];

const DEFAULT_LIMIT: u64 = 50;

pub struct InitiativesList;

#[async_trait]
impl Tool for InitiativesList {
    fn name(&self) -> &'static str {
        "initiatives-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "state": { "description": "planned|active|completed|canceled", "type": "string" },
                "limit": { "type": "integer" },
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
        ToolError::output(Box::pin(initiatives_list(ctx, &arguments)).await)
    }
}

async fn initiatives_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&InitiativesList, arguments)?;

    let mut initiatives = ws.query::<Initiative>();
    if let Some(state) = args.filled("state") {
        initiatives = initiatives.filter(Initiative::state.eq(php_string(state)));
    }
    let limit = args.get("limit").map_or(DEFAULT_LIMIT, |limit| {
        u64::try_from(php_int(limit)).unwrap_or(DEFAULT_LIMIT)
    });
    let initiatives = initiatives
        .order_by(Initiative::name)
        .order_by(Initiative::id)
        .limit(limit)
        .get()
        .await?;

    let ids: Vec<u64> = initiatives.iter().map(|initiative| initiative.id).collect();
    let links = if ids.is_empty() {
        Vec::new()
    } else {
        ws.query::<InitiativeProject>()
            .filter(InitiativeProject::initiative_id.is_in(ids))
            .get()
            .await?
    };
    let linked: Vec<u64> = links
        .iter()
        .map(|link| link.project_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let live: HashSet<u64> = if linked.is_empty() {
        HashSet::new()
    } else {
        ws.query::<Project>()
            .filter(Project::id.is_in(linked))
            .pluck(Project::id)
            .await?
            .into_iter()
            .collect()
    };
    let mut projects: HashMap<u64, u64> = HashMap::new();
    for link in links.iter().filter(|link| live.contains(&link.project_id)) {
        *projects.entry(link.initiative_id).or_default() += 1;
    }
    let owners = member_users(
        &ws,
        initiatives.iter().filter_map(|initiative| initiative.owner_user_id),
    )
    .await?;

    Ok(json!({
        "count": initiatives.len(),
        "initiatives": initiatives.iter().map(|initiative| json!({
            "slug": initiative.slug,
            "name": initiative.name,
            "state": initiative.state,
            "owner": initiative.owner_user_id.and_then(|id| owners.get(&id)).map(|owner| &owner.name),
            "project_count": projects.get(&initiative.id).copied().unwrap_or(0),
            "target_date": initiative.target_date.map(|day| day.to_string()),
            "url": initiative_url(&initiative.slug),
        })).collect::<Vec<_>>(),
    }))
}
