//! PHP's `ProjectWriteController::destroy`, `restore` and `forceDestroy`: a project goes to the trash
//! with its issues and milestones at one instant, comes back with what that instant took, or is
//! deleted for good.
//!
//! No granular permission, as in PHP: any member of the workspace (a guest too) may call them
//! (decision D21). Every write runs in one transaction whose first statement locks the project's row
//! (the lock order of every project write). The cascades go through the door, so they only ever
//! reach rows of this workspace: PHP's restore runs its issue update without any scope and revives
//! another workspace's issue that carries the project's id (decision D24).

use laravel::db;
use laravel::prelude::*;
use laravel::time::{Timestamp, ToSpan};

use crate::core::workspace::CurrentWorkspace;
use crate::modules::github::models::{GithubLink, LINKABLE_PROJECT};
use crate::modules::graphs::lifecycle::{GraphOwners, delete_graphs_of};
use crate::modules::issues::models::Issue;
use crate::modules::media::files::{delete_media_of, remove_files};
use crate::modules::plans::models::{PROJECT_PLANABLE, Plan};
use crate::modules::projects::activity;
use crate::modules::projects::lookup::{lock_project, project_by_slug, trashed_or_live_project_by_slug};
use crate::modules::projects::models::{Project, ProjectMilestone, ProjectResource};

const NOT_FOUND: &str = "Project not found.";

/// Trashes `project` (live) with its live issues (archived ones too) and live milestones, every row
/// stamped with one instant, and records `trashed` at that instant.
pub async fn trash_project(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<()> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        let locked = lock_project(ws, project).await?;
        let now: Timestamp = laravel::now().into();
        // Children first: once the project is trashed the door no longer sees them.
        ws.trash_all::<Issue>(Issue::project_id.eq(locked.id), now).await?;
        ws.trash_all::<ProjectMilestone>(ProjectMilestone::project_id.eq(locked.id), now)
            .await?;
        activity::trashed(ws, &locked, Some(actor), now).await?;
        ws.trash_all::<Project>(Project::id.eq(locked.id), now).await?;
        Ok(())
    })
    .await
}

/// The project row with trashed ones included, locked: the first statement of the restore and of the
/// force delete. A project another request deleted for good in the meantime is not found.
async fn lock_with_trashed(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Project> {
    // Restore and force delete name a project in the trash on purpose.
    ws.query_with_trashed::<Project>()
        .filter(Project::id.eq(project.id))
        .lock_for_update()
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!(NOT_FOUND)))
}

/// Brings `project` back from the trash with the issues and milestones trashed within a second of it
/// (PHP's window: `deleted_at ± 1 s`, both ends included), and records `restored`. Rows trashed on
/// their own outside the window stay in the trash. A project that is not trashed (any more) is
/// returned as it is.
///
/// PHP never brings the milestones back (its query adds `SoftDeletes`' `deleted_at IS NULL` to the
/// window); the port restores them with the issues (deviation recorded in framework-notes).
pub async fn restore_project(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Project> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        let locked = lock_with_trashed(ws, project).await?;
        // Read before the restore clears it.
        let Some(deleted_at) = locked.deleted_at else {
            return Ok(locked);
        };
        let from = deleted_at - 1.second();
        let to = deleted_at + 1.second();
        // The project first: the door restores no child of a project that is still trashed.
        let restored = ws.restore(&locked).await?;
        ws.restore_all::<ProjectMilestone>(
            ProjectMilestone::project_id.eq(locked.id)
                & ProjectMilestone::deleted_at.ge(from)
                & ProjectMilestone::deleted_at.le(to),
        )
        .await?;
        ws.restore_all::<Issue>(
            Issue::project_id.eq(locked.id) & Issue::deleted_at.ge(from) & Issue::deleted_at.le(to),
        )
        .await?;
        activity::restored(ws, &restored, Some(actor)).await?;
        Ok(restored)
    })
    .await
}

