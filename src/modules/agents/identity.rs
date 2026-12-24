//! Who an agent is: a user nobody can sign in as, a plain member of one workspace, with its own
//! tokens and, if it has one, a webhook.

use laravel::db;
use laravel::model::{Fill, update};
use laravel::validation::invalid;

use super::models::AgentProfile;
use super::webhook_target;
use crate::actions::password_broker;
use crate::core::text::slug;
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::workspaces::models::WorkspaceMember;
use crate::oauth::personal_tokens;

#[derive(Fill)]
#[fills(AgentProfile)]
struct NewProfile {
    user_id: u64,
    description: Option<String>,
    created_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(AgentProfile)]
struct Webhook {
    webhook_url: Option<String>,
    webhook_secret: Option<String>,
}

/// The agents of the workspace that still work, by name.
pub async fn agents(ws: &CurrentWorkspace) -> laravel::Result<Vec<User>> {
    let members = ws.query::<WorkspaceMember>().select_column(WorkspaceMember::user_id);
    User::query()
        .filter(User::id.is_in(members) & User::is_agent.eq(true) & User::disabled_at.is_null())
        .order_by(User::name)
        .order_by(User::id)
        .get()
        .await
}

pub async fn profile(ws: &CurrentWorkspace, agent: &User) -> laravel::Result<AgentProfile> {
    ws.query::<AgentProfile>()
        .filter(AgentProfile::user_id.eq(agent.id))
        .first_or_fail()
        .await
}

/// A new agent and its first token, which is shown once.
pub async fn create(ws: &CurrentWorkspace, name: &str, description: Option<String>) -> laravel::Result<(User, String)> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    db::transaction(async |_| {
        // Two agents of the same name at once: agents are assigned work by their name.
        ws.lock_workspace().await?;
        if name_taken(ws, &name).await? {
            invalid!(name => laravel::lang::get!(
                "There is already an agent or a member called “:name” in this workspace.",
                name = name
            ));
        }
        let email = format!(
            "{}-{}@agents.invalid",
            slug(&name),
            laravel::str::random(6).to_lowercase()
        );
        let agent = ws.enrol_agent(&name, &email).await?;
        ws.create(NewProfile {
            user_id: agent.id,
            description,
            created_by_user_id: Some(ws.user_id()),
        })
        .await?;
        let token = issue_token(&agent).await?;
        Ok((agent, token))
    })
    .await
}

/// A fresh token; the ones before keep working until they are revoked.
pub async fn issue_token(agent: &User) -> laravel::Result<String> {
    let (_, secret) = personal_tokens::issue(agent.id, &format!("Agente: {}", agent.name)).await?;
    Ok(secret)
}

pub async fn revoke_tokens(agent: &User) -> laravel::Result<()> {
    db::transaction(async |_| password_broker::revoke_access(agent).await).await
}

/// Ends the agent's access for good. The user stays: what it did hangs from it.
pub async fn disable(agent: &User) -> laravel::Result<()> {
    let mut agent = agent.clone();
    db::transaction(async |_| {
        password_broker::revoke_access(&agent).await?;
        update!(agent {
            disabled_at: laravel::now()
        })
        .await
    })
    .await
}

/// Sets where the agent is woken and answers the secret that signs it, new every time; no URL
/// clears both.
pub async fn set_webhook(ws: &CurrentWorkspace, agent: &User, url: Option<String>) -> laravel::Result<Option<String>> {
    let profile = profile(ws, agent).await?;
    let Some(url) = url.map(|url| url.trim().to_owned()).filter(|url| !url.is_empty()) else {
        let none = Webhook {
            webhook_url: None,
            webhook_secret: None,
        };
        ws.update(&profile, none).await?;
        return Ok(None);
    };
    if let Err(problem) = webhook_target::check(&url).await {
        invalid!(webhook_url => problem.message());
    }
    let secret = format!("whsec_{}", laravel::str::random(40));
    let webhook = Webhook {
        webhook_url: Some(url),
        webhook_secret: Some(secret.clone()),
    };
    ws.update(&profile, webhook).await?;
    Ok(Some(secret))
}

async fn name_taken(ws: &CurrentWorkspace, name: &str) -> laravel::Result<bool> {
    let members = ws.query::<WorkspaceMember>().select_column(WorkspaceMember::user_id);
    let names = User::query().filter(User::id.is_in(members)).pluck(User::name).await?;
    Ok(names
        .iter()
        .any(|other| slug(other) == slug(name) || other.to_lowercase() == name.to_lowercase()))
}
