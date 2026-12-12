//! PHP's `ProjectWriteController::attachLabel` and `detachLabel`: the team labels a project carries.
//!
//! No granular permission, as in PHP (decision D21). A label of another workspace answers like an id
//! nobody knows (decision D22: PHP's `exists:labels,id` takes any label, which then reaches the 403
//! below); a label of this workspace outside the project's teams is PHP's 403 (decision D51). Each
//! write and its activity run in one transaction that locks the project first.

use laravel::db;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::projects::activity;
use crate::modules::projects::lookup::project_by_slug;
use crate::modules::projects::models::{Project, ProjectLabel, ProjectTeam};
use crate::modules::teams::models::Label;

/// Attaches `label_id` (a label of this workspace, on one of the project's teams: the caller checked)
/// and records `label_added` only when it was not attached yet. Returns whether it was attached now.
pub async fn attach_label(ws: &CurrentWorkspace, project: &Project, label_id: u64) -> laravel::Result<bool> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        let locked = ws.lock(project).await?;
        let attached = ws
            .pivot(ProjectLabel::project_id, locked.id, ProjectLabel::label_id)
            .attach(&[label_id])
            .await?;
        if attached.is_empty() {
            return Ok(false);
        }
        activity::label_changed(ws, &locked, label_id, true, Some(actor)).await?;
        Ok(true)
    })
    .await
}

/// Detaches `label_id` and records `label_removed` only when it was attached. Returns whether it was.
pub async fn detach_label(ws: &CurrentWorkspace, project: &Project, label_id: u64) -> laravel::Result<bool> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        let locked = ws.lock(project).await?;
        let detached = ws
            .pivot(ProjectLabel::project_id, locked.id, ProjectLabel::label_id)
            .detach(&[label_id])
            .await?;
        if detached.is_empty() {
            return Ok(false);
        }
        activity::label_changed(ws, &locked, label_id, false, Some(actor)).await?;
        Ok(true)
    })
    .await
}

#[laravel::input]
#[validate(authenticated)]
struct AttachLabel {
    #[validate(required)]
    label_id: i64,
}

/// `POST /projects/{slug}/labels`: the project first (404 before any validation).
pub async fn store(ws: CurrentWorkspace, Params(slug): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let project = project_by_slug(&ws, &slug).await?;
    let form: AttachLabel = request.validate().await?;
    let label = match u64::try_from(form.label_id) {
        Ok(id) => ws.query::<Label>().filter(Label::id.eq(id)).first().await?,
        Err(_) => None,
    };
    let Some(label) = label else {
        return Err(InvalidInput::new()
            .with("label_id", "The selected label id is invalid.")
            .into());
    };
    let on_a_project_team = ws
        .query::<ProjectTeam>()
        .filter(ProjectTeam::project_id.eq(project.id) & ProjectTeam::team_id.eq(label.team_id))
        .exists()
        .await?;
    if !on_a_project_team {
        return Err(laravel::abort_with(
            403,
            "Label does not belong to one of the project teams.",
        ));
    }
    attach_label(&ws, &project, label.id).await?;
    Ok(Redirect::back())
}

/// `DELETE /projects/{slug}/labels/{labelId}` (PHP: `whereNumber('labelId')`).
pub async fn destroy(
    ws: CurrentWorkspace,
    Params((slug, label)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    if label.is_empty() || !label.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(laravel::abort(404));
    }
    let project = project_by_slug(&ws, &slug).await?;
    if let Ok(label_id) = label.parse::<u64>() {
        detach_label(&ws, &project, label_id).await?;
    }
    Ok(Redirect::back())
}
