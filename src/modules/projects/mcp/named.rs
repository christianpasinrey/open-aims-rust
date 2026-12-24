//! The project a call names: its slug, its name or the words of its name.

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::names::{Found, find, listed};
use crate::modules::projects::models::Project;

pub(crate) struct NamedProject {
    pub project: Project,
    /// Only by the words of its name: a tool that destroys asks again.
    pub by_words: bool,
}

impl NamedProject {
    pub fn label(&self) -> String {
        format!("«{}» ({})", self.project.name, self.project.slug)
    }
}

pub(crate) async fn live_projects(ws: &CurrentWorkspace) -> laravel::Result<Vec<Project>> {
    ws.query::<Project>()
        .order_by(Project::name)
        .order_by(Project::id)
        .get()
        .await
}

pub(crate) async fn named_project(ws: &CurrentWorkspace, reference: &str) -> Result<NamedProject, ToolError> {
    project_among(&live_projects(ws).await?, reference)
}

/// A project in the trash, to restore it or to delete it for good.
pub(crate) async fn named_trashed_project(ws: &CurrentWorkspace, reference: &str) -> Result<NamedProject, ToolError> {
    // The caller names a project in the trash on purpose.
    let trashed = ws
        .query_with_trashed::<Project>()
        .filter(Project::deleted_at.is_not_null())
        .order_by(Project::name)
        .order_by(Project::id)
        .get()
        .await?;
    choose(&trashed, reference, || {
        laravel::lang::get!("No project in the trash matches “:text”.", text = reference)
    })
}

pub(crate) fn project_among(projects: &[Project], reference: &str) -> Result<NamedProject, ToolError> {
    choose(projects, reference, || {
        laravel::lang::get!(
            "No project matches “:text”. Use projects-list to see their names.",
            text = reference
        )
    })
}

fn choose(projects: &[Project], reference: &str, none: impl FnOnce() -> String) -> Result<NamedProject, ToolError> {
    let named = |project: &Project, by_words| NamedProject {
        project: project.clone(),
        by_words,
    };
    match find(projects, reference, |project| &project.name, |project| &project.slug) {
        Found::One(project) => Ok(named(project, false)),
        Found::ByWords(project) => Ok(named(project, true)),
        Found::Several(several) => Err(ToolError::message(laravel::lang::get!(
            "Several projects match “:text”: :candidates. Which one? Repeat with its slug.",
            text = reference,
            candidates = listed(
                several
                    .iter()
                    .map(|project| format!("{} ({})", project.name, project.slug))
            )
        ))),
        Found::Nothing => Err(ToolError::message(none())),
    }
}
