//! Which graphs a map shows (PHP: `GraphScope`): the whole workspace, or what a project or a
//! milestone contributed, their issues included. The answer is a condition on [`Graph`] built from
//! subqueries through the door, never a list of ids read first (PHP plucks every id).

use laravel::db::Condition;

use super::models::{Graph, OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::{Project, ProjectMilestone};

/// PHP's `GraphScopeNotFound`, with its texts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScopeError {
    #[error("Project '{0}' not found.")]
    ProjectNotFound(String),
    #[error("Milestone {0} not found.")]
    MilestoneNotFound(u64),
}

/// PHP's `GraphScope::graphIds` as a condition on `Graph` (to be used through `ws.query::<Graph>()`,
/// which adds the workspace).
///
/// - `project_slug` (ignored when `None` or empty, as PHP): a live project of the workspace, or
///   [`ScopeError::ProjectNotFound`]; graphs of the project, of its live milestones and of all its
///   issues.
/// - `milestone`: a milestone the door shows, or [`ScopeError::MilestoneNotFound`] (D66, deviation:
///   PHP finds a milestone of a trashed project); graphs of the milestone and of its issues.
/// - Both: the intersection. Neither: every graph of the workspace.
///
/// Issues are read with `query_with_trashed` (D65): PHP's `GraphScope` reads issues without
/// scopes, so a trashed issue's graphs stay in its project's or milestone's map and lists.
pub async fn graph_scope(
    ws: &CurrentWorkspace,
    project_slug: Option<&str>,
    milestone: Option<u64>,
) -> laravel::Result<Result<Condition, ScopeError>> {
    let mut scope = laravel::db::all(Vec::<Condition>::new());
    if let Some(slug) = project_slug.filter(|slug| !slug.is_empty()) {
        let Some(project) = ws.query::<Project>().filter(Project::slug.eq(slug)).first().await? else {
            return Ok(Err(ScopeError::ProjectNotFound(slug.to_owned())));
        };
        let milestones = ws
            .query::<ProjectMilestone>()
            .filter(ProjectMilestone::project_id.eq(project.id))
            .select_column(ProjectMilestone::id);
        // D65: trashed issues included (PHP reads them without scopes).
        let issues = ws
            .query_with_trashed::<Issue>()
            .filter(Issue::project_id.eq(project.id))
            .select_column(Issue::id);
        scope &= (Graph::owner_type.eq(OWNER_PROJECT) & Graph::owner_id.eq(project.id))
            | (Graph::owner_type.eq(OWNER_MILESTONE) & Graph::owner_id.is_in(milestones))
            | (Graph::owner_type.eq(OWNER_ISSUE) & Graph::owner_id.is_in(issues));
    }
    if let Some(id) = milestone {
        // D66: through the door, so a milestone of a trashed project is not found.
        let Some(milestone) = ws
            .query::<ProjectMilestone>()
            .filter(ProjectMilestone::id.eq(id))
            .first()
            .await?
        else {
            return Ok(Err(ScopeError::MilestoneNotFound(id)));
        };
        // D65: trashed issues included (PHP reads them without scopes).
        let issues = ws
            .query_with_trashed::<Issue>()
            .filter(Issue::project_milestone_id.eq(milestone.id))
            .select_column(Issue::id);
        scope &= (Graph::owner_type.eq(OWNER_MILESTONE) & Graph::owner_id.eq(milestone.id))
            | (Graph::owner_type.eq(OWNER_ISSUE) & Graph::owner_id.is_in(issues));
    }
    Ok(Ok(scope))
}
