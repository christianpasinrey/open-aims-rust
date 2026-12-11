//! PHP's `InvitationInboxController`: the signed-in user's pending invitations, across workspaces,
//! and accepting or declining one by id. None of it needs a current workspace (the frontend polls the
//! list on every page, workspace or not).

use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::route_id;
use crate::core::workspace::{InvitationRef, accept_invitation, decline_invitation, pending_invitations};
use crate::models::{User, php_date};

/// `GET /invitations/pending`. Only for a verified email, and an address is compared as PHP's
/// `strtolower` does (both stricter or different from PHP's SQL: `docs/framework-notes.md`).
pub async fn pending(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    let data = pending_invitations(user.id)
        .await?
        .into_iter()
        .map(|invitation| {
            json!({
                "id": invitation.id,
                "role": invitation.role,
                "expires_at": php_date::iso8601(&invitation.expires_at),
                "workspace": invitation.workspace,
                "invited_by": invitation.invited_by.map(|name| json!({ "name": name })),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(json!({ "data": data })))
}

/// `POST /invitations/{id}/accept`. The session's workspace does not change (PHP only goes `back()`).
pub async fn accept(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Redirect> {
    accept_invitation(InvitationRef::Id(route_id(&id)?), user.id).await?;

    Ok(Redirect::back())
}

/// `POST /invitations/{id}/decline`.
pub async fn decline(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<String>,
) -> laravel::Result<Redirect> {
    decline_invitation(InvitationRef::Id(route_id(&id)?), user.id).await?;

    Ok(Redirect::back())
}
