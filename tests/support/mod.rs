//! Shared fixtures. Each test binary includes this with `mod support;` and may use only part of it.
#![allow(dead_code)]

pub mod mail;
pub mod normalize;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::workspaces::models::{Workspace, WorkspaceMember};
use laravel::Application;
use laravel::model::create;

/// One workspace with its single member, one team, the PHP default workflow states and 3 issues.
pub struct WsFixture {
    pub workspace: Workspace,
    pub user: User,
    pub team: Team,
    pub states: Vec<WorkflowState>,
    pub issues: Vec<Issue>,
}

impl WsFixture {
    /// The door the fixture's own member opens.
    pub async fn door(&self) -> laravel::Result<CurrentWorkspace> {
        Ok(CurrentWorkspace::for_member(self.workspace.clone(), self.user.id)
            .await?
            .expect("the fixture's user is a member"))
    }

    pub fn issue_ids(&self) -> Vec<u64> {
        self.issues.iter().map(|issue| issue.id).collect()
    }

    pub fn state_ids(&self) -> Vec<u64> {
        self.states.iter().map(|state| state.id).collect()
    }
}

/// Workspaces A and B, built the same way, sharing nothing.
pub async fn two_workspaces(_app: &Application) -> laravel::Result<(WsFixture, WsFixture)> {
    Ok((workspace_fixture("AAA").await?, workspace_fixture("BBB").await?))
}

/// Adds `user` to `workspace` with `role`.
pub async fn join(workspace: &Workspace, user: &User, role: &str) -> laravel::Result<WorkspaceMember> {
    create!(WorkspaceMember::factory() {
        workspace: workspace,
        user: user,
        role: role,
    })
    .await
}

const STATES: [(&str, &str); 6] = [
    ("Triage", "triage"),
    ("Backlog", "backlog"),
    ("Todo", "unstarted"),
    ("In Progress", "started"),
    ("Done", "completed"),
    ("Canceled", "canceled"),
];

async fn workspace_fixture(key: &str) -> laravel::Result<WsFixture> {
    let user = User::factory().create().await?;
    let workspace = create!(Workspace::factory() { owner: &user }).await?;
    join(&workspace, &user, "owner").await?;
    let team = create!(Team::factory() {
        workspace: &workspace,
        key: key,
        name: "Engineering",
    })
    .await?;

    let mut states = Vec::new();
    for (position, (name, kind)) in (0_u16..).zip(STATES) {
        states.push(
            create!(WorkflowState::factory() {
                team: &team,
                name: name,
                kind: kind,
                position: position,
            })
            .await?,
        );
    }

    let mut issues = Vec::new();
    for number in 1..=3_u64 {
        issues.push(
            Issue::factory()
                .in_team(&team, &states[1], &user)
                .create()
                .number(number)
                .title(format!("{key}-{number}"))
                .await?,
        );
    }

    Ok(WsFixture {
        workspace,
        user,
        team,
        states,
        issues,
    })
}

pub mod actions_world;
pub mod agents_world;
pub mod clients_world;
pub mod fork;
pub mod graphs_web;
pub mod graphs_world;
pub mod mcp;
pub mod offers_world;
pub mod php_dataset;
pub mod php_dump;
pub mod planning_world;
pub mod projects_world;
pub mod read_world;
// ---- Phase 2 task 7 ----
pub mod write_world;
// ---- end task 7 ----

/// Makes `user` the owner of a workspace of their own, so that `RequireWorkspace` does not send
/// them to onboarding. For tests of routes that have nothing to do with workspaces.
pub async fn give_workspace(user: &User) -> laravel::Result<()> {
    let workspace = create!(Workspace::factory() { owner: user }).await?;
    join(&workspace, user, "owner").await?;
    Ok(())
}

/// A user who belongs to a workspace.
pub async fn user_in_workspace() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    give_workspace(&user).await?;
    Ok(user)
}
