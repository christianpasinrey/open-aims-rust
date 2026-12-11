//! PHP's `TeamListController`, `TeamSettingsController` and `TeamWriteController`.

use laravel::inertia::{self, props};
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes, ValidationError};
use serde_json::json;

use super::{require_admin, team_by_key};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::{Team, TeamMember};
use crate::modules::teams::provisioner::{NewTeam, create_team, key_exists};

#[laravel::query]
pub struct ListQuery {
    json: Option<String>,
}

/// `GET /workspace/teams`: the Inertia page, or the list as JSON for `?json=1` or a request that
/// prefers JSON (an Inertia visit never does).
pub async fn index(
    ws: CurrentWorkspace,
    Query(query): Query<ListQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let wants_json =
        query.json.as_deref() == Some("1") || (request.wants_json() && request.header("x-inertia").is_none());
    if !wants_json {
        return Ok(inertia::render("workspace/Teams", props! { currentRole => ws.role().to_owned() }).into_response());
    }

    let teams = ws.query::<Team>().order_by(Team::name).get().await?;
    let mut data = Vec::new();
    for team in &teams {
        let issues = ws.query::<Issue>().filter(Issue::team_id.eq(team.id)).count().await?;
        let members = ws
            .query::<TeamMember>()
            .filter(TeamMember::team_id.eq(team.id))
            .count()
            .await?;
        data.push(json!({
            "key": team.key,
            "name": team.name,
            "color": team.color,
            "icon": team.icon,
            "issue_count": issues,
            "member_count": members,
        }));
    }
    Ok(Json(json!({ "data": data })).into_response())
}

/// `GET /teams/{key}/settings`.
pub async fn settings(ws: CurrentWorkspace, Params(key): Params<String>) -> laravel::Result<impl IntoResponse> {
    let team = team_by_key(&ws, &key).await?;
    Ok(inertia::render(
        "teams/Settings",
        props! {
            team => json!({
                "id": team.id,
                "name": team.name,
                "key": team.key,
                "icon": team.icon,
                "color": team.color,
                "description": team.description,
                "private": team.private,
                "github_repo_full_name": team.github_repo_full_name,
            }),
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
struct StoreTeam {
    #[validate(required, max_length(80))]
    name: String,
    #[transform(uppercase)]
    #[validate(max_length(8))]
    key: Option<String>,
    #[validate(max_length(9), regex(r"\A#?[0-9A-Fa-f]{3,8}\z"))]
    color: Option<String>,
    #[validate(max_length(32))]
    icon: Option<String>,
}

/// Only the key, to check its uniqueness whatever else failed (PHP reports every error at once).
#[laravel::input]
struct KeyProbe {
    #[transform(uppercase)]
    key: Option<String>,
}

/// `POST /teams`: owners and admins only. The key is unique per workspace (checked on what was
/// typed, upper-cased, as PHP does; what is stored is the normalised key).
pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    require_admin(&ws, "Only owners or admins can create teams.")?;

    let probe: KeyProbe = request.parse()?;
    let taken = match probe.key.as_deref() {
        Some(key) if !key.is_empty() => key_exists(&ws, key).await?,
        _ => false,
    };

    let form = match request.validate::<StoreTeam>().await {
        Ok(form) if !taken => form,
        Ok(_) => return Err(taken_error(None).into()),
        Err(ValidationError::Invalid(errors)) if taken => return Err(taken_error(Some(errors)).into()),
        Err(ValidationError::Invalid(errors)) => return Err(errors.into()),
        Err(ValidationError::Failed(error)) => return Err(error),
    };

    create_team(
        &ws,
        NewTeam {
            name: form.name,
            key: form.key,
            color: form.color,
            icon: form.icon,
        },
    )
    .await?;
    Ok(Redirect::back())
}

/// The validation errors plus `The key has already been taken.`, in the order of PHP's rules
/// (`name`, `key`, `color`, `icon`; a field's own messages first).
fn taken_error(errors: Option<InvalidInput>) -> InvalidInput {
    let mut merged = InvalidInput::new();
    for field in ["name", "key", "color", "icon"] {
        if let Some(errors) = &errors {
            for (name, messages) in errors.errors() {
                if name == field {
                    for message in messages {
                        merged.add(field, message.clone());
                    }
                }
            }
        }
        if field == "key" {
            merged.add("key", "The key has already been taken.");
        }
    }
    merged
}

#[laravel::input]
#[validate(authenticated)]
struct EditTeam {
    #[validate(required, max_length(80))]
    name: Sometimes<String>,
    #[validate(max_length(9), regex(r"\A#?[0-9A-Fa-f]{3,8}\z"))]
    color: Sometimes<Option<String>>,
    #[validate(max_length(32))]
    icon: Sometimes<Option<String>>,
    #[validate(max_length(500))]
    description: Sometimes<Option<String>>,
    #[validate(max_length(200), regex(r"\A[A-Za-z0-9._-]+/[A-Za-z0-9._-]+\z"))]
    github_repo_full_name: Sometimes<Option<String>>,
}

#[derive(Fill)]
#[fills(Team)]
struct TeamChanges {
    name: Sometimes<String>,
    color: Sometimes<String>,
    icon: Sometimes<Option<String>>,
    description: Sometimes<Option<String>>,
    github_repo_full_name: Sometimes<Option<String>>,
}

/// `PATCH /teams/{key}`: any member of the workspace may (PHP checks no role here). The key never
/// changes: it is part of every issue's identifier.
pub async fn update(ws: CurrentWorkspace, Params(key): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let team = team_by_key(&ws, &key).await?;
    let form: EditTeam = request.validate().await?;

    let color = match form.color {
        Sometimes::Missing => Sometimes::Missing,
        // `color` is `nullable` in PHP's rules but the column is not: saving it fails there (a 500).
        Sometimes::Present(None) => return Err(laravel::Error::msg("Column 'color' cannot be null")),
        Sometimes::Present(Some(color)) if color.is_empty() || color.starts_with('#') => Sometimes::Present(color),
        Sometimes::Present(Some(color)) => Sometimes::Present(format!("#{color}")),
    };
    ws.update(
        &team,
        TeamChanges {
            name: form.name,
            color,
            icon: form.icon,
            description: form.description,
            github_repo_full_name: form.github_repo_full_name,
        },
    )
    .await?;
    Ok(Redirect::back())
}
