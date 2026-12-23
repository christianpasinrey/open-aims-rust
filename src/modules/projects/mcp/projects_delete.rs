//! The fork's `ProjectsDelete`: the page's delete for good, only from the trash, in two steps.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::{named_project, named_trashed_project};
use super::not_found_if_trashed;
use crate::mcp::validation::{Rules, confirmed, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::models::Issue;
use crate::modules::projects::lifecycle::force_delete_project;
use crate::modules::projects::models::{ProjectMilestone, ProjectResource};
use crate::modules::workspaces::mcp::resolve::require_admin;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Delete a project FOREVER. Only projects already in the trash qualify (use `projects-trash` first). Irreversible: its milestones, resources, members and activity are erased; its issues stay in the trash without a project. Workspace admins only. Two steps: a call without `confirm: true` deletes NOTHING and returns exactly what would be erased — read it back to the user and ask; then call again with the project slug and `confirm: true`.";

const RULES: Rules = &[("project", "required|string|max:255"), ("confirm", "sometimes|boolean")];

pub struct ProjectsDelete;

#[async_trait]
impl Tool for ProjectsDelete {
    fn name(&self) -> &'static str {
        "projects-delete"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project": { "description": "Slug (exact) or name of the project in the trash.", "type": "string" },
        "confirm": { "description": "true only after the user confirmed what a first call without it read back.", "type": "boolean" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["project"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(projects_delete(ctx, &arguments)).await)
    }
}

async fn projects_delete(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let args = validate(&ProjectsDelete, arguments)?;
    let reference = args.get("project").map(php_string).unwrap_or_default();
    let named = match named_trashed_project(&ws, &reference).await {
        Ok(named) => named,
        Err(ToolError::Message(message)) => {
            return Err(match named_project(&ws, &reference).await {
                Ok(live) => ToolError::message(laravel::lang::get!(
                    "“:project” is not in the trash. Move it there first with projects-trash: only what is in the trash is deleted forever.",
                    project = live.project.name
                )),
                Err(ToolError::Message(_)) => ToolError::Message(message),
                Err(failure) => failure,
            });
        }
        Err(failure) => return Err(failure),
    };
    let project = &named.project;
    // Everything of a trashed project is only reached with the trash included.
    let milestones = ws
        .query_with_trashed::<ProjectMilestone>()
        .filter(ProjectMilestone::project_id.eq(project.id))
        .count()
        .await?;
    let resources = ws
        .query_with_trashed::<ProjectResource>()
        .filter(ProjectResource::project_id.eq(project.id))
        .count()
        .await?;
    let issues = ws
        .query_with_trashed::<Issue>()
        .filter(Issue::project_id.eq(project.id))
        .count()
        .await?;
    if named.by_words || !confirmed(&args) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been deleted. The project :project would be deleted FOREVER, with its milestones (:milestones) and resources (:resources); its issues (:issues) would stay in the trash without a project. It cannot be undone. Confirm it with the user and repeat with project: “:slug” and confirm: true.",
            project = named.label(),
            milestones = milestones,
            resources = resources,
            issues = issues,
            slug = project.slug
        )));
    }

    not_found_if_trashed(force_delete_project(&ws, project).await, &project.slug)?;
    Ok(json!({
        "summary": laravel::lang::get!("Project :project deleted forever.", project = named.label()),
        "project": { "slug": project.slug, "name": project.name, "deleted": true },
        "erased_milestones": milestones,
        "erased_resources": resources,
        "orphaned_issues": issues,
    }))
}
