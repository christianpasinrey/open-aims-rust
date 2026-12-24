//! The fork's `ProjectsLabels`: puts a label on a project or takes it off, as the page does.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_project;
use super::not_found_if_trashed;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::names::{Found, find, listed};
use crate::mcp::validation::{Rules, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::projects::labels::{LabelAttach, attach_label, detach_label};
use crate::modules::projects::lookup::teams_of;
use crate::modules::projects::models::{Project, ProjectLabel};
use crate::modules::teams::models::{Label, Team};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Put a label on a project or take it off. action=\"add\": the label must already exist in one of the teams the project belongs to (see `labels-list`; create it with `labels-ensure`). action=\"remove\": one of the labels the project has. `label` is the label name; if two of the project teams have a label with that name, pass `team_key` too (the error lists them). Returns the project labels after the change.";

const RULES: Rules = &[
    ("project", "required|string|max:255"),
    ("action", "required|in:add,remove"),
    ("label", "required|string|max:80"),
    ("team_key", "nullable|string|max:16"),
];

pub struct ProjectsLabels;

#[async_trait]
impl Tool for ProjectsLabels {
    fn name(&self) -> &'static str {
        "projects-labels"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "project": { "description": "Project slug or name.", "type": "string" },
        "action": { "enum": ["add", "remove"], "type": "string" },
        "label": { "description": "Label name.", "type": "string" },
        "team_key": { "description": "Team key (e.g. \"ENG\"), only to tell apart two labels with the same name.", "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["project", "action", "label"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(projects_labels(ctx, &arguments)).await)
    }
}

async fn projects_labels(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ProjectsLabels, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let project = named_project(&ws, &text("project")).await?.project;
    let add = text("action") == "add";
    let teams = ws.query::<Team>().get().await?;
    let describe = |label: &Label| format!("{} ({})", label.name, key_of(&teams, label));

    let mut pool = if add {
        let on = teams_of(&ws, &project).await?;
        ws.query::<Label>()
            .filter(Label::team_id.is_in(on.iter().map(|team| team.id).collect::<Vec<_>>()))
            .order_by(Label::name)
            .get()
            .await?
    } else {
        labels_of(&ws, &project).await?
    };
    let team_key = text("team_key");
    if !php_trim(&team_key).is_empty() {
        pool.retain(|label| key_of(&teams, label).eq_ignore_ascii_case(php_trim(&team_key)));
    }
    let name = text("label");
    let label = match find(&pool, &name, |label| &label.name, |_| "") {
        Found::One(label) => label,
        Found::Several(several) => {
            return Err(ToolError::message(laravel::lang::get!(
                "Several labels match “:text”: :candidates. Repeat with team_key.",
                text = name,
                candidates = listed(several.into_iter().map(describe))
            )));
        }
        Found::ByWords(_) | Found::Nothing => {
            return Err(ToolError::message(laravel::lang::get!(
                "There is no label “:text” to choose for “:project”. Available: :candidates.",
                text = name,
                project = project.name,
                candidates = listed(pool.iter().map(describe))
            )));
        }
    };

    let changed = if add {
        match not_found_if_trashed(attach_label(&ws, &project, label.id).await, &project.slug)? {
            LabelAttach::Attached => true,
            LabelAttach::AlreadyAttached => false,
            // Deleted, or its team taken off the project, since it was read.
            LabelAttach::UnknownLabel | LabelAttach::NotOnProjectTeams => {
                return Err(ToolError::message(laravel::lang::get!("Label not found.")));
            }
        }
    } else {
        not_found_if_trashed(detach_label(&ws, &project, label.id).await, &project.slug)?
    };
    let summary = match (add, changed) {
        (true, true) => laravel::lang::get!(
            "Label “:label” added to “:project”.",
            label = label.name,
            project = project.name
        ),
        (true, false) => laravel::lang::get!(
            "“:project” already had the label “:label”.",
            label = label.name,
            project = project.name
        ),
        (false, true) => laravel::lang::get!(
            "Label “:label” taken off “:project”.",
            label = label.name,
            project = project.name
        ),
        (false, false) => laravel::lang::get!(
            "“:project” did not have the label “:label”.",
            label = label.name,
            project = project.name
        ),
    };
    let labels = labels_of(&ws, &project).await?;
    Ok(json!({
        "summary": summary,
        "project_slug": project.slug,
        "labels": labels.iter().map(|label| json!({
            "name": label.name,
            "team_key": key_of(&teams, label),
            "color": label.color,
        })).collect::<Vec<_>>(),
    }))
}

fn key_of<'a>(teams: &'a [Team], label: &Label) -> &'a str {
    teams
        .iter()
        .find(|team| team.id == label.team_id)
        .map_or("", |team| team.key.as_str())
}

async fn labels_of(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Vec<Label>> {
    let ids = ws
        .query::<ProjectLabel>()
        .filter(ProjectLabel::project_id.eq(project.id))
        .pluck(ProjectLabel::label_id)
        .await?;
    ws.query::<Label>()
        .filter(Label::id.is_in(ids))
        .order_by(Label::name)
        .get()
        .await
}
