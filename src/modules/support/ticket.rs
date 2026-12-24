use serde_json::{Value, json};

use super::models::{SupportTicket, SupportTicketFile};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;

/// The `support_ticket` prop of an issue's page, `None` for an issue the team wrote.
pub(crate) async fn present(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Option<Value>> {
    let Some(ticket) = ws
        .query::<SupportTicket>()
        .filter(SupportTicket::issue_id.eq(issue.id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let files = ws
        .query::<SupportTicketFile>()
        .filter(SupportTicketFile::support_ticket_id.eq(ticket.id))
        .order_by(SupportTicketFile::id)
        .get()
        .await?;
    Ok(Some(json!({
        "kind": ticket.kind,
        "reporter_name": ticket.reporter_name,
        "reporter_email": ticket.reporter_email,
        "reporter_external_id": ticket.reporter_external_id,
        "verified": ticket.verified,
        "page_url": ticket.page_url,
        "user_agent": ticket.user_agent,
        "app_version": ticket.app_version,
        "viewport": ticket.viewport,
        "files": files.iter().map(|file| json!({
            "id": file.id,
            "name": file.original_name,
            "url": format!("/support/files/{}", file.id),
        })).collect::<Vec<_>>(),
    })))
}
