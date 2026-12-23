//! The fork's `LabelsDelete`: the labels page's delete, in two steps.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_label;
use crate::mcp::validation::{Rules, confirmed, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::labels::handlers::issue_counts;
use crate::modules::workspaces::mcp::resolve::require_admin;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Delete a label for good (workspace owners/admins only, like the web): it disappears from every issue that carries it, and that cannot be undone. Two steps: a call without `confirm: true` deletes NOTHING and says which label would go and how many issues carry it — read it to the user, then repeat with `confirm: true`. Pick the label by name (case ignored) or id; pass `team_key` when several teams share the name.";

const RULES: Rules = &[
    ("label", "required|string|max:80"),
    ("team_key", "nullable|string|max:80"),
    ("confirm", "sometimes|boolean"),
];

pub struct LabelsDelete;

#[async_trait]
impl Tool for LabelsDelete {
    fn name(&self) -> &'static str {
        "labels-delete"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "label": { "description": "Current label name (case ignored) or its id.", "type": "string" },
        "team_key": { "description": "Team key, needed only when several teams have a label with that name.", "type": "string" },
        "confirm": { "description": "true only after the user confirmed what a first call without it read back.", "type": "boolean" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["label"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(labels_delete(ctx, &arguments)).await)
    }
}

async fn labels_delete(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let args = validate(&LabelsDelete, arguments)?;
    let (team, label) = named_label(&ws, &args).await?;
    let issues = issue_counts(&ws, vec![label.id]).await?.remove(&label.id).unwrap_or(0);
    if !confirmed(&args) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been deleted. The label “:label” of :team would go, and the issues that carry it (:issues) would lose it. It cannot be undone. Confirm it with the user and repeat with label: “:id” and confirm: true.",
            label = label.name,
            team = team.key,
            issues = issues,
            id = label.id
        )));
    }
    ws.force_delete(&label).await?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "Label “:label” of :team deleted. Issues that carried it: :issues.",
            label = label.name,
            team = team.key,
            issues = issues
        ),
        "deleted": { "team_key": team.key, "name": label.name },
        "issues_affected": issues,
    }))
}
