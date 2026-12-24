use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};

use super::models::Client;
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::projects::models::Project;

pub async fn index(ws: CurrentWorkspace) -> laravel::Result<Page> {
    let mut clients = ws.query::<Client>().order_by(Client::id).get().await?;
    clients.sort_by_cached_key(|client| client.display_name().to_lowercase());
    let ids: Vec<u64> = clients.iter().map(|client| client.id).collect();

    let projects: HashMap<Option<u64>, u64> = ws
        .count_by::<Project, _>(Project::client_id.is_in(ids.clone()), Project::client_id, None, None)
        .await?
        .into_iter()
        .collect();
    let mut contacts: HashMap<Option<u64>, u64> = HashMap::new();
    for client_id in User::query()
        .filter(User::client_id.is_in(ids))
        .pluck(User::client_id)
        .await?
    {
        *contacts.entry(client_id).or_default() += 1;
    }

    let rows: Vec<Value> = clients
        .iter()
        .map(|client| {
            json!({
                "id": client.id,
                "type": client.kind,
                "name": client.display_name(),
                "email": client.email,
                "tax_id": client.tax_id,
                "projects_count": projects.get(&Some(client.id)).copied().unwrap_or_default(),
                "contacts_count": contacts.get(&Some(client.id)).copied().unwrap_or_default(),
                "archived": client.archived_at.is_some(),
            })
        })
        .collect();

    Ok(inertia::render(
        "clients/Index",
        props! { clients => rows, can_manage => ws.is_editor() },
    ))
}
