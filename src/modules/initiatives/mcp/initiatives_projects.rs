//! The fork's `InitiativesProjects`: links projects to an initiative, or unlinks them, all or none.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::{all_initiatives, initiative_json, named_initiative};
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::initiatives::write::change_projects;
use crate::modules::projects::mcp::named::{live_projects, project_among};
use crate::modules::projects::models::Project;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Link projects to an initiative (action=\"add\") or unlink them (action=\"remove\"). `initiative` is its slug or name; `projects` is a list of project slugs or names. If any reference is unknown or matches several, nothing changes and the error lists the candidates. Projects already linked (add) or not linked (remove) are reported and left as they are. Returns the initiative with its projects.";

const RULES: Rules = &[
    ("initiative", "required|string|max:255"),
    ("action", "required|in:add,remove"),
    ("projects", "required|array|max:100"),
    ("projects.*", "string|max:255"),
];

pub struct InitiativesProjects;

#[async_trait]
impl Tool for InitiativesProjects {
    fn name(&self) -> &'static str {
        "initiatives-projects"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "initiative": { "description": "Initiative slug or name.", "type": "string" },
        "action": { "enum": ["add", "remove"], "type": "string" },
        "projects": { "description": "Project slugs or names.", "items": { "type": "string" }, "type": "array" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["initiative", "action", "projects"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(initiatives_projects(ctx, &arguments)).await)
    }
}

async fn initiatives_projects(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&InitiativesProjects, arguments)?;
    let all = all_initiatives(&ws).await?;
    let initiative = named_initiative(&all, &args.get("initiative").map(php_string).unwrap_or_default())?;
    let add = args.get("action").map(php_string).as_deref() == Some("add");

    let candidates = live_projects(&ws).await?;
    let mut projects: Vec<Project> = Vec::new();
    for reference in args.items("projects") {
        let project = project_among(&candidates, &php_string(reference))?.project;
        if !projects.iter().any(|known| known.id == project.id) {
            projects.push(project);
        }
    }
    let changed = change_projects(&ws, &initiative, &projects, add).await?;

    let names = |wanted: bool| {
        projects
            .iter()
            .filter(|project| changed.contains(&project.id) == wanted)
            .map(|project| project.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (done, same) = (names(true), names(false));
    let mut summary = Vec::new();
    if !done.is_empty() {
        summary.push(if add {
            laravel::lang::get!(
                "Linked to “:initiative”: :projects.",
                initiative = initiative.name,
                projects = done
            )
        } else {
            laravel::lang::get!(
                "Unlinked from “:initiative”: :projects.",
                initiative = initiative.name,
                projects = done
            )
        });
    }
    if !same.is_empty() {
        summary.push(if add {
            laravel::lang::get!("Already linked: :projects.", projects = same)
        } else {
            laravel::lang::get!("They were not linked: :projects.", projects = same)
        });
    }
    Ok(json!({
        "summary": summary.join(" "),
        "initiative": initiative_json(&ws, &initiative).await?,
    }))
}
