use super::models::Client;
use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;

pub const NOT_ALLOWED: &str = "Guests cannot manage clients.";
pub const ONLY_ADMINS: &str = "Only owners or admins can give or remove portal access.";

/// The client `{client}` names; another workspace's answers like one that does not exist.
pub async fn client_by_id(ws: &CurrentWorkspace, raw: &str) -> laravel::Result<Client> {
    let client = match route_id_or_404(raw)? {
        Some(id) => ws.query::<Client>().filter(Client::id.eq(id)).first().await?,
        None => None,
    };
    client.ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Client not found.")))
}
