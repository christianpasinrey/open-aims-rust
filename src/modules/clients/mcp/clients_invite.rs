use async_trait::async_trait;
use serde_json::{Value, json};

use super::fields::check_email;
use super::named::named_client;
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, confirmed, php_trim, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::access::{INVITATION_DAYS, ensure_invitable, invite};
use crate::modules::workspaces::mcp::resolve::require_admin;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Invite a person into a client's portal (read-only view of the client's projects, tasks and offers, where they comment and accept or reject offer packages). Sends an EMAIL with a link valid for 7 days. Workspace owners and admins only. Outward, so two steps: a call without `confirm: true` sends NOTHING and says who would be invited to which client — read it back to the user and ask; then call again with `confirm: true`. An email that already has an account (staff or another client) is refused. `client` is its id or words of its name or email.";

const RULES: Rules = &[
    ("client", "required|string|max:200"),
    ("email", "required|string|max:255"),
    ("confirm", "sometimes|boolean"),
];

pub struct ClientsInvite;

#[async_trait]
impl Tool for ClientsInvite {
    fn name(&self) -> &'static str {
        "clients-invite"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "client": {"description": "Client id, or words of its name or email.", "type": "string"},
                "email": {"description": "Address of the person to invite.", "type": "string"},
                "confirm": {"description": "true only after the user confirmed what a first call without it read back.", "type": "boolean"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["client", "email"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(clients_invite(ctx, &arguments)).await)
    }
}

async fn clients_invite(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let arguments = spelled(arguments, &["client"]);
    let args = validate(&ClientsInvite, &arguments)?;
    let client = named_client(&ws, &text_of(&args, "client")).await?;
    let email = php_trim(&text_of(&args, "email")).to_lowercase();
    check_email(&email).await?;
    ensure_invitable(&email).await.map_err(ToolError::refusal)?;

    let name = client.display_name();
    if !confirmed(&args) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been sent. :email would get an email inviting them to the portal of “:client” (the link lasts :days days; they would see its projects, tasks and offers). Confirm it with the user and repeat with confirm: true.",
            email = email,
            client = name,
            days = INVITATION_DAYS
        )));
    }
    invite(&ws, &client, &email).await.map_err(ToolError::refusal)?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "Invitation to the portal of “:client” sent to :email. The link lasts :days days.",
            client = name,
            email = email,
            days = INVITATION_DAYS
        ),
        "client": name,
        "email": email,
        "expires_in_days": INVITATION_DAYS,
    }))
}
