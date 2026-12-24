//! The fork's `MilestonesUpdate`: the page's edit of a milestone, with its history.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_project;
use super::not_found_if_trashed;
use crate::mcp::names::{Found, find, listed};
use crate::mcp::validation::{Rules, date_of, php_bool, php_string, php_trim, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::projects::milestones::{MilestoneEdit, save_milestone_edit};
use crate::modules::projects::models::ProjectMilestone;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use laravel::validation::Sometimes;

const DESCRIPTION: &str = "Change a milestone of a project: rename it, edit its description, move or clear its target date, or mark it completed / reopen it. `project` is the project slug or name; `milestone` is the milestone name (or id) inside that project — several matches are an error that lists them, nothing is guessed. Only the fields you pass change; pass target_date \"\" to clear it. `completed: true` stamps today (an already completed milestone keeps its date); `completed: false` reopens it. Milestones cannot be deleted (the web does not allow it either).";

const RULES: Rules = &[
    ("project", "required|string|max:255"),
    ("milestone", "required|string|max:255"),
    ("name", "sometimes|required|string|max:200"),
    ("description", "sometimes|nullable|string"),
    ("target_date", "sometimes|nullable|date"),
    ("completed", "sometimes|boolean"),
];

pub struct MilestonesUpdate;

#[async_trait]
impl Tool for MilestonesUpdate {
    fn name(&self) -> &'static str {
        "milestones-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project": { "description": "Project slug or name.", "type": "string" },
        "milestone": { "description": "Milestone name (or numeric id) inside that project.", "type": "string" },
        "name": { "description": "New name.", "type": "string" },
        "description": { "description": "New description; \"\" clears it.", "type": "string" },
        "target_date": { "description": "YYYY-MM-DD; \"\" clears it.", "type": "string" },
        "completed": { "description": "true marks it completed, false reopens it.", "type": "boolean" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["project", "milestone"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(milestones_update(ctx, &arguments)).await)
    }
}

async fn milestones_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&MilestonesUpdate, arguments)?;
    let project = named_project(&ws, &args.get("project").map(php_string).unwrap_or_default())
        .await?
        .project;
    let all = ws
        .query::<ProjectMilestone>()
        .filter(ProjectMilestone::project_id.eq(project.id))
        .order_by(ProjectMilestone::sort_order)
        .order_by(ProjectMilestone::id)
        .get()
        .await?;
    let reference = args.get("milestone").map(php_string).unwrap_or_default();
    let milestone = milestone_among(&all, php_trim(&reference), &project.name)?;

    let edit = MilestoneEdit {
        name: args
            .get("name")
            .map(php_string)
            .map_or(Sometimes::Missing, Sometimes::Present),
        description: args
            .present("description")
            .map_or(Sometimes::Missing, |text| Sometimes::Present(text_or_null(text))),
        target_date: args
            .present("target_date")
            .map_or(Sometimes::Missing, |day| Sometimes::Present(date_of(day))),
        completed: args
            .get("completed")
            .map_or(Sometimes::Missing, |value| Sometimes::Present(php_bool(value))),
    };
    if !["name", "description", "target_date", "completed"]
        .iter()
        .any(|field| args.present(field).is_some())
    {
        return Err(ToolError::message(laravel::lang::get!(
            "There is nothing to change: pass at least one of :fields.",
            fields = "name, description, target_date, completed"
        )));
    }
    let saved = not_found_if_trashed(save_milestone_edit(&ws, &project, milestone, edit).await, &project.slug)?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "Milestone “:milestone” of “:project” updated.",
            milestone = saved.name,
            project = project.name
        ),
        "milestone": {
            "id": saved.id,
            "name": saved.name,
            "description": saved.description,
            "target_date": saved.target_date.map(|day| day.to_string()),
            "completed_at": saved.completed_at.as_ref().map(iso8601),
        },
        "project_slug": project.slug,
    }))
}

fn milestone_among<'a>(
    all: &'a [ProjectMilestone],
    reference: &str,
    project: &str,
) -> Result<&'a ProjectMilestone, ToolError> {
    if let Some(milestone) = all.iter().find(|milestone| milestone.id.to_string() == reference) {
        return Ok(milestone);
    }
    let describe = |milestone: &ProjectMilestone| format!("{} (id {})", milestone.name, milestone.id);
    match find(all, reference, |milestone| &milestone.name, |_| "") {
        Found::One(milestone) | Found::ByWords(milestone) => Ok(milestone),
        Found::Several(several) => Err(ToolError::message(laravel::lang::get!(
            "Several milestones of “:project” match “:text”: :candidates. Which one? Repeat with its id.",
            project = project,
            text = reference,
            candidates = listed(several.into_iter().map(describe))
        ))),
        Found::Nothing => Err(ToolError::message(laravel::lang::get!(
            "No milestone of “:project” matches “:text”. Its milestones: :candidates.",
            project = project,
            text = reference,
            candidates = listed(all.iter().map(describe))
        ))),
    }
}
