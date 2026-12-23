//! PHP's `ProjectWriteController::storeMilestone` and `updateMilestone`, and the function the
//! `projects-add-milestone` tool shares with the web: a milestone is added by [`add_milestone`], so
//! the two paths leave the same row and the same `milestone_added` activity.
//!
//! No granular permission, as in PHP: any member of the workspace (a guest too) may write. Each
//! write and its activity run in one transaction (decision D32; PHP's `storeMilestone` has none).

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::{Field, InvalidInput, RuleError, Sometimes, ValidationRule};

use crate::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use crate::http::route_id::route_id_or_404;
use crate::modules::projects::activity;
use crate::modules::projects::lookup::{lock_project, project_by_slug};
use crate::modules::projects::models::{Project, ProjectMilestone};

const MILESTONE_NOT_FOUND: &str = "Milestone not found.";

/// Where a milestone without a `sort_order` goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MilestoneOrder {
    /// The web: after the project's last live milestone (`max + 1`; PHP reads the maximum without a
    /// lock and no unique index stops two writers from taking the same number).
    Next,
    /// `projects-add-milestone`: `0`.
    Zero,
}

#[derive(Clone, Debug)]
pub struct NewMilestoneInput {
    pub name: String,
    pub description: Option<String>,
    pub target_date: Option<Date>,
    pub sort_order: Option<u32>,
}

#[derive(Fill)]
#[fills(ProjectMilestone)]
struct NewMilestone {
    project_id: u64,
    name: String,
    description: Option<String>,
    target_date: Option<Date>,
    sort_order: u32,
}

/// Adds a milestone to `project` and records `milestone_added`, inside the caller's transaction.
pub async fn add_milestone(
    ws: &CurrentWorkspace,
    project: &Project,
    input: NewMilestoneInput,
    order: MilestoneOrder,
) -> laravel::Result<ProjectMilestone> {
    // The project's row lock comes first, as in `save_project_edit` and `save_milestone_edit`, so
    // every write under a project takes project -> children (the trash of task 3.3 does too). It
    // also makes `max + 1` race free, which PHP's unlocked read is not. The caller's transaction
    // must be the outermost one and this its first statement. A project trashed meanwhile is
    // `404 Project not found.` (the tool: "Project '..' not found.").
    lock_project(ws, project).await?;
    let sort_order = match (input.sort_order, order) {
        (Some(sort_order), _) => sort_order,
        (None, MilestoneOrder::Zero) => 0,
        (None, MilestoneOrder::Next) => {
            let last: Option<u32> = ws
                .query::<ProjectMilestone>()
                .filter(ProjectMilestone::project_id.eq(project.id))
                .max(ProjectMilestone::sort_order)
                .await?;
            // PHP's insert of 4294967296 is a MySQL out-of-range error (a 500); here a 422 (D38).
            last.unwrap_or(0).checked_add(1).ok_or_else(sort_order_too_big)?
        }
    };
    let milestone = ws
        .create(NewMilestone {
            project_id: project.id,
            name: input.name,
            description: input.description,
            target_date: input.target_date,
            sort_order,
        })
        .await?;
    activity::milestone_added(ws, project, &milestone, Some(ws.user_id())).await?;
    Ok(milestone)
}

/// Decision D38: a `sort_order` the `int unsigned` column cannot hold is a 422 with Laravel's `max`
/// message, where PHP lets it reach MySQL (a 500).
fn sort_order_too_big() -> laravel::Error {
    InvalidInput::new()
        .with(
            "sort_order",
            laravel::lang::get!("The sort order field must not be greater than 4294967295."),
        )
        .into()
}

#[laravel::input]
#[validate(authenticated)]
struct StoreMilestone {
    #[validate(required, max_length(200), invalid = "The name field must be a string.")]
    name: String,
    #[validate(invalid = "The description field must be a string.")]
    description: Option<String>,
    target_date: Option<Date>,
    #[validate(min_value(0), max_value(4294967295))]
    sort_order: Option<i64>,
}

/// `POST /projects/{slug}/milestones`.
pub async fn store(ws: CurrentWorkspace, Params(slug): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let project = project_by_slug(&ws, &slug).await?;
    let form: StoreMilestone = request.validate().await?;
    let input = NewMilestoneInput {
        name: form.name,
        description: form.description,
        target_date: form.target_date,
        sort_order: form
            .sort_order
            .map(|order| u32::try_from(order).map_err(|_| sort_order_too_big()))
            .transpose()?,
    };
    db::transaction(async |_| add_milestone(&ws, &project, input.clone(), MilestoneOrder::Next).await).await?;
    Ok(Redirect::back())
}

const COMPLETED: &str = "The completed field must be true or false.";

/// Laravel's `boolean` rule: `true`, `false`, `1`, `0`, `"1"` or `"0"`. The framework's own `bool`
/// also takes `"yes"`, `"on"` and `"true"`, which PHP refuses.
struct PhpBoolean;

