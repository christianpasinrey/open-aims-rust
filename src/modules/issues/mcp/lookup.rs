//! What `IssuesArchive`, `IssuesDelete` and `IssuesComment` each write inline in PHP: the workspace
//! with a fixed failure text, and the team and issue an identifier names, with their own messages.

use serde_json::Value;

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::{McpContext, ToolError};
use crate::modules::issues::identifier;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

/// The identifier rule all three tools share (PHP's `Validator::make` first line).
pub const IDENTIFIER_RULE: &str = r"required|string|regex:/^[A-Za-z]+-\d+$/";

/// `bindWorkspace` as these tools use it: every resolution failure answers `No active workspace.`
/// (PHP returns that literal instead of `workspaceError()`), a non-string slug is still a failure.
pub async fn resolve_or_no_active_workspace(
    ctx: &McpContext,
    arguments: &Value,
) -> Result<CurrentWorkspace, ToolError> {
    match resolve_workspace(ctx, workspace_slug(arguments)?).await {
        Err(ToolError::Message(_)) => Err(ToolError::message("No active workspace.")),
        resolved => resolved,
    }
}

/// The team the key of `typed` names in the workspace and its live issue. Both lookups go through
/// the door: another workspace's key is "Team '{KEY}' not found." like an unknown one, and a trashed
/// issue is "Issue {typed} not found." (`typed` as the caller wrote it). `typed` passed the
/// identifier rule, so it parses.
pub async fn team_and_issue(ws: &CurrentWorkspace, typed: &str) -> Result<(Team, Issue), ToolError> {
    let (key, number) =
        identifier::parse(typed).ok_or_else(|| ToolError::failed("a validated identifier does not parse"))?;
    let Some(team) = ws.query::<Team>().filter(Team::key.eq(&key)).first().await? else {
        return Err(ToolError::message(format!("Team '{key}' not found.")));
    };
    let issue = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?;
    match issue {
        Some(issue) => Ok((team, issue)),
        None => Err(ToolError::message(format!("Issue {typed} not found."))),
    }
}
