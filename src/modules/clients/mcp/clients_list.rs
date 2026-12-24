use async_trait::async_trait;
use serde_json::{Value, json};

use std::collections::HashMap;

use super::named::is_named;
use super::present::status;
use crate::mcp::validation::{Rules, php_bool, php_trim, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::clients::models::{Client, ClientTeam};
use crate::modules::offers::models::Offer;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List the clients and leads (people or companies the team works or may work for): name, type, status (lead, cliente, archivado), email, contact, their projects and teams, and how many offers (presupuestos) they have. `query` narrows by words of the name or email, accents ignored. Starts with a short `summary` to read aloud. Use offers-list / plan-get with the client name for their offers and development plan.";

const RULES: Rules = &[
    ("query", "nullable|string|max:200"),
    ("include_archived", "nullable|boolean"),
];

pub struct ClientsList;

#[async_trait]
impl Tool for ClientsList {
    fn name(&self) -> &'static str {
        "clients-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "query": {"description": "Words of the client name or email (accents and case ignored).", "type": "string"},
                "include_archived": {"description": "Also list archived clients (default false).", "type": "boolean"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(clients_list(ctx, &arguments)).await)
    }
}

/// The clients the summary names.
const SPOKEN: usize = 8;

async fn clients_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&ClientsList, arguments)?;
    let query = text_of(&args, "query");
    let query = php_trim(&query);
    let archived_too = args.get("include_archived").is_some_and(php_bool);

    let mut clients = ws.query::<Client>().order_by(Client::id).get().await?;
    clients.retain(|client| {
        (archived_too || client.archived_at.is_none()) && (query.is_empty() || is_named(client, query))
    });
    clients.sort_by_cached_key(|client| crate::core::text::slug(&client.display_name()));

    let mut projects: HashMap<u64, Vec<String>> = HashMap::new();
    for project in ws
        .query::<Project>()
        .filter(Project::client_id.is_not_null())
        .order_by(Project::name)
        .get()
        .await?
    {
        projects
            .entry(project.client_id.unwrap_or_default())
            .or_default()
            .push(project.name);
    }
    let keys = ws.query::<Team>().order_by(Team::key).get().await?;
    let links = ws.query::<ClientTeam>().get().await?;
    let mut offers: HashMap<u64, u64> = HashMap::new();
    for client in ws.query::<Offer>().pluck(Offer::client_id).await? {
        *offers.entry(client).or_default() += 1;
    }

    let mut spoken = Vec::new();
    let rows: Vec<Value> = clients
        .iter()
        .map(|client| {
            let projects = projects.remove(&client.id).unwrap_or_default();
            let teams: Vec<&str> = keys
                .iter()
                .filter(|team| {
                    links
                        .iter()
                        .any(|link| link.client_id == client.id && link.team_id == team.id)
                })
                .map(|team| team.key.as_str())
                .collect();
            let name = client.display_name();
            spoken.push(match projects.len() {
                0 => name.clone(),
                count => format!(
                    "{name} ({})",
                    laravel::lang::choice!(count, ":count project", ":count projects")
                ),
            });
            json!({
                "id": client.id,
                "name": name,
                "type": client.kind,
                "status": status(client),
                "email": client.email,
                "phone": client.phone,
                "contact_name": client.contact_name,
                "archived": client.archived_at.is_some(),
                "teams": teams,
                "projects": projects,
                "offers": offers.get(&client.id).copied().unwrap_or_default(),
            })
        })
        .collect();

    let summary = if rows.is_empty() && query.is_empty() {
        laravel::lang::get!("There are no clients yet.")
    } else if rows.is_empty() {
        laravel::lang::get!("No client matches “:text”.", text = query)
    } else {
        let more = rows.len().saturating_sub(SPOKEN);
        spoken.truncate(SPOKEN);
        let mut names = spoken.join(", ");
        if more > 0 {
            names = laravel::lang::get!(":names and :count more", names = names, count = more);
        }
        format!(
            "{}: {names}.",
            laravel::lang::choice!(rows.len(), ":count client", ":count clients")
        )
    };
    Ok(json!({ "summary": summary, "count": rows.len(), "clients": rows }))
}