impl ValidationRule for PhpBoolean {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let accepted = field.value.is_some_and(|value| {
            value.is_bool()
                || value
                    .as_number()
                    .is_some_and(|number| matches!(number.as_i64(), Some(0 | 1)))
                || matches!(value.as_str(), Some("0" | "1"))
        });
        if accepted { Ok(()) } else { Err(field.reject(COMPLETED)) }
    }
}

#[laravel::input]
#[validate(authenticated)]
struct EditMilestone {
    #[validate(required, max_length(200), invalid = "The name field must be a string.")]
    name: Sometimes<String>,
    #[validate(invalid = "The description field must be a string.")]
    description: Sometimes<Option<String>>,
    target_date: Sometimes<Option<Date>>,
    #[validate(required.message("The completed field must be true or false."), PhpBoolean, invalid = "The completed field must be true or false.")]
    completed: Sometimes<bool>,
}

/// What `PATCH /projects/{slug}/milestones/{milestone}` may set: the three fields and `completed`
/// (true stamps `completed_at`, keeping an earlier stamp; false clears it).
#[derive(Clone, Default)]
pub struct MilestoneEdit {
    pub name: Sometimes<String>,
    pub description: Sometimes<Option<String>>,
    pub target_date: Sometimes<Option<Date>>,
    pub completed: Sometimes<bool>,
}

#[derive(Fill)]
#[fills(ProjectMilestone)]
struct MilestoneChanges {
    name: Sometimes<String>,
    description: Sometimes<Option<String>>,
    target_date: Sometimes<Option<Date>>,
    completed_at: Sometimes<Option<Timestamp>>,
}

/// `PATCH /projects/{slug}/milestones/{milestone}`: the milestone must be this project's.
pub async fn update(
    ws: CurrentWorkspace,
    Params((slug, milestone)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Redirect> {
    // PHP's route is `whereNumber('milestone')`: anything else is not a route at all.
    let milestone = route_id_or_404(&milestone)?;
    let project = project_by_slug(&ws, &slug).await?;
    let found = match milestone {
        Some(id) => {
            ws.query::<ProjectMilestone>()
                .filter(ProjectMilestone::project_id.eq(project.id) & ProjectMilestone::id.eq(id))
                .first()
                .await?
        }
        None => None,
    };
    let Some(found) = found else {
        return Err(laravel::abort_with(404, laravel::lang::get!(MILESTONE_NOT_FOUND)));
    };
    let form: EditMilestone = request.validate().await?;
    let edit = MilestoneEdit {
        name: form.name,
        description: form.description,
        target_date: form.target_date,
        completed: form.completed,
    };
    save_milestone_edit(&ws, &project, &found, edit).await?;
    Ok(Redirect::back())
}

/// The write of a milestone edit and its history in one transaction. The row is locked first, so
/// "what changed" and "was it completed" are judged on the row as stored now.
pub async fn save_milestone_edit(
    ws: &CurrentWorkspace,
    project: &Project,
    milestone: &ProjectMilestone,
    edit: MilestoneEdit,
) -> laravel::Result<ProjectMilestone> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        // Project first, then its milestone: the order of `save_project_edit` and of the trash. A
        // project trashed meanwhile is `404 Project not found.`.
        lock_project(ws, project).await?;
        // The handler read the milestone through this door: refused now, it was trashed or deleted on
        // its own since (its project is live, checked just above). The route's `404 Milestone not
        // found.`, as task 3.12's `gone_since_read` for issues; the door's `403` otherwise.
        let before = ws
            .lock(milestone)
            .await
            .map_err(|error| match error.downcast_ref::<WorkspaceViolation>() {
                Some(WorkspaceViolation::OutsideWorkspace) => {
                    laravel::abort_with(404, laravel::lang::get!(MILESTONE_NOT_FOUND))
                }
                _ => error,
            })?;
        let edit = edit.clone();

        // PHP's `getDirty()` lists the columns in the table's order, `completed_at` apart.
        let mut fields: Vec<&str> = Vec::new();
        if matches!(&edit.name, Sometimes::Present(name) if *name != before.name) {
            fields.push("name");
        }
        if matches!(&edit.description, Sometimes::Present(text) if *text != before.description) {
            fields.push("description");
        }
        if matches!(&edit.target_date, Sometimes::Present(day) if *day != before.target_date) {
            fields.push("target_date");
        }
        let completed_at = match edit.completed {
            Sometimes::Present(true) => Sometimes::Present(before.completed_at.or_else(|| Some(laravel::now().into()))),
            Sometimes::Present(false) => Sometimes::Present(None),
            Sometimes::Missing => Sometimes::Missing,
        };

        let updated = ws
            .update(
                &before,
                MilestoneChanges {
                    name: edit.name,
                    description: edit.description,
                    target_date: edit.target_date,
                    completed_at,
                },
            )
            .await?;
        activity::milestone_updated(
            ws,
            project,
            &updated,
            &fields,
            before.completed_at.is_some(),
            Some(actor),
        )
        .await?;
        Ok(updated)
    })
    .await
}
