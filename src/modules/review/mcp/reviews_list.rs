use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::review::deliveries;
use crate::modules::review::models::Delivery;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Deliveries waiting for review in the workspace: issue, who handed it in, summary, preview link, evidence per acceptance criterion and media links. A QA agent can pre-check them and comment on the issue (issues-comment); approving or returning is for humans (reviews-decide). Spanish `summary`.";

pub struct ReviewsList;

#[async_trait]
impl Tool for ReviewsList {
    fn name(&self) -> &'static str {
        "reviews-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
        })
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(reviews_list(ctx, &arguments)).await)
    }
}

const MOST: usize = 50;

async fn reviews_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let mut pending = deliveries::pending(&ws).await?;
    pending.truncate(MOST);
    let teams = ws.query::<Team>().get().await?;
    let waiting: Vec<&Delivery> = pending.iter().map(|(delivery, _)| delivery).collect();
    let mut rows = deliveries::json(&ws, waiting).await?;
    let mut names = Vec::new();
    for (row, (_, issue)) in rows.iter_mut().zip(&pending) {
        let key = teams
            .iter()
            .find(|team| team.id == issue.team_id)
            .map_or("ISSUE", |team| team.key.as_str());
        let identifier = format!("{key}-{}", issue.number);
        row["issue"] = json!(identifier);
        row["title"] = json!(issue.title);
        names.push(identifier);
    }
    let summary = if rows.is_empty() {
        laravel::lang::get!("There are no deliveries waiting for review.")
    } else {
        laravel::lang::choice!(
            rows.len(),
            ":count delivery to review: :issues.",
            ":count deliveries to review: :issues.",
            issues = names.join(", ")
        )
    };

    Ok(json!({ "summary": summary, "deliveries": rows }))
}
