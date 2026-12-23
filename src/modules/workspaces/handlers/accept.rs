//! PHP's `InvitationAcceptController`: the page behind an invitation link, and accepting it.
//!
//! This is the only place in the app where an account is created over HTTP. The link proves the
//! mailbox, so the new account's email is the invitation's, never a form field.

use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::http::{HeaderValue, header};
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::core::workspace::{
    self, CurrentWorkspace, InvitationError, InvitationPreview, InvitationRef, accept_invitation, invitation_preview,
};
use crate::http::handlers::auth as login;
use crate::leaked_password::NotLeaked;
use crate::models::User;
use crate::modules::issues::handlers as issues;

/// PHP's `where('token', '[A-Za-z0-9]{64}')`: any other token is no route at all.
fn route_token(token: &str) -> laravel::Result<()> {
    if token.len() == 64 && token.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}

/// `GET /invite/{token}`: what the link's holder may know of the invitation (the invited address,
/// the workspace's name, and whether that address already has an account), or that it is no good.
pub async fn show(Params(token): Params<String>) -> laravel::Result<Response> {
    route_token(&token)?;
    let page = match invitation_preview(&token).await? {
        None => inertia::render("auth/AcceptInvitation", props! { valid => false }),
        Some(preview) => inertia::render(
            "auth/AcceptInvitation",
            props! {
                valid => true,
                token => token,
                email => preview.email,
                workspaceName => preview.workspace_name,
                accountExists => preview.account_exists,
            },
        ),
    };

    let mut response = Response::new(page);
    // The token is in this page's path: keep it out of the `Referer` of any other origin.
    response
        .headers_mut()
        .insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    Ok(response)
}

/// What the page's form sends for a new account. The email is not here: any `email` posted is ignored.
#[laravel::input]
#[validate(anyone)]
struct NewAccount {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(bail, required, password, NotLeaked, confirmed)]
    password: Password,
    #[serde(default)]
    password_confirmation: Option<Password>,
}

/// `POST /invite/{token}`. An invitation to an address that has no account creates it (name and
/// password from the form, the email from the invitation, already verified, since the link proved the
/// mailbox) and signs the new user in. An address that has an account must sign in first: this page
/// never sets a password on an existing account.
pub async fn store(auth: Auth<User>, Params(token): Params<String>, request: Request) -> laravel::Result<Response> {
    route_token(&token)?;
    let Some(preview) = invitation_preview(&token).await? else {
        return Ok(invalid_invitation());
    };

    let joined = if preview.account_exists {
        join_as_the_invited_user(&auth, &token, &preview).await?
    } else {
        create_account(&auth, &request, &token, &preview).await?
    };

    match joined {
        Joined::To(door) => {
            request.session()?.put(workspace::SESSION_KEY, door.workspace().id);

            Ok(Redirect::route(issues::index, ()).into_response())
        }
        Joined::Refused(response) => Ok(response),
    }
}

enum Joined {
    To(Box<CurrentWorkspace>),
    Refused(Response),
}

/// The account exists: only the signed-in invited user may take the invitation.
async fn join_as_the_invited_user(
    auth: &Auth<User>,
    token: &str,
    preview: &InvitationPreview,
) -> laravel::Result<Joined> {
    let Some(user) = auth.user().await? else {
        return Ok(Joined::Refused(sign_in_first(&preview.email)));
    };
    match accept_invitation(InvitationRef::Token(token), user.id).await {
        Ok(door) => Ok(Joined::To(Box::new(door))),
        Err(error) => Ok(Joined::Refused(refusal(error, &preview.email)?)),
    }
}

/// No account has the invited address yet: make it, with the membership, in one transaction.
async fn create_account(
    auth: &Auth<User>,
    request: &Request,
    token: &str,
    preview: &InvitationPreview,
) -> laravel::Result<Joined> {
    let form: NewAccount = request.validate().await?;

    let created = db::transaction(async |_| {
        let user = create!(User {
            name: &form.name,
            email: &preview.email,
            password: &form.password,
            email_verified_at: laravel::now(),
        })
        .await?;
        let door = accept_invitation(InvitationRef::Token(token), user.id).await?;
        Ok((user, door))
    })
    .await;

    match created {
        Ok((user, door)) => {
            // A new account has no two-factor secret, so this always signs in.
            login::sign_in(auth, request, &user, false).await?;

            Ok(Joined::To(Box::new(door)))
        }
        // Someone made the account between the check and the insert: it must sign in now.
        Err(error) if db::is_unique_violation(&error) => Ok(Joined::Refused(sign_in_first(&preview.email))),
        Err(error) => Ok(Joined::Refused(refusal(error, &preview.email)?)),
    }
}

/// Why the door refused: an invitation of another address is the sign-in message, an unusable one
/// the invalid message; anything else is a failure.
fn refusal(error: laravel::Error, email: &str) -> laravel::Result<Response> {
    match error.downcast_ref::<InvitationError>() {
        Some(InvitationError::NotAddressedToYou) => Ok(sign_in_first(email)),
        Some(InvitationError::Unavailable) => Ok(invalid_invitation()),
        None => Err(error),
    }
}

fn invalid_invitation() -> Response {
    back_to_login("Invitación inválida o caducada.")
}

fn sign_in_first(email: &str) -> Response {
    back_to_login(&format!("Inicia sesión con {email} para aceptar la invitación."))
}

fn back_to_login(message: &str) -> Response {
    Redirect::route(login::create, ())
        .with_errors(InvalidInput::new().with("invitation", message))
        .into_response()
}
