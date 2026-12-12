//! PHP: `App\Modules\Initiatives\Mcp\Tools\InitiativesCreate`.
//!
//! The write is [`create_initiative`], the function the web route calls, with PHP's tool slug
//! (`SlugStyle::Mcp`). `color` is `max:9` as the column is (decision D30; PHP says 32 and fails from
//! 10 characters, recorded as a deliberate deviation). A blank `description` or `color` is kept as
//! typed, as PHP stores it. The tool has no parent: the page's `parent_initiative_id` is not one of
//! PHP's arguments here.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::initiative_url;
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::initiatives::write::{NewInitiativeInput, create_initiative};
use crate::modules::projects::mcp::date_argument;
use crate::modules::projects::write::SlugStyle;
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Create a workspace-level initiative grouping projects under a goal. Initiatives sit above \
     projects: create the initiative first, then create its projects with `projects-create`. `projects-get` \
     reports the initiative a project rolls up to, and `initiatives-list` reports how many projects each one \
     holds.";

const RULES: Rules = &[
    ("name", "required|string|max:200"),
    ("description", "nullable|string"),
    ("state", "nullable|string|in:planned,active,completed,canceled"),
    ("owner", "nullable|string|max:255"),
    ("target_date", "nullable|date"),
    ("start_date", "nullable|date"),
    ("color", "nullable|string|max:9"),
    ("icon", "nullable|string|max:64"),
];

pub struct InitiativesCreate;

#[async_trait]
impl Tool for InitiativesCreate {
    fn name(&self) -> &'static str {
        "initiatives-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "name": { "type": "string" },
                "description": { "description": "The goal the grouped projects serve.", "type": "string" },
                "state": { "description": "planned|active|completed|canceled", "type": "string" },
                "owner": {
                    "description": "\"me\", numeric user id, or email. Must be a member of the workspace.",
                    "type": "string",
                },
                "start_date": { "type": "string" },
                "target_date": { "type": "string" },
                "color": { "type": "string" },
                "icon": { "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["name"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(initiatives_create(ctx, &arguments)).await)
    }
}

async fn initiatives_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&InitiativesCreate, arguments)?;

    let owner = args.get("owner").map(php_string);
    let owner_user_id = match workspace_member(&ws, owner.as_deref(), ctx.user.id).await? {
        Ok(id) => id,
        Err(()) => {
            return Err(ToolError::message(format!(
                "Owner '{}' is not a member of workspace '{}'.",
                owner.unwrap_or_default(),
                ws.workspace().slug
            )));
        }
    };

    let input = NewInitiativeInput {
        name: args.get("name").map(php_string).unwrap_or_default(),
        description: args.get("description").map(php_string),
        state: args.get("state").map(php_string),
        owner_user_id,
        parent_initiative_id: None,
        color: args.get("color").map(php_string),
        icon: args.get("icon").map(php_string),
        start_date: date_argument(args.get("start_date"))?,
        target_date: date_argument(args.get("target_date"))?,
        slug: SlugStyle::Mcp,
    };
    // `ws.create` is one transaction with its read-back: a failure after the insert leaves no initiative.
    let initiative = create_initiative(&ws, input).await?;

    Ok(json!({
        "slug": initiative.slug,
        "name": initiative.name,
        "url": initiative_url(&initiative.slug),
    }))
}
