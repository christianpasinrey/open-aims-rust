//! PHP's `ProjectObserver` mails (inventory chains C4–C5), hung on the door's after-commit
//! `Created<ProjectActivity>` (D90), as the issue mails are (`issues::notify`).
//!
//! - `created`: `NewProjectMail` to every member of the workspace except the creator and the actor,
//!   guests included, one queued mail each.
//! - `state_changed`: `ProjectStatusChangedMail` to the creator, unless the creator is the actor.
//!
//! Recipients are members now (D95); the workspace comes from the row (`EventScope`, D105); a
//! failure is logged by id and kind only and never reaches the committed write.

use laravel::event::{Event, listener};
use laravel::model::Created;

use crate::core::workspace::EventScope;
use crate::models::User;
use crate::modules::issues::notify::{error_kind, members, send};
use crate::modules::projects::mails::{NewProjectMail, ProjectStatusChangedMail};
use crate::modules::projects::models::{Project, ProjectActivity};
use crate::modules::workspaces::models::WorkspaceMember;

/// Members read per query when every member is a recipient.
const RECIPIENT_CHUNK: u64 = 500;

#[listener]
pub async fn mail_project_activity(event: Event<Created<ProjectActivity>>) {
    let activity = &event.model;
    if let Err(error) = mails_for(activity).await {
        tracing::warn!(
            activity_id = activity.id,
            kind = activity.kind.as_str(),
            error_kind = error_kind(&error),
            "project activity mail not sent"
        );
    }
}

async fn mails_for(activity: &ProjectActivity) -> laravel::Result<()> {
    let kind = activity.kind.as_str();
    if !matches!(kind, "created" | "state_changed") {
        return Ok(());
    }
    let Some(scope) = EventScope::for_row(activity).await? else {
        return Ok(());
    };
    let Some(project) = scope
        .query::<Project>()
        .filter(Project::id.eq(activity.project_id))
        .first()
        .await?
    else {
        return Ok(());
    };
    let actor = activity.actor_user_id;

    if kind == "created" {
        let actor_name = match actor {
            Some(id) => members(&scope, [Some(id), None])
                .await?
                .remove(&id)
                .map(|user| user.name),
            None => None,
        };
        let excluded: Vec<u64> = [project.creator_user_id, actor].into_iter().flatten().collect();
        let mail = NewProjectMail {
            slug: project.slug.clone(),
            name: project.name.clone(),
            state: Some(project.state.clone()),
            actor_name,
        };
        return send_to_members_except(&scope, &excluded, &mail).await;
    }

    let Some(creator) = project.creator_user_id else {
        return Ok(());
    };
    if actor == Some(creator) {
        return Ok(());
    }
    let users = members(&scope, [Some(creator), actor]).await?;
    let Some(recipient) = users.get(&creator) else {
        return Ok(());
    };
    let state = |side: &str| {
        activity
            .payload
            .as_ref()
            .and_then(|payload| payload[side].as_str())
            .map(str::to_owned)
    };
    let mail = ProjectStatusChangedMail {
        slug: project.slug.clone(),
        name: project.name.clone(),
        from_state: state("from"),
        to_state: state("to"),
        actor_name: actor.and_then(|id| users.get(&id)).map(|user| user.name.clone()),
    };
    send(recipient, mail).await
}

/// Queues `mail` to every member of the scope's workspace not in `excluded`, by user id, reading
/// [`RECIPIENT_CHUNK`] memberships at a time.
async fn send_to_members_except(scope: &EventScope, excluded: &[u64], mail: &NewProjectMail) -> laravel::Result<()> {
    let mut after = 0;
    loop {
        let mut members = scope
            .query::<WorkspaceMember>()
            .filter(WorkspaceMember::user_id.gt(after));
        if !excluded.is_empty() {
            members = members.filter(WorkspaceMember::user_id.is_not_in(excluded.to_vec()));
        }
        let ids = members
            .order_by(WorkspaceMember::user_id)
            .limit(RECIPIENT_CHUNK)
            .pluck(WorkspaceMember::user_id)
            .await?;
        let Some(&last) = ids.last() else {
            return Ok(());
        };
        let users = User::query()
            .filter(User::id.is_in(ids.clone()))
            .order_by(User::id)
            .get()
            .await?;
        for user in &users {
            // One recipient's failure does not cost the others their mail.
            if let Err(error) = send(user, mail.clone()).await {
                tracing::warn!(
                    error_kind = error_kind(&error),
                    "new project mail not queued for one recipient"
                );
            }
        }
        if (ids.len() as u64) < RECIPIENT_CHUNK {
            return Ok(());
        }
        after = last;
    }
}
