//! PHP's `App\Core\Mcp\ResolvesWorkspace`: every tool resolves its workspace first.
//!
//! Everything comes from the caller's own memberships (`memberships_of`, keyed by the token's
//! user), so another workspace is never read, not even to learn that its slug exists.

use serde_json::Value;

use crate::core::workspace::{CurrentWorkspace, memberships_of};
use crate::mcp::{McpContext, ToolError};
use crate::modules::workspaces::models::Workspace;

/// The `workspace_slug` description most tools share.
pub const WORKSPACE_SLUG_DESCRIPTION: &str = "Workspace slug. Omit only when the user belongs to a single workspace — \
     when omitted the FIRST membership by id is used, which may not be the one the user means. \
     Get valid slugs from the `current` tool.";

/// The door for the caller: the workspace `slug` names, or without one the caller's first
/// membership by id. An explicit slug that is not one of the caller's workspaces is an error
/// listing the slugs they may use, never a fallback to another workspace.
pub async fn resolve_workspace(ctx: &McpContext, slug: Option<&str>) -> Result<CurrentWorkspace, ToolError> {
    let workspaces = member_workspaces(ctx).await?;

    let chosen = match slug.filter(|slug| !slug.is_empty()) {
        Some(slug) => {
            let Some(workspace) = workspaces.iter().find(|workspace| same_slug(&workspace.slug, slug)) else {
                return Err(ToolError::message(format!(
                    "Workspace '{slug}' not found or you are not a member. Available: {}.",
                    available_slugs(workspaces)
                )));
            };
            workspace.clone()
        }
        None => match workspaces.into_iter().next() {
            Some(first) => first,
            None => return Err(ToolError::message("You do not belong to any workspace.")),
        },
    };

    CurrentWorkspace::for_member(chosen, ctx.user.id)
        .await?
        .ok_or_else(|| ToolError::message("No active workspace for this user."))
}

/// `workspace_slug` as PHP's tools read it. PHP declares the parameter `?string` under strict
/// types, so any other JSON type is a type error there: it fails the call here too.
pub fn workspace_slug(arguments: &Value) -> Result<Option<&str>, ToolError> {
    match arguments.get("workspace_slug") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(slug)) => Ok(Some(slug)),
        Some(other) => Err(ToolError::Failed(laravel::Error::msg(format!(
            "workspace_slug must be a string, got {other}"
        )))),
    }
}

/// Every workspace the caller is a member of, ordered by name (PHP: `orderBy('name')`).
pub async fn available_workspaces(ctx: &McpContext) -> laravel::Result<Vec<Workspace>> {
    Ok(by_name(member_workspaces(ctx).await?))
}

/// MySQL orders `name` case-insensitively (`utf8mb4_unicode_ci`); ties keep membership order.
fn by_name(mut workspaces: Vec<Workspace>) -> Vec<Workspace> {
    workspaces.sort_by_key(|workspace| workspace.name.to_lowercase());
    workspaces
}

/// The caller's workspaces, oldest membership first.
async fn member_workspaces(ctx: &McpContext) -> laravel::Result<Vec<Workspace>> {
    Ok(memberships_of(ctx.user.id)
        .await?
        .iter()
        .map(|membership| (*membership.workspace).clone())
        .collect())
}

fn available_slugs(workspaces: Vec<Workspace>) -> String {
    if workspaces.is_empty() {
        return "(none)".to_owned();
    }
    by_name(workspaces)
        .iter()
        .map(|workspace| workspace.slug.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// PHP compares the slug in MySQL (`utf8mb4_unicode_ci`): case-insensitive, trailing spaces ignored.
fn same_slug(stored: &str, requested: &str) -> bool {
    stored.trim_end_matches(' ').to_lowercase() == requested.trim_end_matches(' ').to_lowercase()
}
