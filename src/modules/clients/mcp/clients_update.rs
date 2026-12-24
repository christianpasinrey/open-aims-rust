use async_trait::async_trait;
use serde_json::{Value, json};

use laravel::db;

use super::fields::{ClientFields, projects, teams};
use super::named::named_client;
use super::present::{ARCHIVED, told};
use crate::mcp::names::{listed, spelled};
use crate::mcp::validation::{Rules, text_of, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::models::ClientTeam;
use crate::modules::clients::projects::{assign, unassign};
use crate::modules::clients::write::unless_email_taken;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Change a client or lead. `client` is its id, or words of its name or email (several matches are an error that lists them; nothing is guessed). Only the fields you pass change. `status`: lead, cliente or archivado (archivado hides it from clients-list and closes the portal to its contacts; lead or cliente brings it back). Links are explicit: add_projects / remove_projects (slug or name) and add_teams / remove_teams (key such as LAM). A project that belongs to another client is refused. Returns the client and a short `summary`.";

const RULES: Rules = &[
    ("client", "required|string|max:200"),
    ("name", "nullable|string|max:200"),
    ("type", "nullable|string|in:persona,empresa"),
    ("status", "nullable|string|in:lead,cliente,archivado"),
    ("email", "nullable|string|max:255"),
    ("phone", "nullable|string|max:32"),
    ("contact_name", "nullable|string|max:200"),
    ("tax_id", "nullable|string|max:32"),
    ("notes", "nullable|string|max:5000"),
    ("add_projects", "nullable|array|max:50"),
    ("add_projects.*", "string|max:200"),
    ("remove_projects", "nullable|array|max:50"),
    ("remove_projects.*", "string|max:200"),
    ("add_teams", "nullable|array|max:50"),
    ("add_teams.*", "string|max:200"),
    ("remove_teams", "nullable|array|max:50"),
    ("remove_teams.*", "string|max:200"),
];

pub struct ClientsUpdate;

#[async_trait]
impl Tool for ClientsUpdate {
    fn name(&self) -> &'static str {
        "clients-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "client": {"description": "Client id, or words of its name or email.", "type": "string"},
                "name": {"description": "New full name (persona) or company name (empresa).", "type": "string"},
                "type": {"enum": ["persona", "empresa"], "type": "string"},
                "status": {"enum": ["lead", "cliente", "archivado"], "type": "string"},
                "email": {"description": "Required to make it (or keep it) a cliente.", "type": "string"},
                "phone": {"type": "string"},
                "contact_name": {"description": "Contact person, for companies.", "type": "string"},
                "tax_id": {"description": "NIF/CIF.", "type": "string"},
                "notes": {"type": "string"},
                "add_projects": {"description": "Projects to link, by slug or name.", "items": {"type": "string"}, "type": "array"},
                "remove_projects": {"description": "Projects to unlink.", "items": {"type": "string"}, "type": "array"},
                "add_teams": {"description": "Teams to link, by key (LAM, JAN) or name.", "items": {"type": "string"}, "type": "array"},
                "remove_teams": {"description": "Teams to unlink.", "items": {"type": "string"}, "type": "array"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["client"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(clients_update(ctx, &arguments)).await)
    }
}

async fn clients_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let arguments = spelled(arguments, &["client"]);
    let args = validate(&ClientsUpdate, &arguments)?;
    let client = named_client(&ws, &text_of(&args, "client")).await?;
    let (added, removed) = (
        projects(&ws, &args, "add_projects").await?,
        projects(&ws, &args, "remove_projects").await?,
    );
    let (teams_added, teams_removed) = (
        teams(&ws, &args, "add_teams").await?,
        teams(&ws, &args, "remove_teams").await?,
    );
    let foreign: Vec<String> = removed
        .iter()
        .filter(|project| project.client_id != Some(client.id))
        .map(|project| project.name.clone())
        .collect();
    if !foreign.is_empty() {
        return Err(ToolError::message(laravel::lang::get!(
            "Not linked to :client: :projects.",
            client = client.display_name(),
            projects = listed(foreign)
        )));
    }

    let name = client.display_name();
    let text = |name: &str, now: Option<String>| args.present(name).map_or(now, text_or_null);
    let mut fields = ClientFields {
        kind: args.get("type").and_then(text_or_null).unwrap_or(client.kind.clone()),
        status: client.status.clone(),
        first_name: client.first_name.clone(),
        last_name: client.last_name.clone(),
        company_name: client.company_name.clone(),
        contact_name: text("contact_name", client.contact_name.clone()),
        tax_id: text("tax_id", client.tax_id.clone()),
        email: text("email", client.email.clone()),
        phone: text("phone", client.phone.clone()),
        notes: text("notes", client.notes.clone()),
        archived_at: client.archived_at,
    };
    let renamed = args.get("name").and_then(text_or_null);
    if renamed.is_some() || fields.kind != client.kind {
        fields.named(&renamed.unwrap_or(name));
    }
    match args.get("status").and_then(text_or_null) {
        Some(status) if status == ARCHIVED => {
            fields.archived_at = fields.archived_at.or_else(|| Some(laravel::now().into()));
        }
        Some(status) => {
            fields.status = status;
            fields.archived_at = None;
        }
        None => {}
    }
    fields.check().await?;

    db::transaction(async |_| {
        unless_email_taken(ws.update(&client, fields).await)?;
        for project in &removed {
            unassign(&ws, project, &client).await?;
        }
        for project in &added {
            assign(&ws, project, &client).await?;
        }
        ws.pivot(ClientTeam::client_id, client.id, ClientTeam::team_id)
            .attach(&teams_added)
            .await?;
        ws.pivot(ClientTeam::client_id, client.id, ClientTeam::team_id)
            .detach(&teams_removed)
            .await?;
        Ok(())
    })
    .await
    .map_err(ToolError::refusal)?;

    let client = told(&ws, &client).await?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "“:name” updated (:status):links.",
            name = client.name,
            status = client.status,
            links = client.links()
        ),
        "client": client,
    }))
}
