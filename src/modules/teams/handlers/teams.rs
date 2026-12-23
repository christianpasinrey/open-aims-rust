//! PHP's `TeamListController`, `TeamSettingsController` and `TeamWriteController`.

use laravel::inertia::{self, props};
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes, ValidationError};
use serde_json::json;

use super::team_by_key;
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::{Team, TeamMember};
use crate::modules::teams::provisioner::{NewTeam, create_team, key_exists, key_taken, normalize_key};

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
                "sprint_length_weeks": team.sprint_length_weeks,
                "sprint_start_weekday": team.sprint_start_weekday,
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

/// `POST /teams`: owners and admins only. The key is unique per workspace (checked on what is
/// stored: the normalised key, which PHP does not check, see the deviation in the notes).
pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    ws.require_admin("Only owners or admins can create teams.")?;

    let probe: KeyProbe = request.parse()?;
    let taken = match probe.key.as_deref() {
        Some(key) if !key.is_empty() => key_exists(&ws, &normalize_key(key)).await?,
        _ => false,
    };

    let form = match request.validate::<StoreTeam>().await {
        Ok(form) if !taken => form,
        Ok(_) => return Err(key_taken(None).into()),
        Err(ValidationError::Invalid(errors)) if taken => return Err(key_taken(Some(errors)).into()),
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
    #[validate(required, between(1, 8))]
    sprint_length_weeks: Sometimes<u8>,
    #[validate(required, between(1, 7))]
    sprint_start_weekday: Sometimes<u8>,
}

#[derive(Default, Fill)]
#[fills(Team)]
pub(crate) struct TeamChanges {
    pub name: Sometimes<String>,
    pub color: Sometimes<String>,
    pub icon: Sometimes<Option<String>>,
    pub description: Sometimes<Option<String>>,
    pub github_repo_full_name: Sometimes<Option<String>>,
    pub sprint_length_weeks: Sometimes<u8>,
    pub sprint_start_weekday: Sometimes<u8>,
}

/// `PATCH /teams/{key}`: owners and admins only (ruling D121). The key never
/// changes: it is part of every issue's identifier.
pub async fn update(ws: CurrentWorkspace, Params(key): Params<String>, request: Request) -> laravel::Result<Redirect> {
    ws.require_admin("Solo los administradores pueden cambiar los ajustes del equipo.")?;
    let team = team_by_key(&ws, &key).await?;
    let form: EditTeam = request.validate().await?;

    let color = match form.color {
        Sometimes::Missing => Sometimes::Missing,
        // `nullable` in PHP's rules, but the column is not: PHP fails saving it (a 500). A validation error here.
        Sometimes::Present(None) => {
            return Err(InvalidInput::new()
                .with("color", laravel::lang::get!("The color field is required."))
                .into());
        }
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
            sprint_length_weeks: form.sprint_length_weeks,
            sprint_start_weekday: form.sprint_start_weekday,
        },
    )
    .await?;
    Ok(Redirect::back())
}
