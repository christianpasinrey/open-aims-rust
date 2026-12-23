//! The fork's `TeamsUpdate`: the team's settings page.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_team;
use crate::mcp::validation::{Rules, hex_color, php_int, php_string, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::handlers::teams::TeamChanges;
use crate::modules::workspaces::mcp::resolve::require_admin;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use laravel::validation::Sometimes;

const DESCRIPTION: &str = "Change a team's settings, like its settings page (workspace owners/admins only): name, description, color, icon, linked GitHub repository and sprint cadence (length in weeks and start weekday, used when a sprint is created or closed without dates). Pass only the fields to change. The team key (ENG in ENG-123) never changes.";

const RULES: Rules = &[
    ("team_key", "required|string|max:80"),
    ("name", "sometimes|required|string|max:80"),
    ("description", "sometimes|nullable|string|max:500"),
    ("color", "sometimes|required|string|max:9|regex:/^#?[0-9A-Fa-f]{3,8}$/"),
    ("icon", "sometimes|nullable|string|max:32"),
    (
        "github_repo_full_name",
        r"sometimes|nullable|string|max:200|regex:/^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/",
    ),
    ("sprint_length_weeks", "sometimes|required|integer|min:1|max:8"),
    ("sprint_start_weekday", "sometimes|required|integer|min:1|max:7"),
];

pub struct TeamsUpdate;

#[async_trait]
impl Tool for TeamsUpdate {
    fn name(&self) -> &'static str {
        "teams-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team_key": { "description": "Team key (e.g. \"ENG\") or exact team name.", "type": "string" },
        "name": { "description": "New team name.", "type": "string" },
        "description": { "description": "Up to 500 characters. Empty string clears it.", "type": "string" },
        "color": { "description": "Hex color, e.g. \"#22c55e\".", "type": "string" },
        "icon": { "description": "Icon name (max 32 chars). Empty string clears it.", "type": "string" },
        "github_repo_full_name": { "description": "GitHub repository as \"owner/repo\". Empty string unlinks it.", "type": "string" },
        "sprint_length_weeks": { "description": "Sprint length in weeks, 1–8.", "type": "integer" },
        "sprint_start_weekday": { "description": "ISO weekday sprints start on: 1 = Monday … 7 = Sunday.", "type": "integer" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["team_key"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(teams_update(ctx, &arguments)).await)
    }
}

async fn teams_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let args = validate(&TeamsUpdate, arguments)?;
    let team = named_team(&ws, &args.get("team_key").map(php_string).unwrap_or_default()).await?;
    let given = RULES
        .iter()
        .any(|(field, _)| *field != "team_key" && args.present(field).is_some());
    if !given {
        return Err(ToolError::message(laravel::lang::get!(
            "There is nothing to change: pass at least one of :fields.",
            fields = "name, description, color, icon, github_repo_full_name, sprint_length_weeks, sprint_start_weekday"
        )));
    }
    let clearable = |field: &str| {
        args.present(field)
            .map_or(Sometimes::Missing, |value| Sometimes::Present(text_or_null(value)))
    };
    // Between 1 and 8 or 1 and 7, by the rules.
    let small = |field: &str| {
        args.get(field)
            .and_then(|value| u8::try_from(php_int(value)).ok())
            .map_or(Sometimes::Missing, Sometimes::Present)
    };
    let changes = TeamChanges {
        name: args
            .get("name")
            .map(php_string)
            .map_or(Sometimes::Missing, Sometimes::Present),
        color: args
            .get("color")
            .map_or(Sometimes::Missing, |color| Sometimes::Present(hex_color(color))),
        icon: clearable("icon"),
        description: clearable("description"),
        github_repo_full_name: clearable("github_repo_full_name"),
        sprint_length_weeks: small("sprint_length_weeks"),
        sprint_start_weekday: small("sprint_start_weekday"),
    };
    let team = ws.update(&team, changes).await?;
    Ok(json!({
        "summary": laravel::lang::get!("Team :team updated.", team = team.key),
        "team": {
            "key": team.key,
            "name": team.name,
            "description": team.description,
            "color": team.color,
            "icon": team.icon,
            "github_repo_full_name": team.github_repo_full_name,
            "sprint_length_weeks": team.sprint_length_weeks,
            "sprint_start_weekday": team.sprint_start_weekday,
        },
    }))
}
