//! PHP's `CycleResourceController`: add a link or an uploaded file to a cycle, and remove one.
//!
//! Like a project's resources but with no activity (decision D52) and PHP's own team rule: the team
//! is `?team=KEY` or the body's `team`, and without one the workspace's first team by id. Every
//! write locks the cycle first.

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use serde_json::Value;

use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::modules::cycles::lookup::{CycleLookupError, cycle_by_number, route_number};
use crate::modules::cycles::models::{Cycle, CycleResource};
use crate::modules::media::files;
use crate::modules::media::forms::{FileForm, Kind, LinkForm, file_display_name};
use crate::modules::teams::models::Team;

#[derive(Fill)]
#[fills(CycleResource)]
struct NewResource {
    cycle_id: u64,
    kind: String,
    name: String,
    url: Option<String>,
    created_by_user_id: u64,
}

/// `team` as the query string carries it, whatever it is: PHP's `$request->query('team')`.
#[laravel::query]
struct TeamParam {
    team: Option<Value>,
}

/// `team` as the body carries it.
#[laravel::input]
struct TeamField {
    team: Option<Value>,
}

/// PHP's `teamFromRequest`: `query('team') ?? input('team')`; anything but a non-empty string is
/// "no team" and means the workspace's first team by id.
async fn team_of(ws: &CurrentWorkspace, request: &Request) -> laravel::Result<Team> {
    let from_query: TeamParam = request.query().await?;
    let named = match from_query.team {
        Some(value) => value,
        None => request.parse::<TeamField>()?.team.unwrap_or(Value::Null),
    };
    let team = match named.as_str().filter(|key| !key.is_empty()) {
        Some(key) => {
            ws.query::<Team>()
                .filter(Team::key.eq(key.to_ascii_uppercase()))
                .first()
                .await?
        }
        None => ws.query::<Team>().order_by(Team::id).first().await?,
    };
    team.ok_or_else(|| CycleLookupError::TeamNotFound.into())
}

async fn cycle_of(ws: &CurrentWorkspace, request: &Request, number: &str) -> laravel::Result<Cycle> {
    let number = route_number(number)?;
    let team = team_of(ws, request).await?;
    let cycle = match number {
        Some(number) => cycle_by_number(ws, &team, number).await?,
        None => None,
    };
    cycle.ok_or_else(|| CycleLookupError::CycleNotFound.into())
}

/// `POST /cycles/{number}/resources`.
pub async fn store(
    ws: CurrentWorkspace,
    Params(number): Params<String>,
    mut request: Request,
) -> laravel::Result<Redirect> {
    request.load_input().await?;
    let cycle = cycle_of(&ws, &request, &number).await?;

    let kind: Kind = request.parse()?;
    match kind.kind.as_ref().and_then(Value::as_str) {
        Some("link") => {
            add_link(&ws, &cycle, request.validate().await?).await?;
        }
        Some("file") => add_file(&ws, &cycle, request.validate().await?).await?,
        _ => {
            return Err(laravel::abort_with(
                422,
                laravel::lang::get!(r#"Resource type must be "file" or "link"."#),
            ));
        }
    }

    Ok(Redirect::back())
}

pub(crate) async fn add_link(ws: &CurrentWorkspace, cycle: &Cycle, form: LinkForm) -> laravel::Result<CycleResource> {
    let user_id = ws.user_id();
    db::transaction(async |_| {
        let locked = ws.lock(cycle).await?;
        ws.create(NewResource {
            cycle_id: locked.id,
            kind: "link".to_owned(),
            name: form.name,
            url: Some(form.url),
            created_by_user_id: user_id,
        })
        .await
    })
    .await
}

async fn add_file(ws: &CurrentWorkspace, cycle: &Cycle, form: FileForm) -> laravel::Result<()> {
    let display_name = file_display_name(&form)?;

    let user_id = ws.user_id();
    files::transaction(async |written| {
        let locked = ws.lock(cycle).await?;
        let resource = ws
            .create(NewResource {
                cycle_id: locked.id,
                kind: "file".to_owned(),
                name: display_name,
                url: None,
                created_by_user_id: user_id,
            })
            .await?;
        files::attach(ws, &resource, &form.file, written).await.map(|_| ())
    })
    .await
}

/// `DELETE /cycles/{number}/resources/{id}`: the resource must be this cycle's.
pub async fn destroy(
    ws: CurrentWorkspace,
    Params((number, id)): Params<(String, String)>,
    mut request: Request,
) -> laravel::Result<Redirect> {
    let id = route_id_or_404(&id)?;
    // The `team` of the body counts as for a POST. The extractor has read the body already; loading
    // it again is a no-op that keeps this handler independent of that.
    request.load_input().await?;
    let cycle = cycle_of(&ws, &request, &number).await?;
    remove(&ws, &cycle, id.unwrap_or(0)).await?;

    Ok(Redirect::back())
}

/// Removes the resource `id` of `cycle`, and its file: a `404` when it is not this cycle's.
pub(crate) async fn remove(ws: &CurrentWorkspace, cycle: &Cycle, id: u64) -> laravel::Result<()> {
    let removed = db::transaction(async |_| {
        let locked = ws.lock(cycle).await?;
        // The id comes from the URL: it is looked up with a plain read under the locked cycle, so an id
        // that names no resource of the cycle (another workspace's, or none) never reaches a locking
        // read (no record or gap lock on rows it does not own; task 4.1, 3.13 m7). Then the row found
        // is read again `FOR UPDATE`, a current read: the cycle's lock statement carries the door's
        // scope as a subquery on `teams`, a consistent read that may open this transaction's snapshot
        // before the lock wait ends, so the plain read may still see a resource a concurrent delete
        // removed while this one waited; the current read does not, and that delete is a 404 (final
        // review m7). The project's lock has no subquery (`projects.workspace_id` is its own column).
        let not_found = || laravel::abort_with(404, laravel::lang::get!("Resource not found."));
        let found = ws
            .query::<CycleResource>()
            .filter(CycleResource::cycle_id.eq(locked.id) & CycleResource::id.eq(id))
            .first()
            .await?
            .ok_or_else(not_found)?;
        let resource = ws
            .query::<CycleResource>()
            .filter(CycleResource::cycle_id.eq(locked.id) & CycleResource::id.eq(found.id))
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(not_found)?;
        let media = files::delete_media_of(ws, &resource).await?;
        ws.force_delete(&resource).await?;
        Ok(media)
    })
    .await?;
    files::remove_files(&removed).await;
    Ok(())
}
