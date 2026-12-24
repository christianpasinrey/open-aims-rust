//! The fork's `ViewsSave`: creates or edits a saved view with filters given by name.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::{own_named_view, stored_filters, view_json, view_team};
use crate::mcp::names::listed;
use crate::mcp::validation::{Rules, php_string, php_trim, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::models::Team;
use crate::modules::views::filters::as_php_array;
use crate::modules::views::models::IssueView;
use crate::modules::views::write::{NewView, ViewChanges};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use laravel::validation::Sometimes;

const DESCRIPTION: &str = "Create or edit a saved issue view (a named filter of the issue list, shown under \"Vistas\"). Without `view` it CREATES one (needs `name`); with `view` (an existing name or id from `views-list`) it EDITS that view — only its author may. `scope`: \"personal\" (only you, default), \"team\" (needs `team_key`) or \"workspace\" (everyone). `filters` uses names: {team: \"ENG\", assignee: email | \"me\" | \"unassigned\", state: triage|backlog|unstarted|started|completed|canceled, priority: 0-4 or none|urgent|high|medium|low, project: name, labels: [names]}. When editing, `filters` REPLACES the whole set. `grouping`: status|priority|assignee|project; `sorting`: priority|updated|created.";

const RULES: Rules = &[
    ("view", "nullable|string|max:200"),
    ("name", "required_without:view|nullable|string|max:200"),
    ("description", "sometimes|nullable|string|max:10000"),
    ("scope", "nullable|in:personal,team,workspace"),
    ("team_key", "nullable|string|max:16"),
    ("filters", "sometimes|nullable|array"),
    ("grouping", "nullable|in:status,priority,assignee,project"),
    ("sorting", "nullable|in:priority,updated,created"),
];

pub struct ViewsSave;

#[async_trait]
impl Tool for ViewsSave {
    fn name(&self) -> &'static str {
        "views-save"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "view": { "description": "Existing view to edit: its name or id. Omit to create a new view.", "type": "string" },
        "name": { "description": "View name. Required to create; on edit, renames it.", "type": "string" },
        "description": { "description": "Optional description; \"\" clears it.", "type": "string" },
        "scope": { "description": "Who sees it. Defaults to \"personal\" on create.", "enum": ["personal", "team", "workspace"], "type": "string" },
        "team_key": { "description": "Team key, required when scope is \"team\".", "type": "string" },
        "filters": {
                    "description": "Filters by name. On edit, replaces all filters; pass {} to clear them.",
                    "properties": {
                        "team": { "description": "Team key (for personal/workspace views; team views use team_key).", "type": "string" },
                        "assignee": { "description": "Email, \"me\" (whoever opens the view) or \"unassigned\".", "type": "string" },
                        "state": { "description": "Workflow state type.", "enum": ["triage", "backlog", "unstarted", "started", "completed", "canceled"], "type": "string" },
                        "priority": { "description": "0-4 or none, urgent, high, medium, low.", "type": "string" },
                        "project": { "description": "Project name or slug.", "type": "string" },
                        "labels": { "description": "Label names; issues must carry all of them.", "items": { "type": "string" }, "type": "array" },
                    },
                    "type": "object",
                },
        "grouping": { "description": "Defaults to \"status\".", "enum": ["status", "priority", "assignee", "project"], "type": "string" },
        "sorting": { "description": "Defaults to \"priority\".", "enum": ["priority", "updated", "created"], "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",

        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(views_save(ctx, &arguments)).await)
    }
}

async fn views_save(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ViewsSave, arguments)?;
    let text = |field: &str| {
        args.get(field)
            .map(|value| php_trim(&php_string(value)).to_owned())
            .filter(|text| !text.is_empty())
    };
    let view = match text("view") {
        Some(reference) => Some(own_named_view(&ws, &reference).await?),
        None => None,
    };

    let scope = text("scope")
        .or_else(|| view.as_ref().map(|view| view.scope.clone()))
        .unwrap_or_else(|| "personal".to_owned());
    let team = match (scope.as_str(), text("team_key")) {
        ("team", Some(key)) => Some(view_team(&ws, &key).await?),
        ("team", None) => {
            let current = match view.as_ref().and_then(|view| view.team_id) {
                Some(id) => ws.query::<Team>().filter(Team::id.eq(id)).first().await?,
                None => None,
            };
            let Some(current) = current else {
                let keys = ws.query::<Team>().order_by(Team::key).pluck(Team::key).await?;
                return Err(ToolError::message(laravel::lang::get!(
                    "A team view needs team_key (:teams). Nothing has been saved.",
                    teams = listed(keys)
                )));
            };
            Some(current)
        }
        _ => None,
    };
    let filters = match args.present("filters") {
        Some(filters) => Some(as_php_array(stored_filters(&ws, team.as_ref(), filters).await?)),
        None => None,
    };

    let name = text("name");
    let final_name = name.clone().or_else(|| view.as_ref().map(|view| view.name.clone()));
    let Some(final_name) = final_name else {
        return Err(ToolError::message(laravel::lang::get!(
            "Pass name to create the view, or view to edit one."
        )));
    };
    let own = ws
        .query::<IssueView>()
        .filter(IssueView::owner_user_id.eq(ctx.user.id))
        .get()
        .await?;
    let clash = own.iter().find(|other| {
        Some(other.id) != view.as_ref().map(|view| view.id) && other.name.to_lowercase() == final_name.to_lowercase()
    });
    if let Some(clash) = clash {
        return Err(ToolError::message(laravel::lang::get!(
            "You already have a view “:name” (id :id). To change it pass view: “:id”. Nothing has been saved.",
            name = clash.name,
            id = clash.id
        )));
    }

    let team_id = team.as_ref().map(|team| team.id);
    let created = view.is_none();
    let saved = match view {
        None => {
            ws.create(NewView {
                owner_user_id: ctx.user.id,
                name: final_name,
                description: text("description"),
                scope,
                team_id,
                filters: filters.unwrap_or_else(|| json!([])),
                grouping: text("grouping").unwrap_or_else(|| "status".to_owned()),
                sorting: text("sorting").unwrap_or_else(|| "priority".to_owned()),
            })
            .await?
        }
        Some(view) => {
            let changed = |value: Option<String>| value.map_or(Sometimes::Missing, Sometimes::Present);
            ws.update(
                &view,
                ViewChanges {
                    name: changed(name),
                    description: args
                        .present("description")
                        .map_or(Sometimes::Missing, |text| Sometimes::Present(text_or_null(text))),
                    scope: Sometimes::Present(scope),
                    team_id: Sometimes::Present(team_id),
                    filters: filters.map_or(Sometimes::Missing, Sometimes::Present),
                    grouping: changed(text("grouping")),
                    sorting: changed(text("sorting")),
                },
            )
            .await?
        }
    };
    Ok(json!({
        "summary": if created {
            laravel::lang::get!("View “:name” created.", name = saved.name)
        } else {
            laravel::lang::get!("View “:name” updated.", name = saved.name)
        },
        "view": view_json(&ws, &saved).await?,
    }))
}
