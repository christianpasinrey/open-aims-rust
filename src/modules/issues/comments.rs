//! Comments of the team from the issue's page.

use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::identifier::{self, IssueCall, gone_since_read};
use super::models::{Comment, FOR_CLIENT, INTERNAL, Issue};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::projects::models::Project;

#[laravel::input]
#[validate(authenticated)]
struct StoreComment {
    #[validate(required, max_length(10000))]
    body: String,
    #[validate(one_of([INTERNAL, FOR_CLIENT]))]
    visibility: Option<String>,
}

#[derive(Fill)]
#[fills(Comment)]
struct TeamComment {
    issue_id: u64,
    user_id: u64,
    body: String,
    visibility: String,
    is_question: bool,
}

pub async fn store(
    ws: CurrentWorkspace,
    Params(identifier): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (_, issue) = identifier::resolve(&ws, &identifier).await??;
    let form: StoreComment = request.validate().await?;
    let visibility = form.visibility.unwrap_or_else(|| INTERNAL.to_owned());
    if visibility == FOR_CLIENT && !has_client(&ws, &issue).await? {
        invalid!(visibility => laravel::lang::get!("The project of this issue has no client."));
    }
    ws.create(TeamComment {
        issue_id: issue.id,
        user_id: ws.user_id(),
        body: form.body,
        visibility,
        is_question: false,
    })
    .await
    .map_err(|error| gone_since_read(IssueCall::Child, error))?;

    Ok(Redirect::back())
}

/// A comment for the team that tells what was done elsewhere on the issue.
pub(crate) async fn internal(ws: &CurrentWorkspace, issue_id: u64, body: String) -> laravel::Result<Comment> {
    write(ws, issue_id, body, false).await
}

/// One that leaves the issue waiting for an answer.
pub(crate) async fn question(ws: &CurrentWorkspace, issue_id: u64, body: String) -> laravel::Result<Comment> {
    write(ws, issue_id, body, true).await
}

async fn write(ws: &CurrentWorkspace, issue_id: u64, body: String, is_question: bool) -> laravel::Result<Comment> {
    ws.create(TeamComment {
        issue_id,
        user_id: ws.user_id(),
        body,
        visibility: INTERNAL.to_owned(),
        is_question,
    })
    .await
}

/// Whether a client sees the issue. A comment for the client anywhere else would be read by whoever
/// the project is given to later.
pub(crate) async fn has_client(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<bool> {
    let Some(project_id) = issue.project_id else {
        return Ok(false);
    };
    ws.query::<Project>()
        .filter(Project::id.eq(project_id) & Project::client_id.is_not_null())
        .exists()
        .await
}
