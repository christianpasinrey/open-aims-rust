use async_trait::async_trait;
use serde_json::{Value, json};

use laravel::db;

use super::fields::{CLIENT, ClientFields, LEAD, projects, teams};
use super::present::told;
use crate::mcp::validation::{Rules, text_of, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::models::{ClientTeam, PERSON};
use crate::modules::clients::projects::assign;
use crate::modules::clients::write::unless_email_taken;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Create a client or a lead (a person or company the team works or may work for). `name` is the person's full name or the company name; `status` is lead or cliente (default cliente). `email` is required for a cliente, optional for a lead. Link it to projects (slug or name) and teams (key such as LAM, JAN). A project belongs to one client: one that already has another client is refused, never taken over. Returns the client and a short `summary` to read aloud. Check clients-list first to avoid duplicates; change an existing one with clients-update.";

const RULES: Rules = &[
    ("name", "required|string|max:200"),
    ("type", "nullable|string|in:persona,empresa"),
    ("status", "nullable|string|in:lead,cliente"),
    ("email", "nullable|string|max:255"),
    ("phone", "nullable|string|max:32"),
    ("contact_name", "nullable|string|max:200"),
    ("tax_id", "nullable|string|max:32"),
    ("notes", "nullable|string|max:5000"),
    ("projects", "nullable|array|max:50"),
    ("projects.*", "string|max:200"),
    ("teams", "nullable|array|max:50"),
    ("teams.*", "string|max:100"),
];

pub struct ClientsCreate;

#[async_trait]
impl Tool for ClientsCreate {
    fn name(&self) -> &'static str {
        "clients-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "name": {"description": "Full name of the person, or the company name.", "type": "string"},
                "type": {"enum": ["persona", "empresa"], "description": "Default persona.", "type": "string"},
                "status": {"enum": ["lead", "cliente"], "description": "Default cliente.", "type": "string"},
                "email": {"description": "Required for a cliente; optional for a lead. Unique in the workspace.", "type": "string"},
                "phone": {"type": "string"},
                "contact_name": {"description": "Contact person, for companies (ignored for a persona).", "type": "string"},
                "tax_id": {"description": "NIF/CIF.", "type": "string"},
                "notes": {"type": "string"},
                "projects": {"description": "Projects to link, by slug or name.", "items": {"type": "string"}, "type": "array"},
                "teams": {"description": "Teams to link, by key (LAM, JAN) or name.", "items": {"type": "string"}, "type": "array"},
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
        ToolError::output(Box::pin(clients_create(ctx, &arguments)).await)
    }
}

async fn clients_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&ClientsCreate, arguments)?;
    let projects = projects(&ws, &args, "projects").await?;
    let teams = teams(&ws, &args, "teams").await?;

    let text = |name: &str| args.get(name).and_then(text_or_null);
    let mut fields = ClientFields {
        kind: text("type").unwrap_or_else(|| PERSON.to_owned()),
        status: text("status").unwrap_or_else(|| CLIENT.to_owned()),
        first_name: None,
        last_name: None,
        company_name: None,
        contact_name: text("contact_name"),
        tax_id: text("tax_id"),
        email: text("email"),
        phone: text("phone"),
        notes: text("notes"),
        archived_at: None,
    };
    fields.named(&text_of(&args, "name"));
    fields.check().await?;

    let client = db::transaction(async |_| {
        let client = unless_email_taken(ws.create(fields).await)?;
        for project in &projects {
            assign(&ws, project, &client).await?;
        }
        ws.pivot(ClientTeam::client_id, client.id, ClientTeam::team_id)
            .attach(&teams)
            .await?;
        Ok(client)
    })
    .await
    .map_err(ToolError::refusal)?;

    let client = told(&ws, &client).await?;
    let links = client.links();
    let summary = if client.status == LEAD {
        laravel::lang::get!("Lead “:name” created:links.", name = client.name, links = links)
    } else {
        laravel::lang::get!("Client “:name” created:links.", name = client.name, links = links)
    };
    Ok(json!({ "summary": summary, "client": client }))
}
