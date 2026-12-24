//! The fork's `ProjectsMembers`: who works on a project, as the page adds and removes them.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_project;
use super::not_found_if_trashed;
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::projects::members::{add_member, remove_member};
use crate::modules::projects::models::ProjectMember;
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "Add a person to a project team or take them off it. `user` is \"me\", an email or a numeric user id, and must be a member of the workspace. action=\"add\" (role \"contributor\" by default, or \"lead\"; adding someone already there changes nothing) or action=\"remove\". Returns the project members after the change. The project lead itself is set with `projects-update` (lead).";

const RULES: Rules = &[
    ("project", "required|string|max:255"),
    ("action", "required|in:add,remove"),
    ("user", "required|string|max:255"),
    ("role", "nullable|in:lead,contributor"),
];

pub struct ProjectsMembers;

#[async_trait]
impl Tool for ProjectsMembers {
    fn name(&self) -> &'static str {
        "projects-members"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project": { "description": "Project slug or name.", "type": "string" },
        "action": { "enum": ["add", "remove"], "type": "string" },
        "user": { "description": "\"me\", email or numeric user id of a workspace member.", "type": "string" },
        "role": { "description": "add only; default contributor.", "enum": ["contributor", "lead"], "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["project", "action", "user"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(projects_members(ctx, &arguments)).await)
    }
}

async fn projects_members(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ProjectsMembers, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let project = named_project(&ws, &text("project")).await?.project;
    let reference = text("user");
    let Ok(Some(user_id)) = workspace_member(&ws, Some(&reference), ctx.user.id).await? else {
        return Err(ToolError::message(laravel::lang::get!(
            "“:person” is not a member of this workspace. Nothing has changed.",
            person = reference
        )));
    };
    let add = text("action") == "add";
    let changed = if add {
        let role = args.get("role").map_or_else(|| "contributor".to_owned(), php_string);
        add_member(&ws, &project, user_id, &role).await
    } else {
        remove_member(&ws, &project, user_id).await
    };
    let changed = not_found_if_trashed(changed, &project.slug)?;

    let members = ws
        .query::<ProjectMember>()
        .filter(ProjectMember::project_id.eq(project.id))
        .order_by(ProjectMember::id)
        .get()
        .await?;
    let people = member_users(&ws, members.iter().map(|member| member.user_id).chain([user_id])).await?;
    let name = people
        .get(&user_id)
        .map_or(reference.as_str(), |person| person.name.as_str());
    let summary = match (add, changed) {
        (true, true) => laravel::lang::get!(":person joins “:project”.", person = name, project = project.name),
        (true, false) => laravel::lang::get!(
            ":person was already on “:project”: nothing changes.",
            person = name,
            project = project.name
        ),
        (false, true) => laravel::lang::get!(":person leaves “:project”.", person = name, project = project.name),
        (false, false) => laravel::lang::get!(
            ":person was not on “:project”: nothing changes.",
            person = name,
            project = project.name
        ),
    };
    Ok(json!({
        "summary": summary,
        "project_slug": project.slug,
        // Someone who left the workspace is not named (D46).
        "members": members.iter().filter_map(|member| {
            let person = people.get(&member.user_id)?;
            Some(json!({ "name": person.name, "email": person.email, "role": member.role }))
        }).collect::<Vec<_>>(),
    }))
}
