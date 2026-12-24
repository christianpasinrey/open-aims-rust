use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_string;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::User;
use crate::modules::agents::handoff;
use crate::modules::issues::mcp::lookup::{Guess, named_by_text};
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Plan a teammate's queue: the order in which an agent (or person) will pick up their not-started issues with issues-next. Pass `owner` and `order`, a list of identifiers first to last. Priority still goes first (urgent before low): change it with issues-update. Issues not in that queue are reported in `skipped`; to move work between queues use issues-handoff.";

const RULES: Rules = &[
    ("owner", "required|string|max:255"),
    ("order", "required|array|max:100"),
    ("order.*", "string|max:255"),
];

pub struct AgentsQueueOrder;

#[async_trait]
impl Tool for AgentsQueueOrder {
    fn name(&self) -> &'static str {
        "agents-queue-order"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "owner": {"description": "Whose queue: agent or person name, email or \"me\".", "type": "string"},
                "order": {"description": "Issue ids, first to pick up first.", "items": {"type": "string"}, "type": "array"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["owner", "order"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(agents_queue_order(ctx, &arguments)).await)
    }
}

async fn agents_queue_order(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&AgentsQueueOrder, arguments)?;
    let owner = args.get("owner").map(php_string).unwrap_or_default();
    let owner = match workspace_member(&ws, Some(&owner), ctx.user.id).await? {
        Ok(Some(id)) => User::find_or_fail(id).await?,
        _ => {
            return Err(ToolError::message(laravel::lang::get!(
                "“:name” is not in this workspace. See the names with agents-list.",
                name = owner
            )));
        }
    };

    let (mut issues, mut names, mut unknown) = (Vec::new(), Vec::new(), Vec::new());
    for reference in args.items("order").into_iter().map(php_string) {
        match named_by_text(&ws, &reference, Guess::Never).await {
            Ok(named) => {
                names.push(named.identifier());
                issues.push(named.issue);
            }
            Err(ToolError::Message(_)) => unknown.push(reference),
            Err(error) => return Err(error),
        }
    }
    let left_out = handoff::order(&ws, owner.id, &issues).await?;
    let (mut ordered, mut skipped) = (Vec::new(), Vec::new());
    for (issue, name) in issues.iter().zip(names) {
        if left_out.contains(&issue.id) {
            skipped.push(name);
        } else {
            ordered.push(name);
        }
    }

    let mut summary = laravel::lang::get!(
        "Queue of :name: :order.",
        name = owner.name,
        order = ordered.join(" → ")
    );
    if !skipped.is_empty() {
        summary.push(' ');
        summary.push_str(&laravel::lang::get!(
            "Not in their queue: :issues.",
            issues = skipped.join(", ")
        ));
    }
    Ok(json!({ "ordered": ordered, "skipped": skipped, "unknown": unknown, "summary": summary }))
}
