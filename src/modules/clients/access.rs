//! Who of a client enters the portal: inviting an address and taking a contact's access away.

use laravel::model::{Fill, update};
use laravel::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use laravel::validation::invalid;
use laravel::{db, mail};

use super::lookup::{ONLY_ADMINS, client_by_id};
use super::mails::ClientInvitationMail;
use super::models::{Client, ClientInvitation};
use crate::actions::password_broker;
use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::http::toast;
use crate::models::User;
use crate::oauth::tokens;

pub(super) const INVITATION_DAYS: i64 = 7;

#[laravel::input]
#[validate(authenticated)]
struct InviteContact {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
}

#[derive(Fill)]
#[fills(ClientInvitation)]
struct NewInvitation {
    client_id: u64,
    email: String,
    token_hash: String,
    invited_by_user_id: Option<u64>,
    expires_at: Timestamp,
}

pub async fn store(
    ws: CurrentWorkspace,
    Params(client): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let client = client_by_id(&ws, &client).await?;
    ws.require_admin(ONLY_ADMINS)?;
    let form: InviteContact = request.validate().await?;
    invite(&ws, &client, &form.email).await?;
    toast::success(laravel::lang::get!("Invitation sent to :email.", email = form.email))?;

    Ok(Redirect::back())
}

pub async fn destroy(
    ws: CurrentWorkspace,
    Params((client, user)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    let client = client_by_id(&ws, &client).await?;
    ws.require_admin(ONLY_ADMINS)?;
    let contact = match route_id_or_404(&user)? {
        Some(id) => {
            User::query()
                .filter(User::id.eq(id) & User::client_id.eq(client.id))
                .first()
                .await?
        }
        None => None,
    };
    let contact = contact.ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Contact not found.")))?;
    revoke(contact).await?;
    toast::success(laravel::lang::get!("Portal access removed."))?;

    Ok(Redirect::back())
}

/// An address with an account is refused: an account of the team, or of another client, never becomes
/// this client's contact.
pub(super) async fn ensure_invitable(email: &str) -> laravel::Result<()> {
    if User::query().filter(User::email.eq(email)).exists().await? {
        invalid!(email => laravel::lang::get!(
            "There is already an account with that email; use another address for the portal."
        ));
    }
    Ok(())
}

/// Mails an invitation to the client's portal.
pub(crate) async fn invite(ws: &CurrentWorkspace, client: &Client, email: &str) -> laravel::Result<()> {
    ensure_invitable(email).await?;
    // One link per address: an older one would let a contact back in after their access is removed.
    for older in ws
        .query::<ClientInvitation>()
        .filter(ClientInvitation::client_id.eq(client.id) & ClientInvitation::email.eq(email))
        .filter(ClientInvitation::accepted_at.is_null())
        .get()
        .await?
    {
        ws.force_delete(&older).await?;
    }
    let token = laravel::str::random(48);
    let expires_at = laravel::now().timestamp() + SignedDuration::from_hours(24 * INVITATION_DAYS);
    let invitation = ws
        .create(NewInvitation {
            client_id: client.id,
            email: email.to_owned(),
            token_hash: tokens::hash(&token),
            invited_by_user_id: Some(ws.user_id()),
            expires_at,
        })
        .await?;
    let inviter_name = User::find(ws.user_id())
        .await?
        .map(|user| user.name)
        .unwrap_or_default();
    mail::to(invitation.email.as_str())
        .queue(ClientInvitationMail {
            token,
            client_name: client.display_name(),
            workspace_name: ws.workspace().name.clone(),
            inviter_name,
            expires_at,
        })
        .await
}

/// Ends every access of a contact: their tokens and remember cookies now, and their sessions at the
/// next request, which `confine_clients` refuses to a disabled account.
pub(crate) async fn revoke(mut contact: User) -> laravel::Result<()> {
    db::transaction(async |_| {
        password_broker::revoke_access(&contact).await?;
        update!(contact {
            disabled_at: laravel::now(),
            remember_token: laravel::str::random(60)
        })
        .await
    })
    .await
}
