//! PHP's `InvitationWriteController`: an owner or admin invites an email address.

use laravel::prelude::*;
use laravel::{db, mail};

use super::{door_if_any, is_admin};
use crate::core::workspace::{CurrentWorkspace, InviteRole};
use crate::modules::workspaces::mails::WorkspaceInvitationMail;
use crate::modules::workspaces::models::WorkspaceInvitation;

const ONLY_ADMINS: &str = "Only owners or admins can invite.";

#[laravel::input]
#[validate(authenticated)]
struct SendInvitation {
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, one_of(["admin", "member", "guest"]))]
    role: String,
}

/// `POST /workspace/invitations`. The role is checked before the body, as PHP does; the door checks
/// it again. Re-inviting an address re-issues its invitation (a new token, which kills the old
/// link) and sends the mail again.
pub async fn store(ws: Result<CurrentWorkspace, laravel::Error>, request: Request) -> laravel::Result<Redirect> {
    let ws = door_if_any(ws)?.ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("No active workspace.")))?;
    if !is_admin(&ws) {
        return Err(laravel::abort_with(403, laravel::lang::get!(ONLY_ADMINS)));
    }
    let form: SendInvitation = request.validate().await?;
    let role = InviteRole::parse(&form.role).expect("the rule admits only these roles");

    send_invitation(&ws, &form.email, role).await?;

    Ok(Redirect::back())
}

/// Issues the invitation, or a new link for the one the address has, and queues its mail.
pub(crate) async fn send_invitation(
    ws: &CurrentWorkspace,
    email: &str,
    role: InviteRole,
) -> laravel::Result<WorkspaceInvitation> {
    // Two invites of one new address lock the same empty range and then insert, so they can
    // deadlock: the request's own transaction is the root the framework retries (the door's is a
    // savepoint inside it), and the second run re-issues the winner's invitation.
    let invited = db::transaction_with_attempts(3, async |_| ws.invite(email, role).await).await?;
    mail::to(invited.invitation.email.as_str())
        .queue(WorkspaceInvitationMail {
            token: invited.token,
            workspace_name: invited.workspace_name,
            inviter_name: invited.inviter_name,
            email: invited.invitation.email.clone(),
            expires_at: invited.invitation.expires_at,
        })
        .await?;

    Ok(invited.invitation)
}
