//! PHP's `TeamMemberListController` and `TeamMemberWriteController`.

use std::collections::HashMap;

use laravel::inertia::{self, props};
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use super::team_by_key;
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::teams::models::{Team, TeamMember};
use crate::modules::workspaces::models::WorkspaceMember;

const MANAGE: &str = "Only owners or admins can manage team members.";

/// `GET /teams/{key}/members`. Rows come in `user_id` order: PHP's query has no `ORDER BY`, and
/// MySQL reads `team_members` through its unique `(team_id, user_id)` index.
pub async fn index(ws: CurrentWorkspace, Params(key): Params<String>) -> laravel::Result<impl IntoResponse> {
    let team = team_by_key(&ws, &key).await?;

    let rows = ws
        .query::<TeamMember>()
        .filter(TeamMember::team_id.eq(team.id))
        .order_by(TeamMember::user_id)
        .get()
        .await?;
    let user_ids = rows.iter().map(|row| row.user_id).collect::<Vec<_>>();
    let users: HashMap<u64, User> = if user_ids.is_empty() {
        HashMap::new()
    } else {
        User::query()
            .filter(User::id.is_in(user_ids))
            .get()
            .await?
            .into_iter()
            .map(|user| (user.id, user))
            .collect()
    };
    let members = rows
        .iter()
        .filter_map(|row| {
            users.get(&row.user_id).map(|user| {
                json!({
                    "id": row.id,
                    "role": row.role,
                    "user": { "id": user.id, "name": user.name, "email": user.email },
                })
            })
        })
        .collect::<Vec<_>>();

    Ok(inertia::render(
        "teams/Members",
        props! {
            team => json!({ "id": team.id, "name": team.name, "key": team.key, "color": team.color }),
            currentRole => ws.role().to_owned(),
            members => members,
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
struct AddMember {
    #[validate(required, min_value(1))]
    user_id: u64,
    #[validate(required, one_of(["lead", "member"]))]
    role: String,
}

#[derive(Fill)]
#[fills(TeamMember)]
struct NewMember {
    team_id: u64,
    user_id: u64,
    role: String,
}

/// `POST /teams/{key}/members`: owners and admins only. Adding someone already on the team changes
/// nothing (PHP's `firstOrCreate`): their role stays what it was.
pub async fn store(ws: CurrentWorkspace, Params(key): Params<String>, request: Request) -> laravel::Result<Redirect> {
    ws.require_admin(MANAGE)?;
    let team = team_by_key(&ws, &key).await?;
    let form: AddMember = request.validate().await?;

    let in_workspace = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(form.user_id))
        .exists()
        .await?;
    if !in_workspace {
        invalid!(user_id => laravel::lang::get!("That user is not a member of this workspace."));
    }

    add_member(&ws, &team, form.user_id, form.role).await?;
    Ok(Redirect::back())
}

pub(crate) async fn add_member(ws: &CurrentWorkspace, team: &Team, user_id: u64, role: String) -> laravel::Result<()> {
    let joined = |ws: &CurrentWorkspace| {
        ws.query::<TeamMember>()
            .filter(TeamMember::team_id.eq(team.id) & TeamMember::user_id.eq(user_id))
            .exists()
    };
    if joined(ws).await? {
        return Ok(());
    }
    let created = ws
        .create(NewMember {
            team_id: team.id,
            user_id,
            role,
        })
        .await;
    match created {
        Ok(_) => Ok(()),
        // A concurrent request added the same pair between the check and the insert.
        Err(error) if joined(ws).await? => {
            let _ = error;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

/// `DELETE /teams/{key}/members/{userId}`: owners and admins only. Removing someone who is not on
/// the team does nothing; so does removing the last member, or yourself.
pub async fn destroy(ws: CurrentWorkspace, Params((key, user_id)): Params<(String, u64)>) -> laravel::Result<Redirect> {
    ws.require_admin(MANAGE)?;
    let team = team_by_key(&ws, &key).await?;

    ws.pivot(TeamMember::team_id, team.id, TeamMember::user_id)
        .detach(&[user_id])
        .await?;
    Ok(Redirect::back())
}
