//! The fork's `WorkspaceRequests`: who asked to join, and the page's answer to them, in two steps because it sends a mail.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::resolve::require_admin;
use crate::mcp::names::listed;
use crate::mcp::validation::{Rules, confirmed, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::workspaces::handlers::join_requests::decide_request;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::models::WorkspaceJoinRequest;
use std::collections::HashMap;

const DESCRIPTION: &str = "Pending requests to join the workspace (workspace owners/admins only, like the web). `action`: \"list\" shows who asked; \"approve\" makes the person a member; \"reject\" turns them down. Pick the request by the requester's `email`. Approving or rejecting EMAILS the requester, so it takes two steps: a call without `confirm: true` changes and sends NOTHING and says what would happen — read it to the user, then repeat with `confirm: true`.";

const RULES: Rules = &[
    ("action", "required|in:list,approve,reject"),
    ("email", "nullable|string|max:255"),
    ("confirm", "sometimes|boolean"),
];

pub struct WorkspaceRequests;

#[async_trait]
impl Tool for WorkspaceRequests {
    fn name(&self) -> &'static str {
        "workspace-requests"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "action": { "description": "\"list\", \"approve\" or \"reject\".", "enum": ["list", "approve", "reject"], "type": "string" },
        "email": { "description": "approve/reject: the requester's email (from \"list\").", "type": "string" },
        "confirm": { "description": "true only after the user confirmed what a first call without it read back. Sends the email.", "type": "boolean" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["action"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(workspace_requests(ctx, &arguments)).await)
    }
}

async fn workspace_requests(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let args = validate(&WorkspaceRequests, arguments)?;
    let workspace = ws.workspace().name.clone();
    let requests = ws
        .query::<WorkspaceJoinRequest>()
        .filter(WorkspaceJoinRequest::status.eq("pending"))
        .order_by(WorkspaceJoinRequest::id)
        .get()
        .await?;
    // They are not members yet, so they are read by the ids of the requests to this workspace.
    let people: HashMap<u64, User> = User::query()
        .filter(User::id.is_in(requests.iter().map(|request| request.user_id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|user| (user.id, user))
        .collect();
    let pending: Vec<(&WorkspaceJoinRequest, &User)> = requests
        .iter()
        .filter_map(|request| Some((request, people.get(&request.user_id)?)))
        .collect();

    let action = args.get("action").map(php_string).unwrap_or_default();
    if action == "list" {
        return Ok(json!({
            "summary": laravel::lang::get!(
                "Pending requests to join “:workspace”: :count.",
                workspace = workspace,
                count = pending.len()
            ),
            "requests": pending.iter().map(|(request, user)| json!({
                "name": user.name,
                "email": user.email,
                "message": request.message,
                "requested_at": request.created_at.as_ref().map(iso8601),
            })).collect::<Vec<_>>(),
        }));
    }

    let email = args.get("email").map(php_string).unwrap_or_default();
    let email = php_trim(&email).to_lowercase();
    let Some((request, user)) = pending.iter().find(|(_, user)| user.email.to_lowercase() == email) else {
        return Err(ToolError::message(laravel::lang::get!(
            "There is no pending request from “:email”. Pending: :pending. Nothing has changed.",
            email = email,
            pending = listed(pending.iter().map(|(_, user)| user.email.clone()))
        )));
    };
    let approve = action == "approve";
    let person = format!("{} <{}>", user.name, user.email);
    if !confirmed(&args) {
        let what = if approve {
            laravel::lang::get!(
                ":person would become a member of “:workspace”",
                person = person,
                workspace = workspace
            )
        } else {
            laravel::lang::get!("The request of :person would be rejected", person = person)
        };
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has changed and nothing has been sent. :what, and an email would tell them. Confirm it with the user and repeat with action: “:action”, email: “:email” and confirm: true.",
            what = what,
            action = action,
            email = email
        )));
    }
    decide_request(&ws, request, approve).await?;
    Ok(json!({
        "summary": if approve {
            laravel::lang::get!(":person is now a member of “:workspace”. An email tells them.", person = person, workspace = workspace)
        } else {
            laravel::lang::get!("Request of :person rejected. An email tells them.", person = person)
        },
        "email": user.email,
        "status": if approve { "approved" } else { "rejected" },
    }))
}
