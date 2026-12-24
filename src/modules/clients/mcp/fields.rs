//! What `clients-create` and `clients-update` write.

use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::validation::Validate;

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::validation::{Validated, php_string};
use crate::modules::clients::models::{COMPANY, Client};
use crate::modules::projects::mcp::named::{live_projects, project_among};
use crate::modules::projects::models::Project;
use crate::modules::teams::mcp::named::named_team;

pub(super) const LEAD: &str = "lead";
pub(super) const CLIENT: &str = "cliente";

#[derive(Fill)]
#[fills(Client)]
pub(super) struct ClientFields {
    pub kind: String,
    pub status: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub company_name: Option<String>,
    pub contact_name: Option<String>,
    pub tax_id: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub notes: Option<String>,
    pub archived_at: Option<Timestamp>,
}

impl ClientFields {
    /// A company's name, or a person's first name and the rest.
    pub fn named(&mut self, name: &str) {
        let words: Vec<&str> = name.split_whitespace().collect();
        (self.first_name, self.last_name, self.company_name) = if self.kind == COMPANY {
            (None, None, Some(words.join(" ")))
        } else {
            let rest = words.get(1..).unwrap_or_default().join(" ");
            let first = words.first().map(|first| (*first).to_owned());
            (first, Some(rest).filter(|rest| !rest.is_empty()), None)
        };
    }

    /// What every write must leave true.
    pub async fn check(&mut self) -> Result<(), ToolError> {
        if self.kind != COMPANY {
            self.contact_name = None;
        }
        match &self.email {
            Some(email) => check_email(email).await,
            None if self.status == CLIENT => Err(ToolError::message(laravel::lang::get!(
                "A cliente needs an email: pass it in `email`, or keep them as a lead."
            ))),
            None => Ok(()),
        }
    }
}

#[derive(Validate)]
struct Address {
    #[validate(required, email, max_length(255))]
    email: String,
}

pub(super) async fn check_email(email: &str) -> Result<(), ToolError> {
    let address = Address {
        email: email.to_owned(),
    };
    address
        .validate()
        .await
        .map_err(|error| ToolError::refusal(error.into()))
}

pub(super) async fn projects(
    ws: &CurrentWorkspace,
    args: &Validated<'_>,
    name: &str,
) -> Result<Vec<Project>, ToolError> {
    let live = live_projects(ws).await?;
    args.items(name)
        .into_iter()
        .map(|reference| Ok(project_among(&live, &php_string(reference))?.project))
        .collect()
}

pub(super) async fn teams(ws: &CurrentWorkspace, args: &Validated<'_>, name: &str) -> Result<Vec<u64>, ToolError> {
    let mut teams = Vec::new();
    for reference in args.items(name) {
        teams.push(named_team(ws, &php_string(reference)).await?.id);
    }
    Ok(teams)
}
