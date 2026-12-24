//! PHP's `App\Core\Mcp\ResolvesWorkspace`: every tool resolves its workspace first.
//!
//! An explicit slug goes through `CurrentWorkspace::for_member_by_slug`, which cannot tell an
//! unknown slug from another member's workspace; the rest comes from the caller's own
//! memberships (`memberships_of` and `workspaces_of`, keyed by the token's user). `Workspace` is never queried here.

use serde_json::Value;

use crate::core::workspace::{CurrentWorkspace, memberships_of, workspaces_of};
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
    if let Some(slug) = slug.filter(|slug| !slug.is_empty()) {
        return match CurrentWorkspace::for_member_by_slug(slug, ctx.user.id).await? {
            Some(door) => Ok(door),
            None => Err(ToolError::message(format!(
                "Workspace '{slug}' not found or you are not a member. Available: {}.",
                available_slugs(&available_workspaces(ctx).await?)
            ))),
        };
    }

    let Some(first) = member_workspaces(ctx).await?.into_iter().next() else {
        return Err(ToolError::message("You do not belong to any workspace."));
    };
    CurrentWorkspace::for_member(first, ctx.user.id)
        .await?
        .ok_or_else(|| ToolError::message("No active workspace for this user."))
}

/// The web's rule for destructive actions, as a tool error: everyone but a guest.
pub fn require_editor(ws: &CurrentWorkspace) -> Result<(), ToolError> {
    if ws.is_editor() {
        Ok(())
    } else {
        Err(ToolError::message("Los invitados no pueden hacer esto."))
    }
}

/// The web's rule for settings, as a tool error: owners and admins.
pub fn require_admin(ws: &CurrentWorkspace) -> Result<(), ToolError> {
    const REFUSAL: &str = "Only owners or admins can do this.";
    ws.require_admin(REFUSAL)
        .map_err(|_| ToolError::message(laravel::lang::get!(REFUSAL)))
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
    workspaces_of(ctx.user.id).await
}

/// The caller's workspaces, oldest membership first.
async fn member_workspaces(ctx: &McpContext) -> laravel::Result<Vec<Workspace>> {
    Ok(memberships_of(ctx.user.id)
        .await?
        .iter()
        .map(|membership| (*membership.workspace).clone())
        .collect())
}

fn available_slugs(workspaces: &[Workspace]) -> String {
    if workspaces.is_empty() {
        return "(none)".to_owned();
    }
    workspaces
        .iter()
        .map(|workspace| workspace.slug.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}
