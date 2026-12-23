//! The fork's `ProjectsResources`: the links of a project, with the page's writes.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_project;
use super::not_found_if_trashed;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, confirmed, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::media::forms::LinkForm;
use crate::modules::media::mcp::{Resource, named_resource};
use crate::modules::projects::models::{Project, ProjectResource};
use crate::modules::projects::resources::{add_link, remove};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List, add or remove a resource (a saved link) of a project. action=\"add\" needs `name` and an http/https `url` (files are uploaded and removed on the web only). action=\"remove\" needs `resource`: its name, url or id. A remove without `confirm: true` removes NOTHING and says what would go — read it back to the user and repeat with confirm: true. Returns the project resources after the change.";

const RULES: Rules = &[
    ("project", "required|string|max:255"),
    ("action", "required|in:list,add,remove"),
    ("name", "required_if:action,add|nullable|string|max:200"),
    ("url", "required_if:action,add|nullable|string|url:http,https|max:1024"),
    ("resource", "required_if:action,remove|nullable|string|max:1024"),
    ("confirm", "sometimes|boolean"),
];

pub struct ProjectsResources;

#[async_trait]
impl Tool for ProjectsResources {
    fn name(&self) -> &'static str {
        "projects-resources"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project": { "description": "Project slug or name.", "type": "string" },
        "action": { "enum": ["list", "add", "remove"], "type": "string" },
        "name": { "description": "add: link title.", "type": "string" },
        "url": { "description": "add: http(s) URL.", "type": "string" },
        "resource": { "description": "remove: name, url or id of the resource.", "type": "string" },
        "confirm": { "description": "true only after the user confirmed what a first call without it read back.", "type": "boolean" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["project", "action"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(projects_resources(ctx, &arguments)).await)
    }
}

async fn projects_resources(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ProjectsResources, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let project = named_project(&ws, &text("project")).await?.project;

    let done = match text("action").as_str() {
        "add" => {
            let form = LinkForm {
                name: text("name"),
                url: text("url"),
            };
            let link = not_found_if_trashed(add_link(&ws, &project, form).await, &project.slug)?;
            Some(laravel::lang::get!(
                "Link “:link” saved on :owner.",
                link = link.name,
                owner = project.name
            ))
        }
        "remove" => {
            let all = resources_of(&ws, &project).await?;
            let link = named_resource(&all, php_trim(&text("resource")), &project.name)?;
            link.require_link()?;
            let url = link.url.as_deref().unwrap_or_default();
            if !confirmed(&args) {
                return Err(ToolError::message(laravel::lang::get!(
                    "Nothing has been removed. The link “:link” (:url) of “:project” would go. Confirm it with the user and repeat with resource: “:id” and confirm: true.",
                    link = link.name,
                    url = url,
                    project = project.name,
                    id = link.id
                )));
            }
            not_found_if_trashed(remove(&ws, &project, link.id).await, &project.slug)?;
            Some(laravel::lang::get!(
                "Link “:link” (:url) removed from :owner.",
                link = link.name,
                url = url,
                owner = project.name
            ))
        }
        _ => None,
    };
    let resources = resources_of(&ws, &project).await?;
    Ok(json!({
        "summary": done.unwrap_or_else(|| laravel::lang::get!(
            "Resources of :owner: :count.",
            owner = project.name,
            count = resources.len()
        )),
        "project_slug": project.slug,
        "resources": resources.iter().map(Resource::json).collect::<Vec<_>>(),
    }))
}

async fn resources_of(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Vec<Resource>> {
    let rows = ws
        .query::<ProjectResource>()
        .filter(ProjectResource::project_id.eq(project.id))
        .order_by(ProjectResource::id)
        .get()
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| Resource {
            id: row.id,
            kind: row.kind,
            name: row.name,
            url: row.url,
        })
        .collect())
}
