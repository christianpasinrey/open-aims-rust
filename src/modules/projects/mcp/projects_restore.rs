//! The fork's `ProjectsRestore`: the page's restore.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_trashed_project;
use super::{not_found_if_trashed, project_url};
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::projects::lifecycle::restore_project;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Bring a trashed project back from the trash, with the issues and milestones that were trashed together with it. `project` is its slug or name; only projects in the trash are searched. Guests cannot do this.";

const RULES: Rules = &[("project", "required|string|max:255")];

pub struct ProjectsRestore;

#[async_trait]
impl Tool for ProjectsRestore {
    fn name(&self) -> &'static str {
        "projects-restore"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project": { "description": "Slug or name of the project in the trash.", "type": "string" },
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
        ToolError::output(Box::pin(projects_restore(ctx, &arguments)).await)
    }
}

async fn projects_restore(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&ProjectsRestore, arguments)?;
    let project = named_trashed_project(&ws, &args.get("project").map(php_string).unwrap_or_default())
        .await?
        .project;
    let project = not_found_if_trashed(restore_project(&ws, &project).await, &project.slug)?;
    Ok(json!({
        "summary": laravel::lang::get!("Project “:project” restored from the trash.", project = project.name),
        "project": { "slug": project.slug, "name": project.name, "url": project_url(&project.slug) },
    }))
}
