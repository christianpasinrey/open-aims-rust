use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_client;
use crate::mcp::names::{has_words, listed, spelled};
use crate::mcp::validation::{Rules, confirmed, php_trim, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::User;
use crate::modules::clients::access::revoke;
use crate::modules::workspaces::mcp::resolve::require_admin;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Revoke a client contact's portal access: their account is disabled and signed out everywhere (their comments stay). Workspace owners and admins only. Two steps: a call without `confirm: true` changes NOTHING and says whose access would go — read it back to the user and ask; then call again with `confirm: true`. `client` is its id or words of its name or email; `contact` is the contact's email or words of their name (only active contacts of that client match).";

const RULES: Rules = &[
    ("client", "required|string|max:200"),
    ("contact", "required|string|max:255"),
    ("confirm", "sometimes|boolean"),
];

pub struct ClientsRevokeContact;

#[async_trait]
impl Tool for ClientsRevokeContact {
    fn name(&self) -> &'static str {
        "clients-revoke-contact"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "client": {"description": "Client id, or words of its name or email.", "type": "string"},
                "contact": {"description": "The contact's email, or words of their name.", "type": "string"},
                "confirm": {"description": "true only after the user confirmed what a first call without it read back.", "type": "boolean"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["client", "contact"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(clients_revoke_contact(ctx, &arguments)).await)
    }
}

async fn clients_revoke_contact(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let arguments = spelled(arguments, &["client"]);
    let args = validate(&ClientsRevokeContact, &arguments)?;
    let client = named_client(&ws, &text_of(&args, "client")).await?;
    let name = client.display_name();

    let contacts = User::query()
        .filter(User::client_id.eq(client.id) & User::disabled_at.is_null())
        .order_by(User::id)
        .get()
        .await?;
    let label = |contact: &User| format!("{} <{}>", contact.name, contact.email);
    let reference = text_of(&args, "contact");
    let reference = php_trim(&reference);
    let mut matches: Vec<&User> = contacts
        .iter()
        .filter(|contact| contact.email.eq_ignore_ascii_case(reference))
        .collect();
    if matches.is_empty() {
        matches = contacts
            .iter()
            .filter(|contact| has_words(&format!("{} {}", contact.name, contact.email), reference))
            .collect();
    }
    let contact = match matches.as_slice() {
        [contact] => (*contact).clone(),
        [] if contacts.is_empty() => {
            return Err(ToolError::message(laravel::lang::get!(
                "Nobody of “:client” has access to the portal.",
                client = name
            )));
        }
        [] => {
            return Err(ToolError::message(laravel::lang::get!(
                "No contact of “:client” matches “:text”. Contacts: :contacts.",
                client = name,
                text = reference,
                contacts = listed(contacts.iter().map(label))
            )));
        }
        several => {
            return Err(ToolError::message(laravel::lang::get!(
                "Several contacts match “:text”: :contacts. Repeat with the email of one.",
                text = reference,
                contacts = listed(several.iter().map(|contact| label(contact)))
            )));
        }
    };
    if !confirmed(&args) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing has changed. :contact, of “:client”, would lose their access to the portal: they would be signed out and could not come back in. Confirm it with the user and repeat with confirm: true.",
            contact = label(&contact),
            client = name
        )));
    }
    let summary = laravel::lang::get!(
        ":contact, of “:client”, no longer has access to the portal.",
        contact = label(&contact),
        client = name
    );
    let told = json!({ "name": contact.name, "email": contact.email });
    revoke(contact).await?;
    Ok(json!({ "summary": summary, "client": name, "contact": told, "revoked": true }))
}
