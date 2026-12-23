//! What `IssuesArchive`, `IssuesDelete`, `IssuesComment`, `IssuesGet`, `IssuesUpdate` and
//! `IssuesTransition` each write inline in PHP: the workspace with a fixed failure text (the first
//! three), and the team and issue an identifier names, with their own messages.

use serde_json::Value;

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::{McpContext, ToolError};
use crate::modules::issues::identifier;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::{Team, WorkflowState};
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
    let (key, number) = parse(typed)?;
    let team = team(ws, &key).await?;
    let issue = issue(ws, &team, number, typed).await?;
    Ok((team, issue))
}

/// The upper-cased key and the number of an identifier that passed [`IDENTIFIER_RULE`]. For a tool
/// that does something between the two lookups (`issues-transition` finds the state first).
pub fn parse(typed: &str) -> Result<(String, u64), ToolError> {
    identifier::parse(typed).ok_or_else(|| ToolError::failed("a validated identifier does not parse"))
}

/// The team `key` names: "Team '{key}' not found." otherwise.
pub async fn team(ws: &CurrentWorkspace, key: &str) -> Result<Team, ToolError> {
    match ws.query::<Team>().filter(Team::key.eq(key)).first().await? {
        Some(team) => Ok(team),
        None => Err(ToolError::message(format!("Team '{key}' not found."))),
    }
}

/// The live issue `number` of `team`: "Issue {typed} not found." otherwise.
pub async fn issue(ws: &CurrentWorkspace, team: &Team, number: u64, typed: &str) -> Result<Issue, ToolError> {
    let issue = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?;
    issue.ok_or_else(|| ToolError::message(format!("Issue {typed} not found.")))
}

/// What a tool answers when its write found the issue gone since the tool looked it up
/// ([`identifier::gone_since_read`] made the door's refusal [`identifier::IssueNotFound::Issue`]):
/// `not_found`, the tool's own text for an issue its lookup does not find. Any other error is the
/// failure it is.
pub fn not_found_since_lookup(error: laravel::Error, not_found: impl FnOnce() -> String) -> ToolError {
    if error.downcast_ref::<identifier::IssueNotFound>() == Some(&identifier::IssueNotFound::Issue) {
        ToolError::message(not_found())
    } else {
        error.into()
    }
}

/// The team's state called `typed` (the column ignores case and accents), or else its first state of
/// the kind that word means: a team whose states are in Spanish still understands "Done", and one with
/// its own names "hecha". The team's own names always win.
pub async fn state(ws: &CurrentWorkspace, team_id: u64, typed: &str) -> laravel::Result<Option<WorkflowState>> {
    let states = || ws.query::<WorkflowState>().filter(WorkflowState::team_id.eq(team_id));
    let named = states()
        .filter(WorkflowState::name.eq(typed))
        .order_by(WorkflowState::id)
        .first()
        .await?;
    if named.is_some() {
        return Ok(named);
    }
    let Some(kind) = kind_meant_by(typed) else {
        return Ok(None);
    };
    states()
        .filter(WorkflowState::kind.eq(kind))
        .order_by(WorkflowState::position)
        .order_by(WorkflowState::id)
        .first()
        .await
}

fn kind_meant_by(word: &str) -> Option<&'static str> {
    Some(match word.trim().to_lowercase().as_str() {
        "hecho" | "hecha" | "terminado" | "terminada" | "completado" | "completada" | "finalizado" | "finalizada"
        | "cerrado" | "cerrada" | "done" | "completed" => "completed",
        "en curso" | "en progreso" | "empezado" | "empezada" | "iniciado" | "iniciada" | "started" | "in progress" => {
            "started"
        }
        "pendiente" | "por hacer" | "todo" | "to do" | "unstarted" => "unstarted",
        "backlog" => "backlog",
        "por revisar" | "triage" => "triage",
        "cancelado" | "cancelada" | "canceled" | "cancelled" => "canceled",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::not_found_since_lookup;
    use crate::mcp::ToolError;
    use crate::modules::issues::identifier::IssueNotFound;

    #[test]
    fn only_an_issue_gone_since_the_lookup_is_the_tools_not_found() {
        let gone = not_found_since_lookup(IssueNotFound::Issue.into(), || "Issue ENG-1 not found.".to_owned());
        assert!(matches!(gone, ToolError::Message(text) if text == "Issue ENG-1 not found."));
        for other in [
            laravel::Error::from(IssueNotFound::Team),
            laravel::Error::msg("connection lost"),
        ] {
            assert!(matches!(
                not_found_since_lookup(other, String::new),
                ToolError::Failed(_)
            ));
        }
    }
}
