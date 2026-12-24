//! The client a call names: its id, or words of its name or email. Never a guess.

use std::collections::HashMap;

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::names::{has_words, listed};
use crate::mcp::validation::php_trim;
use crate::modules::clients::models::Client;

pub(crate) async fn clients(ws: &CurrentWorkspace) -> laravel::Result<HashMap<u64, Client>> {
    let clients = ws.query::<Client>().get().await?;
    Ok(clients.into_iter().map(|client| (client.id, client)).collect())
}

pub(super) fn is_named(client: &Client, words: &str) -> bool {
    let email = client.email.as_deref().unwrap_or_default();
    has_words(&format!("{} {email}", client.display_name()), words)
}

/// An archived client only when no other fits.
pub(crate) async fn named_client(ws: &CurrentWorkspace, reference: &str) -> Result<Client, ToolError> {
    let reference = php_trim(reference);
    let all = ws.query::<Client>().order_by(Client::id).get().await?;
    if let Some(client) = all.iter().find(|client| client.id.to_string() == reference) {
        return Ok(client.clone());
    }
    let matches: Vec<&Client> = all.iter().filter(|client| is_named(client, reference)).collect();
    let active: Vec<&Client> = matches
        .iter()
        .copied()
        .filter(|client| client.archived_at.is_none())
        .collect();
    match if active.is_empty() { matches } else { active }.as_slice() {
        [client] => Ok((*client).clone()),
        [] => Err(ToolError::message(laravel::lang::get!(
            "No client matches “:text”. Use clients-list to see their names.",
            text = reference
        ))),
        several => Err(ToolError::message(laravel::lang::get!(
            "Several clients match “:text”: :candidates. Which one?",
            text = reference,
            candidates = listed(
                several
                    .iter()
                    .map(|client| format!("{} (id {})", client.display_name(), client.id))
            )
        ))),
    }
}
