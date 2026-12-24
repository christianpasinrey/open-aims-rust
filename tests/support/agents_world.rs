//! The client's world with an agent of the first workspace, and what the tests of agents and reviews
//! say about it.

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::agents::identity;
use app::modules::issues::models::Issue;
use app::modules::projects::models::ProjectTeam;
use app::modules::teams::models::Team;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::clients_world::{ClientsWorld, clients_world};
use super::mcp::{call_tool, payload};

pub const TRIAGE: usize = 0;
pub const BACKLOG: usize = 1;
pub const TODO: usize = 2;
pub const IN_PROGRESS: usize = 3;
pub const DONE: usize = 4;
pub const CANCELED: usize = 5;

pub struct AgentsWorld {
    pub w: ClientsWorld,
    /// "Claude Code".
    pub agent: User,
    pub token: String,
}

pub async fn agents_world(app: &Application) -> laravel::Result<AgentsWorld> {
    let w = clients_world(app).await?;
    create!(ProjectTeam {
        project_id: w.project.id,
        team_id: w.a.team.id
    })
    .await?;
    // The fixtures number their issues by hand.
    update!(Team::query().filter(Team::id.eq(w.a.team.id)) { issue_counter: 1000_u64 }).await?;
    let ws = w.a.door().await?;
    let (agent, token) = identity::create(&ws, "Claude Code", Some("Desarrolla".to_owned())).await?;
    Ok(AgentsWorld { w, agent, token })
}

impl AgentsWorld {
    pub fn owner(&self) -> &User {
        &self.w.a.user
    }

    pub async fn door(&self, user: &User) -> laravel::Result<CurrentWorkspace> {
        Ok(CurrentWorkspace::for_member(self.w.a.workspace.clone(), user.id)
            .await?
            .expect("a member"))
    }

    pub async fn another_agent(&self, name: &str) -> laravel::Result<User> {
        let ws = self.door(self.owner()).await?;
        Ok(identity::create(&ws, name, None).await?.0)
    }

    pub async fn issue(
        &self,
        number: u64,
        title: &str,
        state: usize,
        assignee: Option<&User>,
        priority: u8,
    ) -> laravel::Result<Issue> {
        Issue::factory()
            .in_team(&self.w.a.team, &self.w.a.states[state], &self.w.a.user)
            .create()
            .number(number)
            .title(title)
            .priority(priority)
            .assignee_user_id(assignee.map(|user| user.id))
            .await
    }

    pub fn id(&self, issue: &Issue) -> String {
        format!("{}-{}", self.w.a.team.key, issue.number)
    }

    pub fn state(&self, state: usize) -> u64 {
        self.w.a.states[state].id
    }
}

pub async fn fresh(issue: &Issue) -> laravel::Result<Issue> {
    Issue::find_or_fail(issue.id).await
}

/// What the tool answers `user`; fails when it refuses.
pub async fn tool(app: &Application, user: &User, name: &str, arguments: Value) -> Value {
    let result = call_tool(app, user, name, arguments).await;
    assert_ne!(result["isError"], true, "{name} refused: {result}");
    payload(&result)
}

pub fn props(response: &TestResponse) -> Value {
    serde_json::to_value(&response.assert_inertia().page().props).unwrap()
}

pub fn confirmed() -> Value {
    json!({ "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() } })
}
