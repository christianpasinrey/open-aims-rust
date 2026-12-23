//! The fork's `InitiativesUpdate`: the page's edit, which it also keeps from making a loop of parents.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::{all_initiatives, initiative_json, named_initiative};
use crate::mcp::validation::{Rules, date_of, php_string, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::initiatives::models::Initiative;
use crate::modules::initiatives::write::{InitiativeChanges, save_initiative_edit};
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use laravel::validation::Sometimes;
use std::collections::{HashMap, HashSet};

const DESCRIPTION: &str = "Partial update of an initiative. `initiative` is its slug or name (several matches are an error that lists them). Send only the fields to change; \"\" clears description, owner, parent, icon and dates. state=completed or canceled stamps completed_at; any other state clears it. `owner` is \"me\", an email or a user id of a workspace member. `parent` nests it under another initiative (slug or name). Projects are linked with `initiatives-projects`.";

const RULES: Rules = &[
    ("initiative", "required|string|max:255"),
    ("name", "sometimes|required|string|max:200"),
    ("description", "sometimes|nullable|string"),
    ("state", "sometimes|required|in:planned,active,completed,canceled"),
    ("owner", "sometimes|nullable|string|max:255"),
    ("parent", "sometimes|nullable|string|max:255"),
    ("color", "sometimes|required|string|max:9"),
    ("icon", "sometimes|nullable|string|max:64"),
    ("start_date", "sometimes|nullable|date"),
    ("target_date", "sometimes|nullable|date"),
];

pub struct InitiativesUpdate;

#[async_trait]
impl Tool for InitiativesUpdate {
    fn name(&self) -> &'static str {
        "initiatives-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "initiative": { "description": "Initiative slug or name.", "type": "string" },
        "name": { "type": "string" },
        "description": { "description": "Replaces the whole description; \"\" clears it.", "type": "string" },
        "state": { "enum": ["planned", "active", "completed", "canceled"], "type": "string" },
        "owner": { "description": "\"me\", email or numeric user id of a workspace member; \"\" clears it.", "type": "string" },
        "parent": { "description": "Slug or name of the parent initiative; \"\" makes it top-level.", "type": "string" },
        "color": { "description": "Hex color, e.g. \"#6366f1\".", "type": "string" },
        "icon": { "type": "string" },
        "start_date": { "description": "YYYY-MM-DD; \"\" clears it.", "type": "string" },
        "target_date": { "description": "YYYY-MM-DD; \"\" clears it.", "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["initiative"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(initiatives_update(ctx, &arguments)).await)
    }
}

async fn initiatives_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&InitiativesUpdate, arguments)?;
    let all = all_initiatives(&ws).await?;
    let initiative = named_initiative(&all, &args.get("initiative").map(php_string).unwrap_or_default())?;

    let given = RULES
        .iter()
        .any(|(field, _)| *field != "initiative" && args.present(field).is_some());
    if !given {
        return Err(ToolError::message(laravel::lang::get!(
            "There is nothing to change: pass at least one of :fields.",
            fields = "name, description, state, owner, parent, color, icon, start_date, target_date"
        )));
    }
    let owner_user_id = match args.present("owner") {
        None => Sometimes::Missing,
        Some(value) => {
            let reference = text_or_null(value);
            match workspace_member(&ws, reference.as_deref(), ctx.user.id).await? {
                Ok(id) => Sometimes::Present(id),
                Err(()) => {
                    return Err(ToolError::message(laravel::lang::get!(
                        "“:person” is not a member of this workspace. Nothing has changed.",
                        person = reference.unwrap_or_default()
                    )));
                }
            }
        }
    };
    let parent_initiative_id = match args.present("parent").map(text_or_null) {
        None => Sometimes::Missing,
        Some(None) => Sometimes::Present(None),
        Some(Some(reference)) => {
            let parent = named_initiative(&all, &reference)?;
            if hangs_from(&all, &parent, &initiative) {
                return Err(ToolError::message(laravel::lang::get!(
                    "“:parent” cannot be the parent of “:initiative”: it is the same one or hangs from it.",
                    parent = parent.name,
                    initiative = initiative.name
                )));
            }
            Sometimes::Present(Some(parent.id))
        }
    };
    let text = |field: &str| {
        args.get(field)
            .map(php_string)
            .map_or(Sometimes::Missing, Sometimes::Present)
    };
    let clearable = |field: &str| {
        args.present(field)
            .map_or(Sometimes::Missing, |value| Sometimes::Present(text_or_null(value)))
    };
    let day = |field: &str| {
        args.present(field)
            .map_or(Sometimes::Missing, |value| Sometimes::Present(date_of(value)))
    };

    let saved = save_initiative_edit(
        &ws,
        &initiative,
        InitiativeChanges {
            name: text("name"),
            description: clearable("description"),
            state: text("state"),
            owner_user_id,
            parent_initiative_id,
            color: text("color"),
            icon: clearable("icon"),
            start_date: day("start_date"),
            target_date: day("target_date"),
            completed_at: Sometimes::Missing,
        },
    )
    .await?;
    Ok(json!({
        "summary": laravel::lang::get!("Initiative “:name” updated.", name = saved.name),
        "initiative": initiative_json(&ws, &saved).await?,
    }))
}

/// Whether `candidate` is `initiative` or sits somewhere below it.
fn hangs_from(all: &[Initiative], candidate: &Initiative, initiative: &Initiative) -> bool {
    let parents: HashMap<u64, Option<u64>> = all.iter().map(|one| (one.id, one.parent_initiative_id)).collect();
    let mut seen = HashSet::new();
    let mut at = Some(candidate.id);
    // `seen`: the page lets two initiatives be each other's parent (D43).
    while let Some(id) = at.filter(|id| seen.insert(*id)) {
        if id == initiative.id {
            return true;
        }
        at = parents.get(&id).copied().flatten();
    }
    false
}
