//! The project tools of the AIMS MCP server (PHP: `App\Modules\Projects\Mcp\Tools\Projects*`, and the fork's).
//!
//! The writes call the same functions as the web routes (`create_project`, `save_project_edit`,
//! `add_milestone`), with the parameters that express where PHP's tool differs from PHP's page
//! (`SlugStyle::Mcp`, `CompletionRule::Mcp`, `MilestoneOrder::Zero`).

mod backlog_reorder;
mod milestones_update;
pub(crate) mod named;
mod projects_add_milestone;
mod projects_create;
mod projects_delete;
mod projects_get;
mod projects_labels;
mod projects_list;
mod projects_members;
mod projects_resources;
mod projects_restore;
mod projects_trash;
mod projects_update;

pub(crate) use projects_list::teams_by_project;

use laravel::time::civil::Date;
use serde_json::Value;

use crate::mcp::validation::{Validated, php_bool, php_string, php_trim};
use crate::mcp::{Tool, ToolError};
use crate::modules::plans::attach::PlanDraft;

/// The project tools, in PHP's listing order.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(projects_list::ProjectsList),
        Box::new(projects_get::ProjectsGet),
        Box::new(projects_create::ProjectsCreate),
        Box::new(projects_update::ProjectsUpdate),
        Box::new(projects_add_milestone::ProjectsAddMilestone),
        Box::new(milestones_update::MilestonesUpdate),
        Box::new(backlog_reorder::BacklogReorder),
        Box::new(projects_labels::ProjectsLabels),
        Box::new(projects_members::ProjectsMembers),
        Box::new(projects_resources::ProjectsResources),
        Box::new(projects_trash::ProjectsTrash),
        Box::new(projects_restore::ProjectsRestore),
        Box::new(projects_delete::ProjectsDelete),
    ]
}

/// The plan arguments `projects-create` and `projects-update` share (PHP's `AttachesPlan` callers).
struct PlanArgs {
    skip_plan: bool,
    content: Option<String>,
    format: String,
    libs: Vec<String>,
}

impl PlanArgs {
    fn read(args: &Validated<'_>) -> Self {
        let mut libs: Vec<String> = Vec::new();
        for lib in args.items("plan_libs").into_iter().map(php_string) {
            if !libs.contains(&lib) {
                libs.push(lib);
            }
        }
        Self {
            skip_plan: args.get("skip_plan").is_some_and(php_bool),
            content: args.get("plan_content").and_then(Value::as_str).map(str::to_owned),
            format: args.get("plan_format").map_or_else(|| "md".to_owned(), php_string),
            libs,
        }
    }

    /// PHP: "Plan is required" unless `skip_plan`, when there is no content.
    fn require(&self) -> Result<(), ToolError> {
        if !self.skip_plan && self.content.as_deref().is_none_or(str::is_empty) {
            return Err(ToolError::message(
                "Plan is required. Pass plan_content (markdown or HTML) or skip_plan=true.",
            ));
        }
        Ok(())
    }

    /// The plan to store: only a non-empty content is stored, whatever `skip_plan` says.
    fn draft(&self, user_id: u64) -> Option<PlanDraft> {
        self.content
            .as_deref()
            .filter(|content| !content.is_empty())
            .map(|content| PlanDraft {
                content: content.to_owned(),
                format: self.format.clone(),
                libs: self.libs.clone(),
                created_by_user_id: Some(user_id),
            })
    }
}

/// A string argument the tool writes to a `date` column: PHP's strict MySQL refuses `''`, a failure
/// (`-32603`). `Ok(None)` for a null or missing date.
pub(crate) fn date_argument(value: Option<&Value>) -> Result<Option<Date>, ToolError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if php_trim(text).is_empty() => Err(ToolError::failed("blank date")),
        Some(Value::String(text)) => Ok(text.get(..10).and_then(|day| day.parse::<Date>().ok())),
        Some(_) => Ok(None),
    }
}

fn project_url(slug: &str) -> String {
    format!("/projects/{slug}")
}

/// A project trashed between the tool's lookup and its lock (`lock_project` answers 404): the same
/// "not found" as an unknown slug, where the generic failure would hide what happened.
fn not_found_if_trashed<T>(result: laravel::Result<T>, slug: &str) -> Result<T, ToolError> {
    result.map_err(|error| {
        if error.status() == 404 {
            ToolError::message(format!("Project '{slug}' not found."))
        } else {
            error.into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::not_found_if_trashed;
    use crate::mcp::ToolError;

    #[test]
    fn a_project_trashed_meanwhile_is_not_found_and_any_other_failure_stays_a_failure() {
        let trashed = laravel::abort_with(404, "Project not found.");
        match not_found_if_trashed::<()>(Err(trashed), "gone") {
            Err(ToolError::Message(message)) => assert_eq!(message, "Project 'gone' not found."),
            other => panic!("{other:?}"),
        }
        let broken = laravel::Error::msg("database down");
        assert!(matches!(
            not_found_if_trashed::<()>(Err(broken), "gone"),
            Err(ToolError::Failed(_))
        ));
        assert_eq!(not_found_if_trashed(Ok(3), "gone").unwrap(), 3);
    }
}
