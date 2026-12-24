//! Tells the team what a client does in the portal, by mail. Their comments reach the workspace's
//! Telegram group like any other (`telegram::notify`).

use laravel::event::{Event, listener};
use laravel::model::Created;

use super::mails::ClientCommentedMail;
use super::models::Client;
use crate::core::workspace::EventScope;
use crate::models::User;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::issues::notify::{error_kind, identifier, members, send};
use crate::modules::projects::models::Project;

#[listener]
pub async fn mail_client_comment(event: Event<Created<Comment>>) {
    let comment = &event.model;
    if let Err(error) = mail_the_team(comment).await {
        tracing::warn!(
            comment_id = comment.id,
            error_kind = error_kind(&error),
            "client comment mail not sent"
        );
    }
}

async fn mail_the_team(comment: &Comment) -> laravel::Result<()> {
    let Some(author) = User::find(comment.user_id).await? else {
        return Ok(());
    };
    let Some(client_id) = author.client_id else {
        return Ok(());
    };
    let Some(scope) = EventScope::for_row(comment).await? else {
        return Ok(());
    };
    let issue = scope
        .query::<Issue>()
        .filter(Issue::id.eq(comment.issue_id))
        .first()
        .await?;
    let client = scope.query::<Client>().filter(Client::id.eq(client_id)).first().await?;
    let (Some(issue), Some(client)) = (issue, client) else {
        return Ok(());
    };
    let lead = match issue.project_id {
        Some(id) => scope
            .query::<Project>()
            .filter(Project::id.eq(id))
            .value(Project::lead_user_id)
            .await?
            .flatten(),
        None => None,
    };
    let mail = ClientCommentedMail {
        identifier: identifier(&scope, &issue).await?,
        title: issue.title.clone(),
        client_name: client.display_name(),
        author_name: author.name,
        body: comment.body.clone(),
    };
    for recipient in responsible(&scope, [issue.assignee_user_id, lead]).await? {
        send(&recipient, mail.clone()).await?;
    }
    Ok(())
}

/// Those of `ids` who are members now, or the workspace's owner when none is.
pub async fn responsible(scope: &EventScope, ids: [Option<u64>; 2]) -> laravel::Result<Vec<User>> {
    let members: Vec<User> = members(scope, ids).await?.into_values().collect();
    if !members.is_empty() {
        return Ok(members);
    }
    Ok(User::find(scope.workspace().owner_user_id).await?.into_iter().collect())
}
