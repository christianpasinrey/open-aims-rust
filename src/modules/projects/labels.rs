//! PHP's `ProjectWriteController::attachLabel` and `detachLabel`: the team labels a project carries.
//!
//! No granular permission, as in PHP (decision D21). A label of another workspace answers like an id
//! nobody knows (decision D22: PHP's `exists:labels,id` takes any label, which then reaches the 403
//! below); a label of this workspace outside the project's teams is PHP's 403 (decision D51). Both
//! rules are [`attach_label`]'s, checked under the project's lock. Each write and its activity run in
//! one transaction that locks the project first.

use laravel::db;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::deadlocks::{outermost, retrying_deadlocks};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::projects::activity;
use crate::modules::projects::lookup::{lock_project, project_by_slug};
use crate::modules::projects::models::{Project, ProjectLabel, ProjectTeam};
use crate::modules::teams::models::Label;

/// What [`attach_label`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelAttach {
    /// Attached now, `label_added` recorded.
    Attached,
    /// Already attached: nothing written.
    AlreadyAttached,
    /// No label of this workspace has that id (another workspace's label included, D22): nothing
    /// written. The web answers 422 "The selected label id is invalid.".
    UnknownLabel,
    /// A label of this workspace whose team is not one of the project's (D51): nothing written. The web
    /// answers 403 "Label does not belong to one of the project teams.".
    NotOnProjectTeams,
}

/// Attaches `label_id` to `project` and records `label_added` only when it was not attached yet. The
/// label must be this workspace's and belong to one of the project's teams: both are checked here,
/// after the project's lock, so a concurrent edit of the project's teams cannot slip between the check
/// and the attach, and every caller (the page, the tools) gets the same rule.
///
/// The OUTERMOST transaction, opened by the project lock. The links are read with
/// `Pivot::attach_locked`: a plain read under that lock (every writer of the project's links holds
/// it first), so no gap lock on `project_labels`. With `attach`'s `FOR UPDATE` read, a project with
/// no labels yet locked the gap after the last existing link, which every label-less project above
/// the highest labelled one shares, and first attaches on different projects deadlocked each other's
/// inserts (final review I2: 75 of 100 answered `500` with no retry; task 4.1, D73). The whole root
/// still runs again after a deadlock with a short random pause ([`retrying_deadlocks`]; each attempt
/// starts from the project lock and writes nothing outside the database), as a backstop.
pub async fn attach_label(ws: &CurrentWorkspace, project: &Project, label_id: u64) -> laravel::Result<LabelAttach> {
    let actor = ws.user_id();
    retrying_deadlocks(|| attach_once(ws, project, label_id, actor)).await
}

/// One attempt of [`attach_label`]: its own root transaction.
async fn attach_once(
    ws: &CurrentWorkspace,
    project: &Project,
    label_id: u64,
    actor: u64,
) -> laravel::Result<LabelAttach> {
    db::transaction(async |transaction| {
        outermost(transaction.level())?;
        let locked = lock_project(ws, project).await?;
        let Some(label) = ws.query::<Label>().filter(Label::id.eq(label_id)).first().await? else {
            return Ok(LabelAttach::UnknownLabel);
        };
        let on_a_project_team = ws
            .query::<ProjectTeam>()
            .filter(ProjectTeam::project_id.eq(locked.id) & ProjectTeam::team_id.eq(label.team_id))
            .exists()
            .await?;
        if !on_a_project_team {
            return Ok(LabelAttach::NotOnProjectTeams);
        }
        let attached = ws
            .pivot(ProjectLabel::project_id, locked.id, ProjectLabel::label_id)
            .attach_locked(&[label.id])
            .await?;
        if attached.is_empty() {
            return Ok(LabelAttach::AlreadyAttached);
        }
        activity::label_changed(ws, &locked, label.id, true, Some(actor)).await?;
        Ok(LabelAttach::Attached)
    })
    .await
}

/// Detaches `label_id` and records `label_removed` only when it was attached. Returns whether it was.
pub async fn detach_label(ws: &CurrentWorkspace, project: &Project, label_id: u64) -> laravel::Result<bool> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        let locked = lock_project(ws, project).await?;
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
    let outcome = match u64::try_from(form.label_id) {
        Ok(id) => attach_label(&ws, &project, id).await?,
        Err(_) => LabelAttach::UnknownLabel,
    };
    match outcome {
        LabelAttach::UnknownLabel => {
            return Err(InvalidInput::new()
                .with("label_id", "The selected label id is invalid.")
                .into());
        }
        LabelAttach::NotOnProjectTeams => {
            return Err(laravel::abort_with(
                403,
                "Label does not belong to one of the project teams.",
            ));
        }
        LabelAttach::Attached | LabelAttach::AlreadyAttached => {}
    }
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
