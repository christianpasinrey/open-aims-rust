//! Which client a project is for.

use laravel::model::Fill;
use laravel::prelude::*;

use super::lookup::{NOT_ALLOWED, client_by_id};
use super::models::Client;
use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::http::toast;
use crate::modules::projects::models::Project;

#[derive(Fill)]
#[fills(Project)]
struct ForClient {
    client_id: Option<u64>,
}

pub async fn attach(
    ws: CurrentWorkspace,
    Params((client, project)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    let (client, project) = named(&ws, &client, &project).await?;
    ws.update(
        &project,
        ForClient {
            client_id: Some(client.id),
        },
    )
    .await?;
    toast::success(laravel::lang::get!("Project assigned to the client."))?;

    Ok(Redirect::back())
}

pub async fn detach(
    ws: CurrentWorkspace,
    Params((client, project)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    let (client, project) = named(&ws, &client, &project).await?;
    if project.client_id != Some(client.id) {
        return Err(project_not_found());
    }
    ws.update(&project, ForClient { client_id: None }).await?;
    toast::success(laravel::lang::get!("Project unlinked from the client."))?;

    Ok(Redirect::back())
}

async fn named(ws: &CurrentWorkspace, client: &str, project: &str) -> laravel::Result<(Client, Project)> {
    ws.require_editor(NOT_ALLOWED)?;
    let client = client_by_id(ws, client).await?;
    let project = match route_id_or_404(project)? {
        Some(id) => ws.query::<Project>().filter(Project::id.eq(id)).first().await?,
        None => None,
    };
    Ok((client, project.ok_or_else(project_not_found)?))
}

fn project_not_found() -> laravel::Error {
    laravel::abort_with(404, laravel::lang::get!("Project not found."))
}
