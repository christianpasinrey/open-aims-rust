//! Accepting an invitation to the portal. The link proves the mailbox, so the account's email is the
//! invitation's, never a form field.

use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
use laravel::http::{HeaderValue, header};
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::core::portal::{PendingInvitation, accept_invitation, pending_invitation};
use crate::http::handlers::auth as login;
use crate::leaked_password::NotLeaked;
use crate::models::User;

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

pub async fn show(Params(token): Params<String>) -> laravel::Result<Response> {
    let pending = pending_or_404(&token).await?;
    let mut response = Response::new(inertia::render(
        "portal/AcceptInvitation",
        props! {
            token => token,
            email => pending.invitation.email,
            client_name => pending.client.display_name(),
        },
    ));
    // The token is in this page's path: keep it out of the `Referer` of any other origin.
    response
        .headers_mut()
        .insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    Ok(response)
}

pub async fn store(auth: Auth<User>, Params(token): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let pending = pending_or_404(&token).await?;
    let form: NewAccount = request.validate().await?;
    let user = match accept_invitation(&pending, &form.name, &form.password).await {
        Ok(user) => user.ok_or_else(|| laravel::abort(404))?,
        // An account that exists never becomes a contact.
        Err(error) if db::is_unique_violation(&error) => invalid!(email => laravel::lang::get!(
            "There is already an account with this email. Ask for an invitation to another address."
        )),
        Err(error) => return Err(error),
    };
    login::sign_in(&auth, &request, &user, false).await?;

    Ok(Redirect::to("/portal"))
}

async fn pending_or_404(token: &str) -> laravel::Result<PendingInvitation> {
    pending_invitation(token).await?.ok_or_else(|| laravel::abort(404))
}
