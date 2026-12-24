//! The fork's `makeClientFixture`: two clients with a project each, a contact of the first one and a
//! project with no client.

use app::models::User;
use app::modules::clients::models::{Client, PERSON};
use app::modules::issues::models::Issue;
use app::modules::projects::models::Project;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{WsFixture, two_workspaces};

pub struct ClientsWorld {
    pub a: WsFixture,
    pub b: WsFixture,
    pub client: Client,
    pub other_client: Client,
    pub contact: User,
    /// The client's.
    pub project: Project,
    pub other_project: Project,
    pub internal_project: Project,
    /// In the client's project.
    pub issue: Issue,
}

pub async fn clients_world(app: &Application) -> laravel::Result<ClientsWorld> {
    let (a, b) = two_workspaces(app).await?;
    let client = create!(Client::factory() {
        workspace_id: a.workspace.id,
        company_name: "Clínica Ejemplo SL",
        email: "contacto@clinica.test",
    })
    .await?;
    let other_client = create!(Client::factory() {
        workspace_id: a.workspace.id,
        kind: PERSON,
        company_name: None::<String>,
        first_name: "Ana",
        last_name: "Pérez",
        email: "ana@otra.test",
    })
    .await?;
    let contact = create!(User::factory() { email: "portal@clinica.test", client_id: client.id }).await?;
    let project = project_for(&a, "web-de-reservas", Some(&client)).await?;
    let other_project = project_for(&a, "app-de-ana", Some(&other_client)).await?;
    let internal_project = project_for(&a, "interno", None).await?;
    let issue = Issue::factory()
        .in_team(&a.team, &a.states[2], &a.user)
        .create()
        .number(100_u64)
        .title("Exportar PDF")
        .project_id(project.id)
        .await?;

    Ok(ClientsWorld {
        a,
        b,
        client,
        other_client,
        contact,
        project,
        other_project,
        internal_project,
        issue,
    })
}

pub async fn project_for(ws: &WsFixture, slug: &str, client: Option<&Client>) -> laravel::Result<Project> {
    create!(Project::factory() {
        workspace: &ws.workspace,
        name: slug,
        slug: slug,
        client_id: client.map(|client| client.id),
        creator_user_id: ws.user.id,
    })
    .await
}
