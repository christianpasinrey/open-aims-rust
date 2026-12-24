use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, validate};
use crate::mcp::validation::{php_string, php_trim};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::projects::mcp::named::named_project;
use crate::modules::review::ideas::{self, Kind};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Propose a new idea for a project; a person decides in \"Para decidir\" whether it enters as a task (goes to Pendiente), as a user story (goes to the Backlog) or is discarded. Use this instead of issues-create for anything nobody asked for. Read ideas-list first: do not repeat pending, accepted or discarded ideas. At most 5 pending ideas per project.";

const RULES: Rules = &[
    ("project_slug", "required|string|max:255"),
    ("title", "required|string|max:240"),
    ("why", "required|string|max:5000"),
    ("kind", "nullable|in:tarea,historia"),
    ("team_key", "nullable|string|max:16"),
];

pub struct IdeasPropose;

#[async_trait]
impl Tool for IdeasPropose {
    fn name(&self) -> &'static str {
        "ideas-propose"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project_slug": {"description": "Project slug from projects-list.", "type": "string"},
                "title": {"description": "Short title, as the task would be called.", "type": "string"},
                "why": {"description": "What problem it solves and where the idea comes from (code, tasks, client). Markdown.", "type": "string"},
                "kind": {"enum": ["tarea", "historia"], "description": "How you see it: \"tarea\" (concrete work) or \"historia\" (user story to refine). The person decides.", "type": "string"},
                "team_key": {"description": "Only when the project has several teams.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["project_slug", "title", "why"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(ideas_propose(ctx, &arguments)).await)
    }
}

const SHORTEST_WHY: usize = 20;

async fn ideas_propose(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&IdeasPropose, arguments)?;
    let text = |field: &str| {
        let text = args.get(field).map(php_string).unwrap_or_default();
        php_trim(&text).to_owned()
    };
    let (title, why) = (text("title"), text("why"));
    if title.is_empty() || why.chars().count() < SHORTEST_WHY {
        return Err(ToolError::message(laravel::lang::get!(
            "An idea needs a title and a why of at least :count characters: what problem it solves and where it comes from.",
            count = SHORTEST_WHY
        )));
    }
    let project = Box::pin(named_project(&ws, &text("project_slug"))).await?.project;
    let team = Box::pin(ideas::team_for(&ws, &project, Some(&text("team_key"))))
        .await?
        .map_err(ToolError::Message)?;
    if let Some(refusal) = Box::pin(ideas::refusal(&ws, &project, &title)).await? {
        return Err(ToolError::Message(refusal));
    }
    let kind = Kind::parse(&text("kind")).unwrap_or(Kind::Task);
    let issue = Box::pin(ideas::propose(&ws, &project, &team, &title, &why, kind)).await?;

    let identifier = format!("{}-{}", team.key, issue.number);
    Ok(json!({
        "identifier": identifier,
        "url": format!("/issues/{identifier}"),
        "summary": laravel::lang::get!(
            "Idea :identifier proposed. It waits in “To decide”; do not work on it until it is accepted.",
            identifier = identifier
        ),
    }))
}
