//! PHP's `ProjectWriteController::attachMember` and `detachMember`: who works on a project.
//!
//! No granular permission, as in PHP (decision D21). A user who is not a member of the workspace is
//! refused exactly like an id nobody has (422 "The selected user id is invalid."): PHP answers 403
//! "User is not a member of this workspace." for a user who exists, which tells any member which
//! user ids exist elsewhere in the instance (controller's ruling on D23, in the line of D22). Each
//! write and its activity run in one transaction that locks the project first, so two concurrent adds
//! of one user make one row and one activity.

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes};

use crate::core::workspace::CurrentWorkspace;
use crate::modules::projects::activity;
use crate::modules::projects::lookup::{lock_project, project_by_slug};
use crate::modules::projects::models::{Project, ProjectMember};
use crate::modules::workspaces::models::WorkspaceMember;

#[derive(Fill)]
#[fills(ProjectMember)]
struct NewMember {
    project_id: u64,
    user_id: u64,
    role: String,
}

/// Adds `user_id` (a member of the workspace) to `project` with `role`, unless they are on it already
/// (PHP's `firstOrCreate`: an existing member keeps their role), and records `member_added` only when
/// a row was made. Returns whether it was. Runs its own transaction, the outermost one.
pub async fn add_member(ws: &CurrentWorkspace, project: &Project, user_id: u64, role: &str) -> laravel::Result<bool> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        let locked = lock_project(ws, project).await?;
        let present = ws
            .query::<ProjectMember>()
            .filter(ProjectMember::project_id.eq(locked.id) & ProjectMember::user_id.eq(user_id))
            .exists()
            .await?;
        if present {
            return Ok(false);
        }
        ws.create(NewMember {
            project_id: locked.id,
            user_id,
            role: role.to_owned(),
        })
        .await?;
        activity::member_changed(ws, &locked, user_id, true, Some(actor)).await?;
        Ok(true)
    })
    .await
}

/// Takes `user_id` off `project` and records `member_removed` only when a row went. Returns whether
/// one did.
pub async fn remove_member(ws: &CurrentWorkspace, project: &Project, user_id: u64) -> laravel::Result<bool> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        let locked = lock_project(ws, project).await?;
        let removed = ws
            .pivot(ProjectMember::project_id, locked.id, ProjectMember::user_id)
            .detach(&[user_id])
            .await?;
        if removed.is_empty() {
            return Ok(false);
        }
        activity::member_changed(ws, &locked, user_id, false, Some(actor)).await?;
        Ok(true)
    })
    .await
}

#[laravel::input]
#[validate(authenticated)]
struct AddMember {
    #[validate(required)]
    user_id: i64,
    #[validate(required.message("The selected role is invalid."), one_of("lead", "contributor"))]
    role: Sometimes<String>,
}

/// `POST /projects/{slug}/members`: the project first (404 before any validation).
pub async fn store(ws: CurrentWorkspace, Params(slug): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let project = project_by_slug(&ws, &slug).await?;
    let form: AddMember = request.validate().await?;
    // PHP's `exists:users,id` and its 403 for a non-member, as one answer over the members of this
    // workspace: another workspace's user and a user nobody knows are refused alike.
    let member = match u64::try_from(form.user_id) {
        Ok(id) => {
            ws.query::<WorkspaceMember>()
                .filter(WorkspaceMember::user_id.eq(id))
                .first()
                .await?
        }
        Err(_) => None,
    };
    let Some(member) = member else {
        return Err(InvalidInput::new()
            .with("user_id", "The selected user id is invalid.")
            .into());
    };
    let role = match &form.role {
        Sometimes::Present(role) => role.as_str(),
        Sometimes::Missing => "contributor",
    };
    add_member(&ws, &project, member.user_id, role).await?;
    Ok(Redirect::back())
}

/// `DELETE /projects/{slug}/members/{userId}` (PHP: `whereNumber('userId')`).
pub async fn destroy(
    ws: CurrentWorkspace,
    Params((slug, user)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    if user.is_empty() || !user.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(laravel::abort(404));
    }
    let project = project_by_slug(&ws, &slug).await?;
    // A number too big for an id names nobody: nothing to remove.
    if let Ok(user_id) = user.parse::<u64>() {
        remove_member(&ws, &project, user_id).await?;
    }
    Ok(Redirect::back())
}
