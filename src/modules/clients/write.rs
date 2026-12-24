use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;

use super::lookup::{NOT_ALLOWED, client_by_id};
use super::models::{COMPANY, Client, PERSON};
use super::show;
use crate::core::workspace::CurrentWorkspace;
use crate::http::toast;

#[laravel::input]
#[validate(authenticated)]
struct ClientForm {
    #[serde(rename = "type")]
    #[validate(required, one_of([PERSON, COMPANY]))]
    kind: String,
    #[validate(required_if(kind, "persona"), max_length(120))]
    first_name: Option<String>,
    #[validate(required_if(kind, "persona"), max_length(160))]
    last_name: Option<String>,
    #[validate(required_if(kind, "empresa"), max_length(200))]
    company_name: Option<String>,
    #[validate(max_length(32))]
    tax_id: Option<String>,
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(max_length(32))]
    phone: Option<String>,
    #[validate(max_length(5000))]
    notes: Option<String>,
}

#[derive(Fill)]
#[fills(Client)]
struct ClientData {
    kind: String,
    first_name: Option<String>,
    last_name: Option<String>,
    company_name: Option<String>,
    tax_id: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    notes: Option<String>,
}

impl From<ClientForm> for ClientData {
    /// Keeps only the name that belongs to the type.
    fn from(form: ClientForm) -> Self {
        let company = form.kind == COMPANY;
        Self {
            first_name: form.first_name.filter(|_| !company),
            last_name: form.last_name.filter(|_| !company),
            company_name: form.company_name.filter(|_| company),
            kind: form.kind,
            tax_id: form.tax_id,
            email: Some(form.email),
            phone: form.phone,
            notes: form.notes,
        }
    }
}

#[derive(Fill)]
#[fills(Client)]
struct Archived {
    archived_at: Option<Timestamp>,
}

pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    ws.require_editor(NOT_ALLOWED)?;
    let form: ClientForm = request.validate().await?;
    let client = unless_email_taken(ws.create(ClientData::from(form)).await)?;
    toast::success(laravel::lang::get!("Client created."))?;

    Ok(Redirect::route(show::show, client.id))
}

pub async fn update(
    ws: CurrentWorkspace,
    Params(client): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let client = client_by_id(&ws, &client).await?;
    ws.require_editor(NOT_ALLOWED)?;
    let form: ClientForm = request.validate().await?;
    unless_email_taken(ws.update(&client, ClientData::from(form)).await)?;
    toast::success(laravel::lang::get!("Client updated."))?;

    Ok(Redirect::back())
}

/// Archives, or brings back. The contacts of an archived client cannot enter the portal.
pub async fn archive(ws: CurrentWorkspace, Params(client): Params<String>) -> laravel::Result<Redirect> {
    let client = client_by_id(&ws, &client).await?;
    ws.require_editor(NOT_ALLOWED)?;
    let archived_at = client.archived_at.is_none().then(|| laravel::now().into());
    ws.update(&client, Archived { archived_at }).await?;
    toast::success(if archived_at.is_some() {
        laravel::lang::get!("Client archived: its contacts can no longer enter the portal.")
    } else {
        laravel::lang::get!("Client reactivated.")
    })?;

    Ok(Redirect::back())
}

/// The unique key on the workspace and the email decides, so two saves at once cannot both pass.
pub(super) fn unless_email_taken(saved: laravel::Result<Client>) -> laravel::Result<Client> {
    match saved {
        Err(error) if db::is_unique_violation(&error) => {
            invalid!(email => laravel::lang::get!("The email has already been taken."))
        }
        saved => saved,
    }
}
