//! What owners and admins do with the agents of their workspace.

use laravel::inertia;
use laravel::model::Fill;
use laravel::prelude::*;
use serde_json::json;

use super::identity;
use super::models::AgentProfile;
use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::http::toast;
use crate::models::User;
use crate::modules::workspaces::models::Workspace;

#[laravel::input]
#[validate(authenticated)]
struct AgentForm {
    #[validate(required, max_length(60))]
    name: String,
    #[validate(max_length(500))]
    description: Option<String>,
}

pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    ws.require_admin("Only administrators can create agents.")?;
    let form: AgentForm = request.validate().await?;
    let (agent, token) = identity::create(&ws, &form.name, form.description).await?;
    show_once(&agent, "token", &token)?;
    toast::success(laravel::lang::get!("Agent “:name” created.", name = agent.name))?;
    Ok(Redirect::back())
}

pub async fn token(ws: CurrentWorkspace, Params(agent): Params<String>) -> laravel::Result<Redirect> {
    let agent = managed(&ws, &agent).await?;
    show_once(&agent, "token", &identity::issue_token(&agent).await?)?;
    toast::success(laravel::lang::get!(
        "New token generated. The previous ones keep working until you revoke them."
    ))?;
    Ok(Redirect::back())
}

pub async fn revoke(ws: CurrentWorkspace, Params(agent): Params<String>) -> laravel::Result<Redirect> {
    let agent = managed(&ws, &agent).await?;
    identity::revoke_tokens(&agent).await?;
    toast::success(laravel::lang::get!(
        "Tokens of “:name” revoked: it cannot connect until you generate another one.",
        name = agent.name
    ))?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct WebhookForm {
    #[validate(max_length(500))]
    webhook_url: Option<String>,
}

pub async fn webhook(
    ws: CurrentWorkspace,
    Params(agent): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let agent = managed(&ws, &agent).await?;
    let form: WebhookForm = request.validate().await?;
    match identity::set_webhook(&ws, &agent, form.webhook_url).await? {
        Some(secret) => {
            show_once(&agent, "webhook_secret", &secret)?;
            toast::success(laravel::lang::get!("Webhook saved."))?;
        }
        None => toast::success(laravel::lang::get!("Webhook removed."))?,
    }
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct DescriptionForm {
    #[validate(max_length(500))]
    description: Option<String>,
}

#[derive(Fill)]
#[fills(AgentProfile)]
struct Description {
    description: Option<String>,
}

pub async fn update(
    ws: CurrentWorkspace,
    Params(agent): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let agent = managed(&ws, &agent).await?;
    let form: DescriptionForm = request.validate().await?;
    let profile = identity::profile(&ws, &agent).await?;
    let description = Description {
        description: form.description,
    };
    ws.update(&profile, description).await?;
    Ok(Redirect::back())
}

pub async fn destroy(ws: CurrentWorkspace, Params(agent): Params<String>) -> laravel::Result<Redirect> {
    let agent = managed(&ws, &agent).await?;
    identity::disable(&agent).await?;
    toast::success(laravel::lang::get!(
        "Agent “:name” deactivated. Its history is kept.",
        name = agent.name
    ))?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct InstructionsForm {
    #[validate(max_length(20000))]
    instructions: Option<String>,
}

#[derive(Fill)]
#[fills(Workspace)]
struct Instructions {
    agent_instructions: Option<String>,
}

pub async fn instructions(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    ws.require_admin("Only administrators can change the instructions for agents.")?;
    let form: InstructionsForm = request.validate().await?;
    ws.update_workspace(Instructions {
        agent_instructions: form.instructions,
    })
    .await?;
    toast::success(laravel::lang::get!("Instructions for agents saved."))?;
    Ok(Redirect::back())
}

/// Behind `require_password`: the forms send the browser here to confirm it and come back.
pub async fn confirmed() -> Redirect {
    Redirect::to("/agents")
}

/// For the next page only; nothing stores it in the clear.
fn show_once(agent: &User, kind: &str, secret: &str) -> laravel::Result<()> {
    inertia::flash(
        "agent_secret",
        json!({ "agent_id": agent.id, "agent": agent.name, "kind": kind, "value": secret }),
    )
}

async fn managed(ws: &CurrentWorkspace, agent: &str) -> laravel::Result<User> {
    ws.require_admin("Only administrators can manage agents.")?;
    let id = route_id_or_404(agent)?;
    identity::agents(ws)
        .await?
        .into_iter()
        .find(|agent| Some(agent.id) == id)
        .ok_or_else(|| laravel::abort(404))
}
