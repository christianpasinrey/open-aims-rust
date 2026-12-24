//! How the tools tell a client.

use serde::Serialize;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::clients::models::{Client, ClientTeam};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::Team;

#[derive(Serialize)]
pub(super) struct ToldClient {
    pub id: u64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub status: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub contact_name: Option<String>,
    pub projects: Vec<ToldProject>,
    pub teams: Vec<ToldTeam>,
}

#[derive(Serialize)]
pub(super) struct ToldProject {
    pub name: String,
    pub slug: String,
}

#[derive(Serialize)]
pub(super) struct ToldTeam {
    pub key: String,
    pub name: String,
}

pub(super) const ARCHIVED: &str = "archivado";

/// `lead`, `cliente` or `archivado`.
pub(super) fn status(client: &Client) -> String {
    if client.archived_at.is_some() {
        ARCHIVED.to_owned()
    } else {
        client.status.clone()
    }
}

/// The client as stored now.
pub(super) async fn told(ws: &CurrentWorkspace, client: &Client) -> laravel::Result<ToldClient> {
    let client = ws
        .query::<Client>()
        .filter(Client::id.eq(client.id))
        .first_or_fail()
        .await?;
    let projects = ws
        .query::<Project>()
        .filter(Project::client_id.eq(client.id))
        .order_by(Project::name)
        .get()
        .await?;
    let teams = ws
        .query::<ClientTeam>()
        .filter(ClientTeam::client_id.eq(client.id))
        .pluck(ClientTeam::team_id)
        .await?;
    let teams = ws
        .query::<Team>()
        .filter(Team::id.is_in(teams))
        .order_by(Team::key)
        .get()
        .await?;
    Ok(ToldClient {
        id: client.id,
        name: client.display_name(),
        status: status(&client),
        kind: client.kind,
        email: client.email,
        phone: client.phone,
        contact_name: client.contact_name,
        projects: projects
            .into_iter()
            .map(|project| ToldProject {
                name: project.name,
                slug: project.slug,
            })
            .collect(),
        teams: teams
            .into_iter()
            .map(|team| ToldTeam {
                key: team.key,
                name: team.name,
            })
            .collect(),
    })
}

impl ToldClient {
    /// ` — projects: Web; teams: LAM, JAN`, or nothing.
    pub fn links(&self) -> String {
        let mut links = Vec::new();
        if !self.projects.is_empty() {
            let names: Vec<&str> = self.projects.iter().map(|project| project.name.as_str()).collect();
            links.push(laravel::lang::get!("projects: :names", names = names.join(", ")));
        }
        if !self.teams.is_empty() {
            let keys: Vec<&str> = self.teams.iter().map(|team| team.key.as_str()).collect();
            links.push(laravel::lang::get!("teams: :names", names = keys.join(", ")));
        }
        if links.is_empty() {
            String::new()
        } else {
            format!(" — {}", links.join("; "))
        }
    }
}
