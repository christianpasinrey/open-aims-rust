//! PHP's `JoinRequestController`: an owner or admin lists the pending requests of the current
//! workspace and decides them.

use std::collections::HashMap;

use laravel::mail;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::{door_if_any, is_admin, no_data, route_id};
use crate::core::workspace::{CurrentWorkspace, JoinDecision};
use crate::models::{User, php_date};
use crate::modules::workspaces::mails::WorkspaceJoinDecisionMail;
use crate::modules::workspaces::models::WorkspaceJoinRequest;

/// `GET /workspace/requests`: the pending requests, oldest first; nothing for anyone who is not an
/// owner or admin, or who has no workspace.
pub async fn index(ws: Result<CurrentWorkspace, laravel::Error>) -> laravel::Result<Json<Value>> {
    let Some(ws) = door_if_any(ws)? else {
        return Ok(no_data());
    };
    if !is_admin(&ws) {
        return Ok(no_data());
    }

    let requests = ws
        .query::<WorkspaceJoinRequest>()
        .filter(WorkspaceJoinRequest::status.eq("pending"))
        .order_by(WorkspaceJoinRequest::id)
        .get()
        .await?;
    let user_ids = requests.iter().map(|request| request.user_id).collect::<Vec<_>>();
    let users: HashMap<u64, User> = User::query()
        .filter(User::id.is_in(user_ids))
        .get()
        .await?
        .into_iter()
        .map(|user| (user.id, user))
        .collect();
    let data = requests
        .iter()
        .map(|request| {
            json!({
                "id": request.id,
                "user": users.get(&request.user_id).map(|user| {
                    json!({ "id": user.id, "name": user.name, "email": user.email })
                }),
                "created_at": request.created_at.as_ref().map(php_date::iso8601),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(json!({ "data": data })))
}

pub async fn approve(ws: CurrentWorkspace, Params(id): Params<String>) -> laravel::Result<Redirect> {
    decide(&ws, &id, true).await
}

pub async fn reject(ws: CurrentWorkspace, Params(id): Params<String>) -> laravel::Result<Redirect> {
    decide(&ws, &id, false).await
}

/// The request comes from the current workspace only (PHP looks it up in every workspace and then
/// checks the actor administers that one): another workspace's id is a missing request. Who may
/// decide is the door's check, after the lookup, so an unknown id is a `404` for anyone, as in PHP.
async fn decide(ws: &CurrentWorkspace, id: &str, approve: bool) -> laravel::Result<Redirect> {
    let request = ws
        .query::<WorkspaceJoinRequest>()
        .find(route_id(id)?)
        .await?
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Request not found.")))?;
    decide_request(ws, &request, approve).await?;

    Ok(Redirect::back())
}

/// Decides `request` and queues the mail that tells the requester.
pub(crate) async fn decide_request(
    ws: &CurrentWorkspace,
    request: &WorkspaceJoinRequest,
    approve: bool,
) -> laravel::Result<()> {
    if let Some(JoinDecision {
        requester: Some(requester),
        approved,
    }) = ws.decide_join_request(request, approve).await?
    {
        mail::to(requester.email.as_str())
            .queue(WorkspaceJoinDecisionMail {
                workspace_name: ws.workspace().name.clone(),
                approved,
            })
            .await?;
    }
    Ok(())
}
