//! Finding a project by the slug in a URL, the way PHP's `ProjectWriteController::resolveProject`
//! does: inside the workspace, and "Project not found." (404) for anything else, a project of
//! another workspace and a trashed one included.

use crate::core::workspace::CurrentWorkspace;
use crate::modules::projects::models::Project;

const NOT_FOUND: &str = "Project not found.";

/// A live project of the workspace.
pub async fn project_by_slug(ws: &CurrentWorkspace, slug: &str) -> laravel::Result<Project> {
    ws.query::<Project>()
        .filter(Project::slug.eq(slug))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, NOT_FOUND))
}

/// A project of the workspace, trashed or not (PHP's `resolveTrashedProject`: restore, force
/// delete and the trash page).
pub async fn trashed_or_live_project_by_slug(ws: &CurrentWorkspace, slug: &str) -> laravel::Result<Project> {
    // The caller names a project in the trash on purpose (restoring it, deleting it for good).
    ws.query_with_trashed::<Project>()
        .filter(Project::slug.eq(slug))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, NOT_FOUND))
}
