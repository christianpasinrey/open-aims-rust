use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::lookup::client_by_id;
use super::models::ClientInvitation;
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::projects::models::Project;

pub async fn show(ws: CurrentWorkspace, Params(client): Params<String>) -> laravel::Result<Page> {
    let client = client_by_id(&ws, &client).await?;
    let projects = ws.query::<Project>().order_by(Project::name).get().await?;
    let of = |owner: Option<u64>| -> Vec<Value> {
        projects
            .iter()
            .filter(|project| project.client_id == owner)
            .map(|project| {
                json!({
                    "id": project.id,
                    "name": project.name,
                    "slug": project.slug,
                    "color": project.color,
                    "icon": project.icon,
                })
            })
            .collect()
    };
    let contacts = User::query()
        .filter(User::client_id.eq(client.id) & User::disabled_at.is_null())
        .order_by(User::name)
        .get()
        .await?;
    let invitations = ws
        .query::<ClientInvitation>()
        .filter(ClientInvitation::client_id.eq(client.id) & ClientInvitation::accepted_at.is_null())
        .filter(ClientInvitation::expires_at.gt(laravel::now().timestamp()))
        .order_by(ClientInvitation::id.desc())
        .get()
        .await?;
    let person = |user: &User| json!({ "id": user.id, "name": user.name, "email": user.email });
    let invited = |invitation: &ClientInvitation| {
        json!({
            "id": invitation.id,
            "email": invitation.email,
            "expires_at": iso8601(&invitation.expires_at),
        })
    };

    Ok(inertia::render(
        "clients/Show",
        props! {
            client => json!({
                "id": client.id,
                "type": client.kind,
                "name": client.display_name(),
                "first_name": client.first_name,
                "last_name": client.last_name,
                "company_name": client.company_name,
                "tax_id": client.tax_id,
                "email": client.email,
                "phone": client.phone,
                "notes": client.notes,
                "archived": client.archived_at.is_some(),
            }),
            projects => of(Some(client.id)),
            available_projects => of(None),
            contacts => contacts.iter().map(person).collect::<Vec<_>>(),
            invitations => invitations.iter().map(invited).collect::<Vec<_>>(),
            can_manage => ws.is_editor(),
            can_invite => ws.is_admin(),
        },
    ))
}
