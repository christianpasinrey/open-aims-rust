//! PHP: `App\Modules\Views\Mcp\Tools\ViewsList`.
//!
//! The views the caller can see ([`visible_to`]: their own personal ones, every team and workspace
//! view) of the workspace the token or `workspace_slug` selects, by scope and name (the id breaks
//! PHP's ties). Two queries whatever the number of views: the views and their owners, who are named
//! only while members (decision D46). At most [`MAX_VIEWS`] views are listed: past it `count` is still the number of visible views and
//! `truncated: true` is added (PHP lists them all).

mod named;
mod views_delete;
mod views_save;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::views::lookup::visible_to;
use crate::modules::views::models::IssueView;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

/// Views `views-list` returns. PHP returns every view the caller can see.
pub const MAX_VIEWS: u64 = 500;

const DESCRIPTION: &str = "List saved issue views (repo-style saved searches). Includes the authenticated user's \
     personal views, team-scoped views for teams they belong to, and workspace-wide views.";

/// The view tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(ViewsList),
        Box::new(views_save::ViewsSave),
        Box::new(views_delete::ViewsDelete),
    ]
}

pub struct ViewsList;

#[async_trait]
impl Tool for ViewsList {
    fn name(&self) -> &'static str {
        "views-list"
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
        ToolError::output(Box::pin(views_list(ctx, &arguments)).await)
    }
}

async fn views_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let visible = || ws.query::<IssueView>().filter(visible_to(ctx.user.id));
    let mut views = visible()
        .order_by(IssueView::scope)
        .order_by(IssueView::name)
        .order_by(IssueView::id)
        .limit(MAX_VIEWS + 1)
        .get()
        .await?;
    let truncated = views.len() as u64 > MAX_VIEWS;
    views.truncate(MAX_VIEWS as usize);
    let count = if truncated {
        visible().count().await?
    } else {
        views.len() as u64
    };
    let owners = member_users(&ws, views.iter().map(|view| view.owner_user_id)).await?;

    let mut answer = json!({
        "count": count,
        "views": views.iter().map(|view| json!({
            "id": view.id,
            "name": view.name,
            "description": view.description,
            "scope": view.scope,
            "is_favorite": view.is_favorite,
            "owner": owners.get(&view.owner_user_id).map(|owner| &owner.name),
            "url": format!("/views/{}", view.id),
        })).collect::<Vec<_>>(),
    });
    if truncated {
        answer["truncated"] = json!(true);
    }
    Ok(answer)
}
