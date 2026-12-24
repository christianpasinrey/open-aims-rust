//! The fork's `ProjectsTrash`: the page's trash, in two steps.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_project;
use super::not_found_if_trashed;
use crate::mcp::validation::{Rules, confirmed, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::models::Issue;
use crate::modules::projects::lifecycle::trash_project;
use crate::modules::projects::models::ProjectMilestone;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Move a project to the trash together with all its issues and milestones (soft delete; `projects-restore` brings the exact same set back). Two steps on purpose: a call without `confirm: true` moves NOTHING and returns what would go (project, issue and milestone counts) — read it back to the user and ask. Then call again with the project slug and `confirm: true`. A project found only by loose name words is never trashed in that same call. Guests cannot do this.";

const RULES: Rules = &[("project", "required|string|max:255"), ("confirm", "sometimes|boolean")];

pub struct ProjectsTrash;

#[async_trait]
impl Tool for ProjectsTrash {
    fn name(&self) -> &'static str {
        "projects-trash"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project": { "description": "Project slug (exact) or name.", "type": "string" },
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
        ToolError::output(Box::pin(projects_trash(ctx, &arguments)).await)
    }
}

async fn projects_trash(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&ProjectsTrash, arguments)?;
    let named = named_project(&ws, &args.get("project").map(php_string).unwrap_or_default()).await?;
    let project = &named.project;
    let issues = ws
        .query::<Issue>()
        .filter(Issue::project_id.eq(project.id))
        .count()
        .await?;
    let milestones = ws
        .query::<ProjectMilestone>()
        .filter(ProjectMilestone::project_id.eq(project.id))
        .count()
        .await?;
    if named.by_words || !confirmed(&args) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been moved. The project :project would go to the trash (issues: :issues; milestones: :milestones). Confirm it with the user and repeat with project: “:slug” and confirm: true.",
            project = named.label(),
            issues = issues,
            milestones = milestones,
            slug = project.slug
        )));
    }

    not_found_if_trashed(trash_project(&ws, project).await, &project.slug)?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "The project :project is in the trash (issues: :issues; milestones: :milestones). projects-restore brings it back.",
            project = named.label(),
            issues = issues,
            milestones = milestones
        ),
        "project": { "slug": project.slug, "name": project.name, "trashed": true },
        "trashed_issues": issues,
        "trashed_milestones": milestones,
    }))
}
