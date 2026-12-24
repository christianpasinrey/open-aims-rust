//! The people who hear of an issue an agent needs them for: whoever assigned it, else who created
//! it, else the owners and admins. Subscribed, it reaches their inbox.

use laravel::model::Fill;

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::issues::models::{Issue, IssueActivity, IssueSubscription};
use crate::modules::workspaces::members::member_users;
use crate::modules::workspaces::models::WorkspaceMember;

#[derive(Fill)]
#[fills(IssueSubscription)]
struct NewSubscription {
    issue_id: u64,
    user_id: u64,
}

async fn people(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<User>> {
    let memberships = ws.query::<WorkspaceMember>().get().await?;
    let users = member_users(ws, memberships.iter().map(|member| member.user_id)).await?;
    let person = |id: u64| {
        users
            .get(&id)
            .filter(|user| !user.is_agent && user.disabled_at.is_none() && user.id != ws.user_id())
            .cloned()
    };

    let assigners = ws
        .query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(issue.id) & IssueActivity::kind.eq("assigned"))
        .order_by(IssueActivity::occurred_at.desc())
        .order_by(IssueActivity::id.desc())
        .pluck(IssueActivity::actor_user_id)
        .await?;
    if let Some(assigner) = assigners.into_iter().flatten().find_map(person) {
        return Ok(vec![assigner]);
    }
    if let Some(creator) = person(issue.creator_user_id) {
        return Ok(vec![creator]);
    }
    Ok(memberships
        .iter()
        .filter(|member| matches!(member.role.as_str(), "owner" | "admin"))
        .filter_map(|member| person(member.user_id))
        .collect())
}

/// Subscribes them, all but the door's user, and answers their names. Run it with the issue locked.
pub async fn subscribe(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<String>> {
    let mut names = Vec::new();
    for person in people(ws, issue).await? {
        let already = ws
            .query::<IssueSubscription>()
            .filter(IssueSubscription::issue_id.eq(issue.id) & IssueSubscription::user_id.eq(person.id))
            .exists()
            .await?;
        if !already {
            ws.create(NewSubscription {
                issue_id: issue.id,
                user_id: person.id,
            })
            .await?;
        }
        names.push(person.name);
    }
    Ok(names)
}
