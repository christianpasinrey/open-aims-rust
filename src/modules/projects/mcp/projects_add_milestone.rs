//! PHP: `App\Modules\Projects\Mcp\Tools\ProjectsAddMilestone`. The milestone and its activity are
//! one transaction (decision D32), written by [`add_milestone`] like the web's route.

use async_trait::async_trait;
use laravel::db;
use serde_json::{Value, json};

use super::date_argument;
use crate::mcp::validation::{Rules, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::projects::lookup::lock_project;
use crate::modules::projects::milestones::{MilestoneOrder, NewMilestoneInput, add_milestone};
use crate::modules::projects::models::Project;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Add a milestone to a project. Milestones are the dated checkpoints inside a project; \
     `projects-get` returns them with their dates alongside the issue breakdown.";

const RULES: Rules = &[
    ("project_slug", "required|string|max:200"),
    ("name", "required|string|max:200"),
    ("description", "nullable|string"),
    ("target_date", "nullable|date"),
    ("sort_order", "nullable|integer|min:0"),
];

pub struct ProjectsAddMilestone;

#[async_trait]
impl Tool for ProjectsAddMilestone {
    fn name(&self) -> &'static str {
        "projects-add-milestone"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project_slug": { "type": "string" },
                "name": { "type": "string" },
                "description": { "type": "string" },
                "target_date": { "description": "YYYY-MM-DD.", "type": "string" },
                "sort_order": { "type": "integer" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["project_slug", "name"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(projects_add_milestone(ctx, &arguments)).await)
    }
}

async fn projects_add_milestone(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ProjectsAddMilestone, arguments)?;
    let slug = args.get("project_slug").map(php_string).unwrap_or_default();

    let Some(project) = ws.query::<Project>().filter(Project::slug.eq(&slug)).first().await? else {
        return Err(ToolError::message(format!("Project '{slug}' not found.")));
    };

    let target_date = date_argument(args.present("target_date"))?;
    // PHP's insert of a number past the `int unsigned` column is a failure (`-32603`); here the
    // validation message `max` would give, as the web does (decision D38).
    let sort_order = match args.get("sort_order").map(php_int) {
        None => None,
        Some(order) => Some(
            u32::try_from(order)
                .map_err(|_| ToolError::message("The sort order field must not be greater than 4294967295."))?,
        ),
    };
    let input = NewMilestoneInput {
        name: args.get("name").map(php_string).unwrap_or_default(),
        description: args.get("description").map(php_string),
        target_date,
        sort_order,
    };

    let added = Box::pin(db::transaction(async |_| {
        // The first statement: the project, locked, or "not found" if it was trashed meanwhile.
        lock_project(&ws, &project).await?;
        add_milestone(&ws, &project, input.clone(), MilestoneOrder::Zero).await
    }))
    .await;
    let milestone = super::not_found_if_trashed(added, &slug)?;

    Ok(json!({
        "milestone_id": milestone.id,
        "project_slug": project.slug,
        "name": milestone.name,
    }))
}
