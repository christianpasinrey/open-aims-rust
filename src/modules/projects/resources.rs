//! PHP's `ProjectResourceController`: add a link or an uploaded file to a project, and remove one.
//!
//! The same rules as an issue's resources (`issues::resources`; any member, decision D21), over the
//! shared `media` layer. Every write locks the project first, then its resource and media rows.

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::modules::media::files;
use crate::modules::media::forms::{FileForm, Kind, LinkForm, file_display_name};
use crate::modules::projects::activity;
use crate::modules::projects::lookup::{lock_project, project_by_slug};
use crate::modules::projects::models::{Project, ProjectResource};

#[derive(Fill)]
#[fills(ProjectResource)]
struct NewResource {
    project_id: u64,
    kind: String,
    name: String,
    url: Option<String>,
    created_by_user_id: u64,
}

/// `POST /projects/{slug}/resources`.
pub async fn store(
    ws: CurrentWorkspace,
    Params(slug): Params<String>,
    mut request: Request,
) -> laravel::Result<Redirect> {
    let project = project_by_slug(&ws, &slug).await?;

    request.load_input().await?;
    let kind: Kind = request.parse()?;
    match kind.kind.as_ref().and_then(Value::as_str) {
        Some("link") => {
            add_link(&ws, &project, request.validate().await?).await?;
        }
        Some("file") => add_file(&ws, &project, request.validate().await?).await?,
        _ => {
            return Err(laravel::abort_with(
                422,
                laravel::lang::get!(r#"Resource type must be "file" or "link"."#),
            ));
        }
    }

    Ok(Redirect::back())
}

pub(crate) async fn add_link(
    ws: &CurrentWorkspace,
    project: &Project,
    form: LinkForm,
) -> laravel::Result<ProjectResource> {
    let user_id = ws.user_id();
    db::transaction(async |_| {
        let locked = lock_project(ws, project).await?;
        let resource = ws
            .create(NewResource {
                project_id: locked.id,
                kind: "link".to_owned(),
                name: form.name,
                url: Some(form.url),
                created_by_user_id: user_id,
            })
            .await?;
        let payload = json!({
            "resource_id": resource.id,
            "resource_type": "link",
            "resource_name": resource.name,
            "resource_url": resource.url,
        });
        activity::log(ws, &locked, Some(user_id), "resource_added", Some(payload)).await?;
        Ok(resource)
    })
    .await
}

async fn add_file(ws: &CurrentWorkspace, project: &Project, form: FileForm) -> laravel::Result<()> {
    let display_name = file_display_name(&form)?;

    let user_id = ws.user_id();
    files::transaction(async |written| {
        let locked = lock_project(ws, project).await?;
        let resource = ws
            .create(NewResource {
                project_id: locked.id,
                kind: "file".to_owned(),
                name: display_name,
                url: None,
                created_by_user_id: user_id,
            })
            .await?;
        files::attach(ws, &resource, &form.file, written).await?;
        let payload = json!({
            "resource_id": resource.id,
            "resource_type": "file",
            "resource_name": resource.name,
        });
        activity::log(ws, &locked, Some(user_id), "resource_added", Some(payload))
            .await
            .map(|_| ())
    })
    .await
}

/// `DELETE /projects/{slug}/resources/{id}`: the resource must be this project's.
pub async fn destroy(ws: CurrentWorkspace, Params((slug, id)): Params<(String, String)>) -> laravel::Result<Redirect> {
    let id = route_id_or_404(&id)?;
    let project = project_by_slug(&ws, &slug).await?;
    remove(&ws, &project, id.unwrap_or(0)).await?;

    Ok(Redirect::back())
}

/// Removes the resource `id` of `project`, and its file: a `404` when it is not this project's.
pub(crate) async fn remove(ws: &CurrentWorkspace, project: &Project, id: u64) -> laravel::Result<()> {
    let user_id = ws.user_id();
    let removed = db::transaction(async |_| {
        let locked = lock_project(ws, project).await?;
        let Some(resource) = ws
            .query::<ProjectResource>()
            .filter(ProjectResource::project_id.eq(locked.id) & ProjectResource::id.eq(id))
            .first()
            .await?
        else {
            return Err(laravel::abort_with(404, laravel::lang::get!("Resource not found.")));
        };
        let media = files::delete_media_of(ws, &resource).await?;
        ws.force_delete(&resource).await?;
        let payload = json!({ "resource_type": resource.kind, "resource_name": resource.name });
        activity::log(ws, &locked, Some(user_id), "resource_removed", Some(payload)).await?;
        Ok(media)
    })
    .await?;
    files::remove_files(&removed).await;
    Ok(())
}
