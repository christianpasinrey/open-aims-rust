//! The fork's `BacklogReorder`: the order of a project's open issues, saved as the backlog page saves it.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_project;
use crate::mcp::names::listed;
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::identifier;
use crate::modules::issues::mcp::lookup::spoken_identifier;
use crate::modules::issues::models::Issue;
use crate::modules::projects::backlog::save_order;
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use std::collections::HashMap;

/// The issues of the new order a reply lists.
const SHOWN: usize = 100;

const DESCRIPTION: &str = "Reorder the product backlog of a project (its open issues, the order the team pulls work in). `order` lists issue identifiers (e.g. [\"EQ-4\", \"EQ-2\"]); they move to the top of the backlog in that order (or to the bottom with at=\"bottom\") and every other open issue keeps its relative order. \"Put EQ-4 first\" is order=[\"EQ-4\"]; a full list sets the whole order. Every identifier must be an open issue of that project, otherwise nothing changes and the error says which one. The web groups epics (issues with children) apart from loose tasks, so \"first\" means first within its group there. Returns the start of the new order.";

const RULES: Rules = &[
    ("project", "required|string|max:255"),
    ("order", "required|array|max:500"),
    ("order.*", "string|max:64"),
    ("at", "nullable|in:top,bottom"),
];

pub struct BacklogReorder;

#[async_trait]
impl Tool for BacklogReorder {
    fn name(&self) -> &'static str {
        "backlog-reorder"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project": { "description": "Project slug or name.", "type": "string" },
        "order": { "description": "Issue identifiers in the wanted order, e.g. [\"EQ-4\", \"EQ-2\"].", "items": { "type": "string" }, "type": "array" },
        "at": { "description": "Where the listed issues go; default top.", "enum": ["top", "bottom"], "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["project", "order"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(backlog_reorder(ctx, &arguments)).await)
    }
}

async fn backlog_reorder(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&BacklogReorder, arguments)?;
    let named = named_project(&ws, &args.get("project").map(php_string).unwrap_or_default()).await?;
    let project = named.project;

    let open = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::kind.is_not_in(["completed", "canceled"]))
        .pluck(WorkflowState::id)
        .await?;
    let backlog = ws
        .query::<Issue>()
        .filter(Issue::project_id.eq(project.id) & Issue::archived_at.is_null() & Issue::workflow_state_id.is_in(open))
        .order_by(Issue::sort_order)
        .order_by(Issue::number)
        .order_by(Issue::id)
        .get()
        .await?;
    let keys: HashMap<u64, String> = ws
        .query::<Team>()
        .get()
        .await?
        .into_iter()
        .map(|team| (team.id, team.key))
        .collect();
    let identifier_of = |issue: &Issue| {
        format!(
            "{}-{}",
            keys.get(&issue.team_id).map_or("", String::as_str),
            issue.number
        )
    };

    let mut moved: Vec<&Issue> = Vec::new();
    for item in args.items("order") {
        let typed = php_string(item);
        let wanted = spoken_identifier(&typed)
            .and_then(|text| identifier::parse(&text))
            .map(|(key, number)| format!("{key}-{number}"));
        let Some(issue) = backlog.iter().find(|issue| Some(identifier_of(issue)) == wanted) else {
            return Err(ToolError::message(laravel::lang::get!(
                "“:text” is not an open issue of the backlog of “:project”. Nothing has changed. Backlog: :backlog.",
                text = typed,
                project = project.name,
                backlog = listed(backlog.iter().map(identifier_of))
            )));
        };
        if moved.iter().any(|known| known.id == issue.id) {
            return Err(ToolError::message(laravel::lang::get!(
                ":identifier appears twice in `order`. Nothing has changed.",
                identifier = identifier_of(issue)
            )));
        }
        moved.push(issue);
    }

    let bottom = args.get("at").map(php_string).as_deref() == Some("bottom");
    let rest = backlog
        .iter()
        .filter(|issue| !moved.iter().any(|known| known.id == issue.id));
    let order: Vec<&Issue> = if bottom {
        rest.chain(moved.iter().copied()).collect()
    } else {
        moved.iter().copied().chain(rest).collect()
    };
    save_order(&ws, &project, &order.iter().map(|issue| issue.id).collect::<Vec<_>>()).await?;

    let names = listed(moved.iter().map(|issue| identifier_of(issue)));
    Ok(json!({
        "summary": if bottom {
            laravel::lang::get!("Backlog of “:project” reordered: :issues at the bottom.", project = project.name, issues = names)
        } else {
            laravel::lang::get!("Backlog of “:project” reordered: :issues on top.", project = project.name, issues = names)
        },
        "project_slug": project.slug,
        "total": order.len(),
        "backlog": order.iter().take(SHOWN).map(|issue| json!({
            "identifier": identifier_of(issue),
            "title": issue.title,
        })).collect::<Vec<_>>(),
    }))
}
