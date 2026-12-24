use async_trait::async_trait;
use serde_json::{Value, json};

use super::fields::small;
use super::named::{named_draft, package_among};
use super::present::told;
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::cycles::lookup::cycle_by_number;
use crate::modules::cycles::mcp::named::{current_cycle, named_team};
use crate::modules::offers::editor::add_sprint;
use crate::modules::offers::lookup::packages_of;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Fill a package of a DRAFT offer with a sprint's tasks: adds every task of that sprint (cycle) that belongs to the offer client's projects and is not already in another live package. It never removes tasks and does not move anything into a sprint. The sprint is (team_key, number) like cycles-get; omit `number` for the team's current sprint, and `team_key` when the workspace has one team. `package` is its title or 1-based position in the offer (not its id). Returns the offer and a `summary` with how many tasks were added.";

const RULES: Rules = &[
    ("offer", "required|string|max:200"),
    ("package", "required|string|max:255"),
    ("team_key", "nullable|string|max:16"),
    ("number", "nullable|integer|min:1"),
];

pub struct OffersPackagesAddSprint;

#[async_trait]
impl Tool for OffersPackagesAddSprint {
    fn name(&self) -> &'static str {
        "offers-packages-add-sprint"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "offer": {"description": "Offer number (\"2026-001\"), words of its title, or its id.", "type": "string"},
                "package": {"description": "Package title, or its 1-based position in the offer (not its id).", "type": "string"},
                "team_key": {"description": "Team of the sprint, e.g. \"ENG\". Optional with a single team.", "type": "string"},
                "number": {"description": "Sprint number in that team. Omit for the current sprint.", "type": "integer"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["offer", "package"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(offers_packages_add_sprint(ctx, &arguments)).await)
    }
}

async fn offers_packages_add_sprint(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let arguments = spelled(arguments, &["offer", "package"]);
    let args = validate(&OffersPackagesAddSprint, &arguments)?;
    let offer = named_draft(&ws, &text_of(&args, "offer")).await?;
    let packages = packages_of(&ws, &offer).await?;
    let package = package_among(&offer, &packages, &text_of(&args, "package"))?;
    let team = named_team(&ws, &args).await?;
    let cycle = match small(&args, "number") {
        None => current_cycle(&ws, &team).await?,
        Some(number) => cycle_by_number(&ws, &team, number).await?.ok_or_else(|| {
            ToolError::message(laravel::lang::get!(
                ":team has no sprint :number. See them with cycles-list.",
                team = team.key,
                number = number
            ))
        })?,
    };
    let added = add_sprint(&ws, &offer, package, &cycle)
        .await
        .map_err(ToolError::refusal)?;

    let offer = told(&ws, &offer).await?;
    let mut summary = laravel::lang::choice!(
        added,
        ":count task of sprint :sprint of :team in package :package of :number.",
        ":count tasks of sprint :sprint of :team in package :package of :number.",
        sprint = cycle.number,
        team = team.key,
        package = offer.package_text(package.id),
        number = offer.number
    );
    if added == 0 {
        summary.push(' ');
        summary += &laravel::lang::get!("The sprint has no free tasks of this client's projects.");
    }
    Ok(json!({ "summary": summary, "added": added, "offer": offer }))
}
