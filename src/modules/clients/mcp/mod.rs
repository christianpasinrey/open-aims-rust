//! The client tools of the AIMS MCP server, from HaTRuM's fork. They call the functions the pages call.

mod clients_create;
mod clients_invite;
mod clients_list;
mod clients_revoke_contact;
mod clients_update;
mod fields;
pub(crate) mod named;
mod present;

use crate::mcp::Tool;

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(clients_list::ClientsList),
        Box::new(clients_create::ClientsCreate),
        Box::new(clients_update::ClientsUpdate),
        Box::new(clients_invite::ClientsInvite),
        Box::new(clients_revoke_contact::ClientsRevokeContact),
    ]
}
