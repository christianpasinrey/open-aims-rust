//! PHP: `App\Modules\Projects\Mcp\Tools\ProjectsCreate`.
//!
//! The project, its team links, its `created` activity and its plan are one transaction (decision
//! D32; PHP writes the project, then the activity, then the plan separately). The write itself is
//! [`create_project`], the function the web route calls, with PHP's tool slug (`SlugStyle::Mcp`).
//! `color` is `max:9` as the column is (decision D30; PHP says 32 and fails from 10 characters), and
//! `team_keys` has at most 100 items (PHP has no cap: the placeholder limit of MySQL and the work a
//! caller can ask for are the reasons, recorded as a deliberate deviation).

use std::collections::HashSet;

use async_trait::async_trait;
use laravel::db;
use serde_json::{Value, json};

use super::{PlanArgs, date_argument, project_url};
use crate::mcp::validation::{Rules, php_bool, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::plans::attach::{Planable, attach_plan};
use crate::modules::plans::mcp::plan_summary;
use crate::modules::projects::write::{NewProjectInput, SlugStyle, create_project};
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Create a new project. Attaches to one or more teams via `team_keys`. Auto-generates a \
     unique slug from the name. Scrum quality gate: `goal` (the outcome the project pursues) and `scope` (what \
     is in and what is out of scope) are REQUIRED unless skip_scrum is true. They are rendered into the \
     project description under \"## Goal\" and \"## Scope\". Always attach a plan unless skip_plan is true. \
     Plans live with the project, not in the codebase. Pass `plan_content` (markdown or HTML body) and \
     `plan_format` (\"md\" or \"html\"). The plan is stored with the project and rendered inline on the \
     project page; future MCP read calls (`projects-get`) return the full plan body so later sessions can \
     pick up the work without scanning the repo. Plans render in an isolated sandboxed iframe (scripts run \
     but cannot access the AIMS session/API). Mermaid diagrams and Chart.js charts REQUIRE \
     plan_format=\"html\" — the renderer skips plan_libs entirely for markdown plans, so a diagram in a \
     \"md\" plan silently renders nothing. For diagrams/charts pass plan_format=\"html\" + plan_libs (e.g. \
     [\"mermaid\"]) and use the documented markup; you may also load your own external CDNs inside the HTML \
     if needed.";

const RULES: Rules = &[
    ("name", "required|string|max:200"),
    ("team_keys", "required|array|min:1|max:100"),
    ("team_keys.*", "string|max:16"),
    ("description", "nullable|string"),
    ("goal", "nullable|string"),
    ("scope", "nullable|string"),
    ("skip_scrum", "nullable|boolean"),
    ("lead", "nullable|string|max:255"),
    (
        "state",
        "nullable|string|in:backlog,planned,started,paused,completed,canceled",
    ),
    ("color", "nullable|string|max:9"),
    ("icon", "nullable|string|max:64"),
    ("start_date", "nullable|date"),
    ("target_date", "nullable|date"),
    ("plan_content", "nullable|string"),
    ("plan_format", "nullable|string|in:md,html"),
    ("plan_libs", "nullable|array|prohibited_unless:plan_format,html"),
    ("plan_libs.*", "string|in:mermaid,chart"),
    ("skip_plan", "nullable|boolean"),
];

pub struct ProjectsCreate;

#[async_trait]
impl Tool for ProjectsCreate {
    fn name(&self) -> &'static str {
        "projects-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "name": { "type": "string" },
                "team_keys": {
                    "description": "Team keys to attach this project to (e.g. [\"ENG\"]).",
                    "items": { "type": "string" },
                    "type": "array",
                },
                "description": {
                    "description": "Free-form context. Goal and Scope are appended to it under their own \
                                    headings.",
                    "type": "string",
                },
                "goal": {
                    "description": "The outcome this project pursues — the result that tells everyone it is \
                                    done, expressed as a change in the product or the business rather than a \
                                    task list. Required unless skip_scrum=true. Rendered into the description \
                                    under \"## Goal\".",
                    "type": "string",
                },
                "scope": {
                    "description": "What is in scope and what is explicitly out of scope — the boundary that \
                                    lets the team refuse work that does not serve the goal. Required unless \
                                    skip_scrum=true. Rendered into the description under \"## Scope\".",
                    "type": "string",
                },
                "skip_scrum": {
                    "description": "Set true to bypass the goal/scope requirement (default false).",
                    "type": "boolean",
                },
                "lead": {
                    "description": "\"me\", numeric user id, or email. Must be a member of the workspace.",
                    "type": "string",
                },
                "state": { "description": "backlog|planned|started|paused|completed|canceled", "type": "string" },
                "color": { "description": "Hex color (#rrggbb).", "type": "string" },
                "icon": { "description": "Emoji shortcode like \":rocket:\".", "type": "string" },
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
            "required": ["name", "team_keys"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(projects_create(ctx, &arguments)).await)
    }
}

