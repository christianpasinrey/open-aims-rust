//! PHP: `App\Modules\Projects\Mcp\Tools\ProjectsUpdate`.
//!
//! The edit, its activity and the plan are one transaction (decision D32), written by
//! [`save_project_edit`], the function the web route calls, with PHP's tool rule for `completed_at`
//! (`CompletionRule::Mcp`, decision D34). The plan is checked before the project is looked up (D58).
//! `state: null` and `color: null` are validation errors (D31; PHP's pass the rules and fail on the
//! `NOT NULL` column), and `color` is `max:9` as the column is (D30).

use async_trait::async_trait;
use laravel::db;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use super::{PlanArgs, date_argument, project_url};
use crate::mcp::validation::{Rules, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::plans::attach::{Planable, attach_plan};
use crate::modules::plans::mcp::plan_summary;
use crate::modules::projects::models::Project;
use crate::modules::projects::write::{CompletionRule, ProjectEdit, save_project_edit};
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Partial update of a project. Send only the fields you want to change. state=completed \
     auto-sets completed_at; state changing away from completed clears it. Always attach a plan unless \
     skip_plan is true. Plans live with the project, not in the codebase. Pass `plan_content` (markdown or \
     HTML body) and `plan_format` (\"md\" or \"html\") to refresh the project plan; previous plan rows are \
     preserved as history but flagged inactive. Plans render in an isolated sandboxed iframe (scripts run \
     but cannot access the AIMS session/API). Mermaid diagrams and Chart.js charts REQUIRE \
     plan_format=\"html\" — the renderer skips plan_libs entirely for markdown plans, so a diagram in a \
     \"md\" plan silently renders nothing. For diagrams/charts pass plan_format=\"html\" + plan_libs (e.g. \
     [\"mermaid\"]) and use the documented markup; you may also load your own external CDNs inside the HTML \
     if needed. Goal and Scope live inside `description` (headings \"## Goal\" / \"## Scope\"); read the \
     current description with `projects-get` first so you do not drop them when you rewrite it.";

const RULES: Rules = &[
    ("slug", "required|string|max:200"),
    ("name", "sometimes|required|string|max:200"),
    ("description", "sometimes|nullable|string"),
    (
        "state",
        "sometimes|nullable|string|in:backlog,planned,started,paused,completed,canceled",
    ),
    ("lead", "sometimes|nullable|string|max:255"),
    ("color", "sometimes|nullable|string|max:9"),
    ("icon", "sometimes|nullable|string|max:64"),
    ("start_date", "sometimes|nullable|date"),
    ("target_date", "sometimes|nullable|date"),
    ("plan_content", "sometimes|nullable|string"),
    ("plan_format", "sometimes|nullable|string|in:md,html"),
    (
        "plan_libs",
        "sometimes|nullable|array|prohibited_unless:plan_format,html",
    ),
    ("plan_libs.*", "string|in:mermaid,chart"),
    ("skip_plan", "sometimes|nullable|boolean"),
];

pub struct ProjectsUpdate;

#[async_trait]
impl Tool for ProjectsUpdate {
    fn name(&self) -> &'static str {
        "projects-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "slug": { "type": "string" },
                "name": { "type": "string" },
                "description": {
                    "description": "Replaces the whole description, including any \"## Goal\" / \"## Scope\" \
                                    sections written by `projects-create`. Read the current value first and \
                                    re-send those sections unless you mean to remove them.",
                    "type": "string",
                },
                "state": { "type": "string" },
                "lead": {
                    "description": "\"me\", numeric user id, or email. Must be a member of the workspace.",
                    "type": "string",
                },
                "color": { "type": "string" },
                "icon": { "type": "string" },
                "start_date": { "type": "string" },
                "target_date": { "type": "string" },
                "plan_content": {
                    "description": "Full plan body. Markdown or HTML depending on plan_format. Required \
                                    unless skip_plan=true.",
                    "type": "string",
                },
                "plan_format": {
                    "description": "\"md\" (default) or \"html\". Required if plan_content is set. Must be \
                                    \"html\" for any plan containing Mermaid diagrams or Chart.js charts.",
                    "type": "string",
                },
                "plan_libs": {
                    "description": "Local libraries to inject into the rendered plan iframe (no CDN needed): \
                                    \"mermaid\" (diagrams: graph/sequence/gantt — write <pre \
                                    class=\"mermaid\">...</pre>), \"chart\" (Chart.js — write a <canvas \
                                    id=\"...\"> and a small init script). REQUIRES plan_format=\"html\": the \
                                    renderer ignores plan_libs for markdown plans, so a Mermaid or Chart.js \
                                    plan sent as \"md\" renders no diagram at all.",
                    "items": { "type": "string" },
                    "type": "array",
                },
                "skip_plan": {
                    "description": "Set true to bypass the plan requirement (default false).",
                    "type": "boolean",
                },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["slug"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(projects_update(ctx, &arguments)).await)
    }
}

async fn projects_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ProjectsUpdate, arguments)?;

    // Decision D31: PHP lets a null `state` or `color` through the rules and the column refuses it.
    let required: Vec<String> = ["state", "color"]
        .into_iter()
        .filter(|field| args.present(field).is_some_and(Value::is_null))
        .map(|field| format!("The {field} field is required."))
        .collect();
    if !required.is_empty() {
        return Err(ToolError::message(required.join(" ")));
    }

    let plan = PlanArgs::read(&args);
    plan.require()?;

    let slug = args.get("slug").map(php_string).unwrap_or_default();
    let Some(project) = ws.query::<Project>().filter(Project::slug.eq(&slug)).first().await? else {
        return Err(ToolError::message(format!("Project '{slug}' not found.")));
    };

    let optional = |field: &str| args.present(field).map(|value| value.as_str().map(str::to_owned));
    let mut edit = ProjectEdit::default();
    if let Some(name) = args.present("name") {
        edit.name = Sometimes::Present(php_string(name));
    }
    if let Some(description) = optional("description") {
        edit.description = Sometimes::Present(description);
    }
    if let Some(color) = args.present("color") {
        edit.color = Sometimes::Present(php_string(color));
    }
    if let Some(icon) = optional("icon") {
        edit.icon = Sometimes::Present(icon);
    }

    if let Some(lead) = args.present("lead") {
        let reference = (!lead.is_null()).then(|| php_string(lead));
        match workspace_member(&ws, reference.as_deref(), ctx.user.id).await? {
            Ok(id) => edit.lead_user_id = Sometimes::Present(id),
            Err(()) => {
                return Err(ToolError::message(format!(
                    "Lead '{}' is not a member of workspace '{}'.",
                    reference.unwrap_or_default(),
                    ws.workspace().slug
                )));
            }
        }
    }

    // What PHP assigns and MySQL then refuses: a blank date or a blank state (`-32603`).
    if let Some(state) = args.present("state") {
        let state = php_string(state);
        if php_trim(&state).is_empty() {
            return Err(ToolError::failed("blank state"));
        }
        edit.state = Sometimes::Present(state);
    }
    if args.present("start_date").is_some() {
        edit.start_date = Sometimes::Present(date_argument(args.present("start_date"))?);
    }
    if args.present("target_date").is_some() {
        edit.target_date = Sometimes::Present(date_argument(args.present("target_date"))?);
    }

    let draft = plan.draft(ctx.user.id);
    let (fields, stored) = Box::pin(db::transaction_with_attempts(3, async |_| {
        let (_, fields) = Box::pin(save_project_edit(&ws, &project, edit.clone(), CompletionRule::Mcp)).await?;
        let stored = match draft.clone() {
            Some(draft) => Some(Box::pin(attach_plan(&ws, Planable::Project(&project), draft)).await?),
            None => None,
        };
        Ok((fields, stored))
    }))
    .await?;

    Ok(json!({
        "slug": project.slug,
        "updated_fields": fields,
        "url": project_url(&project.slug),
        "plan": plan_summary(stored.as_ref()),
    }))
}
