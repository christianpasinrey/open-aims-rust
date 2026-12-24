//! What every teammate has on their hands: `/agents`.

use std::collections::HashMap;

use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::url;
use serde_json::{Value, json};

use super::identity::agents;
use super::models::AgentProfile;
use super::queue::Queues;
use crate::config::auth::PasswordConfirmation;
use crate::core::workspace::CurrentWorkspace;
use crate::http::middleware::password_confirmation::is_confirmed;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::Issue;
use crate::modules::workspaces::models::WorkspaceMember;

/// The most queued issues a lane shows.
const QUEUED: usize = 30;

pub async fn index(
    ws: CurrentWorkspace,
    confirmation: Section<PasswordConfirmation>,
    request: Request,
) -> laravel::Result<Page> {
    let agents = agents(&ws).await?;
    let people = people(&ws).await?;
    let profiles: HashMap<u64, AgentProfile> = ws
        .query::<AgentProfile>()
        .get()
        .await?
        .into_iter()
        .map(|profile| (profile.user_id, profile))
        .collect();
    let queues = Queues::load(&ws, agents.iter().chain(&people).map(|user| user.id).collect()).await?;
    let lane = |user: &User| lane_json(&queues, profiles.get(&user.id), user, ws.is_admin());

    Ok(inertia::render(
        "agents/Index",
        props! {
            agents => agents.iter().map(lane).collect::<Vec<_>>(),
            people => people.iter().map(lane).collect::<Vec<_>>(),
            instructions => &ws.workspace().agent_instructions,
            can_manage => ws.is_admin(),
            password_confirmed => is_confirmed(request.session()?, confirmation.timeout_seconds),
            mcp_url => url::to("/mcp"),
        },
    ))
}

/// Everyone of the team but guests, by name.
async fn people(ws: &CurrentWorkspace) -> laravel::Result<Vec<User>> {
    let members = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::role.ne("guest"))
        .select_column(WorkspaceMember::user_id);
    User::query()
        .filter(User::id.is_in(members) & User::is_agent.eq(false) & User::disabled_at.is_null())
        .order_by(User::name)
        .order_by(User::id)
        .get()
        .await
}

fn lane_json(queues: &Queues, profile: Option<&AgentProfile>, user: &User, can_manage: bool) -> Value {
    let lane = queues.lane(user.id);
    let items = |issues: &[Issue]| {
        issues
            .iter()
            .map(|issue| {
                json!({
                    "identifier": queues.identifier(issue),
                    "title": issue.title,
                    "priority": issue.priority,
                    "state": queues.state_json(issue),
                    "waiting_since": issue.waiting_reply_since.as_ref().map(iso8601),
                })
            })
            .collect::<Vec<_>>()
    };
    json!({
        "id": user.id,
        "name": user.name,
        "is_agent": user.is_agent,
        "avatar": user.github_avatar_url,
        "description": profile.and_then(|profile| profile.description.as_ref()),
        "last_seen_at": user.last_seen_at.as_ref().map(iso8601),
        // The path of a webhook is often a secret of its own.
        "webhook_url": profile.filter(|_| can_manage).and_then(|profile| profile.webhook_url.as_ref()),
        "working": items(&lane.working),
        "waiting": items(&lane.waiting),
        "in_review": items(&lane.in_review),
        "queued": items(&lane.queued[..lane.queued.len().min(QUEUED)]),
    })
}