/// PHP's `trimmedOrNull`.
fn trimmed(value: Option<&Value>) -> Option<String> {
    value
        .map(php_string)
        .map(|text| php_trim(&text).to_owned())
        .filter(|text| !text.is_empty())
}

/// PHP's `composeDescription`: the description, then the goal and the scope under their headings.
fn compose_description(description: Option<String>, goal: Option<&str>, scope: Option<&str>) -> Option<String> {
    let mut sections: Vec<String> = Vec::new();
    sections.extend(description);
    if let Some(goal) = goal {
        sections.push(format!("## Goal\n\n{goal}"));
    }
    if let Some(scope) = scope {
        sections.push(format!("## Scope\n\n{scope}"));
    }
    (!sections.is_empty()).then(|| sections.join("\n\n"))
}

async fn projects_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ProjectsCreate, arguments)?;

    let goal = trimmed(args.get("goal"));
    let scope = trimmed(args.get("scope"));
    if !args.get("skip_scrum").is_some_and(php_bool) {
        let mut missing: Vec<&str> = Vec::new();
        if goal.is_none() {
            missing.push(
                "`goal` — the outcome this project pursues: the result that tells everyone the project is done, \
                 stated as a change in the product or the business, not as a list of tasks",
            );
        }
        if scope.is_none() {
            missing.push(
                "`scope` — what is in and what is out of scope: the boundary that lets the team say no to work \
                 that does not serve the goal",
            );
        }
        if !missing.is_empty() {
            return Err(ToolError::message(format!(
                "Scrum quality gate failed. Missing: {}. Supply the missing field(s), or pass skip_scrum=true \
                 to bypass the gate.",
                missing.join("; ")
            )));
        }
    }

    let plan = PlanArgs::read(&args);
    plan.require()?;

    // At most 100 keys (the rule), each once: linear in the input, whatever order it came in.
    let mut seen = HashSet::new();
    let keys: Vec<String> = args
        .items("team_keys")
        .into_iter()
        .map(|key| php_string(key).to_ascii_uppercase())
        .filter(|key| seen.insert(key.clone()))
        .collect();
    let team_ids = ws
        .query::<Team>()
        .filter(Team::key.is_in(keys))
        .order_by(Team::id)
        .pluck(Team::id)
        .await?;
    if team_ids.is_empty() {
        return Err(ToolError::message("No valid teams found for the given keys."));
    }

    let lead = args.get("lead").map(php_string);
    let lead_user_id = match workspace_member(&ws, lead.as_deref(), ctx.user.id).await? {
        Ok(id) => id,
        Err(()) => {
            return Err(ToolError::message(format!(
                "Lead '{}' is not a member of workspace '{}'.",
                lead.unwrap_or_default(),
                ws.workspace().slug
            )));
        }
    };

    let description = compose_description(trimmed(args.get("description")), goal.as_deref(), scope.as_deref());

    // PHP saves these as they are: a blank one is refused by MySQL (`-32603`), after the checks above.
    let state = args.get("state").map(php_string);
    if state.as_deref().is_some_and(|state| php_trim(state).is_empty()) {
        return Err(ToolError::failed("blank state"));
    }
    let input = NewProjectInput {
        name: args.get("name").map(php_string).unwrap_or_default(),
        description,
        team_ids,
        lead_user_id,
        state,
        color: args.get("color").map(php_string),
        icon: args.get("icon").map(php_string),
        start_date: date_argument(args.get("start_date"))?,
        target_date: date_argument(args.get("target_date"))?,
        slug: SlugStyle::Mcp,
    };

    let draft = plan.draft(ctx.user.id);
    let (project, stored) = Box::pin(db::transaction_with_attempts(3, async |_| {
        let project = Box::pin(create_project(&ws, input.clone())).await?;
        let stored = match draft.clone() {
            Some(draft) => Some(Box::pin(attach_plan(&ws, Planable::Project(&project), draft)).await?),
            None => None,
        };
        Ok((project, stored))
    }))
    .await?;

    Ok(json!({
        "slug": project.slug,
        "name": project.name,
        "url": project_url(&project.slug),
        "plan": plan_summary(stored.as_ref()),
    }))
}
