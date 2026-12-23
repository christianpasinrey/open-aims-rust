//! The fork's `WorkspaceInvite`: the page's invitation, in two steps because it sends a mail.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::members::workspace_member;
use super::resolve::require_admin;
use crate::core::workspace::InviteRole;
use crate::mcp::validation::{Rules, confirmed, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::workspaces::handlers::invitations::send_invitation;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Invite someone to the workspace by email, like the web invite form (workspace owners/admins only). It SENDS AN EMAIL with a join link valid for 3 days; inviting the same address again replaces the previous link. `role`: \"member\" (default), \"admin\" or \"guest\" (guests can read and comment but not delete). Two steps: a call without `confirm: true` sends NOTHING and says exactly who would get what — read it to the user, then repeat with `confirm: true`.";

const RULES: Rules = &[
    (
        "email",
        r"required|string|max:255|regex:/^\s*[^@\s]+@[^@\s]+\.[^@\s]+\s*$/",
    ),
    ("role", "nullable|in:admin,member,guest"),
    ("confirm", "sometimes|boolean"),
];

pub struct WorkspaceInvite;

#[async_trait]
impl Tool for WorkspaceInvite {
    fn name(&self) -> &'static str {
        "workspace-invite"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "email": { "description": "Email address to invite.", "type": "string" },
        "role": { "description": "Role on joining. Defaults to \"member\".", "enum": ["member", "admin", "guest"], "type": "string" },
        "confirm": { "description": "true only after the user confirmed what a first call without it read back. Sends the email.", "type": "boolean" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["email"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(workspace_invite(ctx, &arguments)).await)
    }
}

async fn workspace_invite(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let args = validate(&WorkspaceInvite, arguments)?;
    let email = php_trim(&args.get("email").map(php_string).unwrap_or_default()).to_ascii_lowercase();
    let role = args.get("role").map_or_else(|| "member".to_owned(), php_string);
    let invite_role = InviteRole::parse(&role).ok_or_else(|| ToolError::failed("the rule admits only these roles"))?;
    let workspace = ws.workspace().name.clone();

    if matches!(workspace_member(&ws, Some(&email), ctx.user.id).await?, Ok(Some(_))) {
        return Err(ToolError::message(laravel::lang::get!(
            ":email is already a member of “:workspace”. Nothing has been sent.",
            email = email,
            workspace = workspace
        )));
    }
    if !confirmed(&args) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has been sent. :email would get an email inviting them to “:workspace” as :role, with a link valid for 3 days (any earlier link stops working). Confirm it with the user and repeat with email: “:email”, role: “:role” and confirm: true.",
            email = email,
            workspace = workspace,
            role = role
        )));
    }
    let invitation = send_invitation(&ws, &email, invite_role).await?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "Invitation sent to :email to join “:workspace” as :role. It expires in 3 days.",
            email = email,
            workspace = workspace,
            role = role
        ),
        "invitation": {
            "email": invitation.email,
            "role": invitation.role,
            "expires_at": iso8601(&invitation.expires_at),
        },
    }))
}