/// Deletes a trashed `project` for good (decision D26: only from the trash). In one transaction, after
/// the project's lock: the media rows of its resources and its plans (decision D27: PHP leaves them,
/// and the files stay public), the graphs of the project and of its milestones with their references
/// and edges (decision D68: PHP leaves them; nodes and the graphs of its issues stay), then the
/// project, whose foreign keys take its milestones, members,
/// teams, labels, resources, activities and initiative links, and release its issues and their
/// milestones. The files are removed once that commits.
///
/// It must be the outermost transaction (an error otherwise): the files go after its commit, and a
/// rollback of an enclosing transaction would leave media rows whose files are gone. It runs under
/// `transaction_with_attempts(3, ..)`: the foreign-key walk reads the project's issues with a shared
/// lock and the delete then needs exclusive locks on them, so a concurrent write on one of those issues
/// can make MySQL cancel this transaction as a deadlock; an attempt reads everything again and only the
/// committed attempt's files are removed.
pub async fn force_delete_project(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<()> {
    let media = db::transaction_with_attempts(3, async |transaction| {
        if transaction.level() != 1 {
            return Err(laravel::Error::msg(
                "force_delete_project must be the outermost transaction: its files are removed after the commit",
            ));
        }
        let locked = lock_with_trashed(ws, project).await?;
        if locked.deleted_at.is_none() {
            return Err(laravel::abort_with(404, laravel::lang::get!(NOT_FOUND)));
        }
        // The project is in the trash, so its resources and plans are only reached with trashed
        // parents included.
        let resources = ws
            .query_with_trashed::<ProjectResource>()
            .filter(ProjectResource::project_id.eq(locked.id))
            .get()
            .await?;
        let mut media = Vec::new();
        for resource in &resources {
            media.extend(delete_media_of(ws, resource).await?);
        }
        let plans = ws
            .query_with_trashed::<Plan>()
            .filter(Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::planable_id.eq(locked.id))
            .get()
            .await?;
        for plan in &plans {
            ws.force_delete(plan).await?;
        }
        // Deviation D68: the graphs of the project and of its milestones go with them (their owner
        // is gone; nodes stay). PHP's `forceDelete` leaves them with a dangling owner, still on the
        // map. The project's issues are released, not deleted, so their graphs stay.
        delete_graphs_of(ws, GraphOwners::Project(locked.id)).await?;
        delete_graphs_of(ws, GraphOwners::MilestonesOfProject(locked.id)).await?;
        // Its GitHub links go with it too (PHP leaves them naming a project that is gone). A link
        // the door cannot judge stays, and then the delete below is refused whole.
        let links = ws
            .query_with_trashed::<GithubLink>()
            .filter(GithubLink::linkable_type.eq(LINKABLE_PROJECT) & GithubLink::linkable_id.eq(locked.id))
            .get()
            .await?;
        for link in &links {
            ws.force_delete(link).await?;
        }
        ws.force_delete(&locked).await?;
        Ok(media)
    })
    .await?;
    remove_files(&media).await;
    Ok(())
}

/// `DELETE /projects/{slug}`.
pub async fn destroy(ws: CurrentWorkspace, Params(slug): Params<String>) -> laravel::Result<Redirect> {
    ws.require_editor("Los invitados no pueden mover proyectos a la papelera.")?;
    let project = project_by_slug(&ws, &slug).await?;
    trash_project(&ws, &project).await?;
    Ok(Redirect::to("/projects"))
}

/// `POST /projects/{slug}/restore`: a project that is not in the trash just goes to its page.
pub async fn restore(ws: CurrentWorkspace, Params(slug): Params<String>) -> laravel::Result<Redirect> {
    ws.require_editor("Los invitados no pueden restaurar proyectos.")?;
    let project = trashed_or_live_project_by_slug(&ws, &slug).await?;
    if project.deleted_at.is_some() {
        restore_project(&ws, &project).await?;
    }
    Ok(Redirect::to(format!("/projects/{slug}")))
}

/// `DELETE /projects/{slug}/force`: back to the trash page (Phase 6, decision D28).
pub async fn force_destroy(ws: CurrentWorkspace, Params(slug): Params<String>) -> laravel::Result<Redirect> {
    ws.require_admin("Solo los administradores pueden eliminar un proyecto para siempre.")?;
    let project = trashed_or_live_project_by_slug(&ws, &slug).await?;
    if project.deleted_at.is_none() {
        return Err(laravel::abort_with(404, laravel::lang::get!(NOT_FOUND)));
    }
    force_delete_project(&ws, &project).await?;
    Ok(Redirect::to("/trash"))
}
