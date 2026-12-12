//! PHP: `App\Modules\Issues\Mcp\Tools\LabelsList`.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::models::{Label, Team};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List every label defined on a team, with its colour and description. \
     Labels are per-team, never global. Call this BEFORE passing `labels` to issues-create / \
     issues-update: those tools only attach labels that already exist and report the rest in \
     `labels_unknown`. Use `labels-ensure` to create missing ones.";

const RULES: Rules = &[("team_key", "required|string|max:16")];

pub struct LabelsList;

#[async_trait]
impl Tool for LabelsList {
    fn name(&self) -> &'static str {
        "labels-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team_key": { "description": "Team key (e.g. \"LAM\").", "type": "string" },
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
        ToolError::output(labels_list(ctx, &arguments).await)
    }
}

async fn labels_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&LabelsList, arguments)?;
    let team_key = args.get("team_key").map(php_string).unwrap_or_default();

    let Some(team) = ws
        .query::<Team>()
        .filter(Team::key.eq(team_key.to_ascii_uppercase()))
        .first()
        .await?
    else {
        return Err(ToolError::message(format!(
            "Team '{team_key}' not found in workspace '{}'.",
            ws.workspace().slug
        )));
    };

    let labels = ws
        .query::<Label>()
        .filter(Label::team_id.eq(team.id))
        .order_by(Label::name)
        .order_by(Label::id)
        .get()
        .await?;

    Ok(json!({
        "team_key": team.key,
        "count": labels.len(),
        "labels": labels.iter().map(|label| json!({
            "name": label.name,
            "color": label.color,
            "description": label.description,
        })).collect::<Vec<_>>(),
    }))
}
