//! PHP's `Issue::saving` hook (`Issue.php:72-87`): a milestone only exists inside its project.
//!
//! A hook cannot do this here: the model's hooks have no door, and a milestone must be read
//! through it. So every write path (`ws.create` and `ws.update` of an issue, from web and MCP)
//! passes the values it is about to write through [`effective`] first.

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::ProjectMilestone;

/// The `project_milestone_id` to write. `previous` is the stored row on an update and `None` on a
/// create; `project_id` and `milestone_id` are the values the row will hold.
///
/// PHP nulls the milestone when one is set, `project_id` or `project_milestone_id` changes, and the
/// milestone does not belong to the (new) project; a milestone of another workspace belongs to no
/// project of this one. An unchanged pair is left alone, even when stale.
pub async fn effective(
    ws: &CurrentWorkspace,
    previous: Option<&Issue>,
    project_id: Option<u64>,
    milestone_id: Option<u64>,
) -> laravel::Result<Option<u64>> {
    let Some(milestone) = milestone_id else {
        return Ok(None);
    };
    let unchanged =
        previous.is_some_and(|issue| issue.project_id == project_id && issue.project_milestone_id == milestone_id);
    if unchanged {
        return Ok(milestone_id);
    }
    let Some(project) = project_id else {
        return Ok(None);
    };
    let belongs = ws
        .query::<ProjectMilestone>()
        .filter(ProjectMilestone::id.eq(milestone) & ProjectMilestone::project_id.eq(project))
        .exists()
        .await?;

    Ok(belongs.then_some(milestone))
}
