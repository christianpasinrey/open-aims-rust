//! PHP's `WorkspaceProvisioner`: the one way a workspace is created, from the web and from MCP.

use laravel::db;

use crate::actions::deadlocks::{outermost, retrying_deadlocks};
use crate::core::workspace::{CurrentWorkspace, memberships_of};
use crate::modules::teams::provisioner::{DefaultState, NewTeam, create_team_with};

pub const DEFAULT_JOIN_POLICY: &str = "request";
/// The workspaces module's `max_workspaces_per_user`.
pub const MAX_OWNED_WORKSPACES: usize = 10;

/// Whether `user_id` (the authenticated principal) already owns as many workspaces as allowed.
pub async fn has_reached_limit(user_id: u64) -> laravel::Result<bool> {
    let owned = memberships_of(user_id)
        .await?
        .iter()
        .filter(|membership| membership.workspace.owner_user_id == user_id)
        .count();
    Ok(owned >= MAX_OWNED_WORKSPACES)
}

/// PHP's `WorkspaceProvisioner::create`: the workspace, its owner membership and its first team with
/// the default workflow states, in one transaction, so a failure in any step leaves nothing behind.
/// `states` is a seam for the rollback test; the route passes `DEFAULT_STATES`.
pub async fn create_with_first_team(
    owner_user_id: u64,
    name: &str,
    join_policy: &str,
    team: NewTeam,
    states: &[DefaultState],
) -> laravel::Result<CurrentWorkspace> {
    // Run again after a deadlock, as every root of team creation (task 3.11, review I1): the whole
    // onboarding rolls back and starts again from the same input (a new workspace row and slug); the
    // session is written by the caller after the commit.
    retrying_deadlocks(|| {
        let team = team.clone();
        async move {
            db::transaction(async |transaction| {
                outermost(transaction.level())?;
                let ws = CurrentWorkspace::create_workspace(owner_user_id, name, join_policy).await?;
                create_team_with(&ws, team.clone(), states).await?;
                Ok(ws)
            })
            .await
        }
    })
    .await
}
