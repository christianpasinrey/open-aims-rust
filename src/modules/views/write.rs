//! PHP's `IssueViewWriteController`: create a view, edit and delete one (its owner only), and flip
//! the `is_favorite` flag of one the caller can see. Any member may write, a guest too (no policy in
//! PHP, decision D21).
//!
//! Visibility is [`lookup`]'s: a foreign id, a personal view of another member and a view that does
//! not exist all answer `404 View not found.`, before any validation. `is_favorite` is one flag on
//! the row, shared by everyone who can see the view (decision D39, as PHP).

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, Sometimes};
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::modules::teams::models::Team;
use crate::modules::views::filters::{FiltersShape, MaxBytes, as_php_array};
use crate::modules::views::lookup::{gone_since_read, not_found, own_view, visible_view};
use crate::modules::views::models::IssueView;

/// The `text` column's size in bytes: PHP's insert past it is a `500`.
const TEXT_BYTES: usize = 65_535;

#[derive(Fill)]
#[fills(IssueView)]
pub(crate) struct NewView {
    pub owner_user_id: u64,
    pub name: String,
    pub description: Option<String>,
    pub scope: String,
    pub team_id: Option<u64>,
    pub filters: Value,
    pub grouping: String,
    pub sorting: String,
}

#[laravel::input]
#[validate(authenticated)]
struct StoreView {
    #[validate(required, max_length(200), invalid = "The name field must be a string.")]
    name: String,
    #[validate(MaxBytes(TEXT_BYTES), invalid = "The description field must be a string.")]
    description: Option<String>,
    #[validate(
        required,
        one_of(["personal", "team", "workspace"]).message("The selected scope is invalid."),
        invalid = "The selected scope is invalid."
    )]
    scope: String,
    #[validate(max_length(16), invalid = "The team key field must be a string.")]
    team_key: Option<String>,
    #[validate(FiltersShape)]
    filters: Option<Value>,
    #[validate(max_length(32), invalid = "The grouping field must be a string.")]
    grouping: Option<String>,
    #[validate(max_length(32), invalid = "The sorting field must be a string.")]
    sorting: Option<String>,
}

/// The id of the workspace's team with this key (PHP upper-cases it; ASCII only).
async fn team_by_key(ws: &CurrentWorkspace, key: &str) -> laravel::Result<Option<u64>> {
    Ok(ws
        .query::<Team>()
        .filter(Team::key.eq(key.to_ascii_uppercase()))
        .first()
        .await?
        .map(|team| team.id))
}

/// `POST /views`: the owner is the caller; `team_key` counts only for the `team` scope (an unknown
/// key is no team); the filters are kept as sent, `[]` for none.
pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    let form: StoreView = request.validate().await?;
    let team_id = match form.team_key.as_deref() {
        // PHP's `! empty()`: `"0"` is no key either.
        Some(key) if form.scope == "team" && !key.is_empty() && key != "0" => team_by_key(&ws, key).await?,
        _ => None,
    };
    let view = ws
        .create(NewView {
            owner_user_id: ws.user_id(),
            name: form.name,
            description: form.description,
            scope: form.scope,
            team_id,
            filters: form.filters.map_or_else(|| json!([]), as_php_array),
            grouping: form.grouping.unwrap_or_else(|| "status".to_owned()),
            sorting: form.sorting.unwrap_or_else(|| "priority".to_owned()),
        })
        .await?;
    Ok(Redirect::to(format!("/views/{}", view.id)))
}

#[laravel::input]
#[validate(authenticated)]
struct EditView {
    #[validate(required, max_length(200), invalid = "The name field must be a string.")]
    name: Sometimes<String>,
    #[validate(MaxBytes(TEXT_BYTES), invalid = "The description field must be a string.")]
    description: Sometimes<Option<String>>,
    #[validate(
        required.message("The selected scope is invalid."),
        one_of(["personal", "team", "workspace"]).message("The selected scope is invalid."),
        invalid = "The selected scope is invalid."
    )]
    scope: Sometimes<String>,
    #[validate(max_length(16), invalid = "The team key field must be a string.")]
    team_key: Sometimes<Option<String>>,
    #[validate(FiltersShape)]
    filters: Sometimes<Option<Value>>,
    #[validate(required.message("The grouping field must be a string."), max_length(32), invalid = "The grouping field must be a string.")]
    grouping: Sometimes<String>,
    #[validate(required.message("The sorting field must be a string."), max_length(32), invalid = "The sorting field must be a string.")]
    sorting: Sometimes<String>,
}

#[derive(Fill)]
#[fills(IssueView)]
pub(crate) struct ViewChanges {
    pub name: Sometimes<String>,
    pub description: Sometimes<Option<String>>,
    pub scope: Sometimes<String>,
    pub team_id: Sometimes<Option<u64>>,
    pub filters: Sometimes<Value>,
    pub grouping: Sometimes<String>,
    pub sorting: Sometimes<String>,
}

/// `PATCH /views/{view}`: the owner's, `404` for anyone else before any validation. `team_key` sets
/// `team_id` whatever the scope (unknown or empty: no team); the column is `NOT NULL`, so a `null`
/// filters is refused here where PHP's insert fails with a `500`.
pub async fn update(ws: CurrentWorkspace, Params(view): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let id = route_id_or_404(&view)?;
    let view = own_view(&ws, id).await?.ok_or_else(not_found)?;
    let form: EditView = request.validate().await?;

    let filters = match form.filters {
        Sometimes::Missing => Sometimes::Missing,
        Sometimes::Present(Some(filters)) => Sometimes::Present(as_php_array(filters)),
        Sometimes::Present(None) => {
            return Err(InvalidInput::new()
                .with("filters", laravel::lang::get!("The filters field must be an array."))
                .into());
        }
    };
    let team_id = match form.team_key {
        Sometimes::Missing => Sometimes::Missing,
        Sometimes::Present(Some(key)) if !key.is_empty() => Sometimes::Present(team_by_key(&ws, &key).await?),
        Sometimes::Present(_) => Sometimes::Present(None),
    };
    ws.update(
        &view,
        ViewChanges {
            name: form.name,
            description: form.description,
            scope: form.scope,
            team_id,
            filters,
            grouping: form.grouping,
            sorting: form.sorting,
        },
    )
    .await
    .map_err(|error| gone_since_read(error, not_found))?;
    Ok(Redirect::back())
}

/// `DELETE /views/{view}`: a hard delete (PHP's view has no trash), the owner's alone.
pub async fn destroy(ws: CurrentWorkspace, Params(view): Params<String>) -> laravel::Result<Redirect> {
    let id = route_id_or_404(&view)?;
    let view = own_view(&ws, id).await?.ok_or_else(not_found)?;
    delete_view(&ws, &view).await?;
    Ok(Redirect::to("/views"))
}

/// The delete of a view the caller read through this door: one deleted since (another tab) is
/// `404 View not found.`, not the door's `403` (final review m1).
pub async fn delete_view(ws: &CurrentWorkspace, view: &IssueView) -> laravel::Result<()> {
    ws.force_delete(view)
        .await
        .map_err(|error| gone_since_read(error, not_found))
}

#[derive(Fill)]
#[fills(IssueView)]
struct Flag {
    is_favorite: bool,
    updated_at: Option<Timestamp>,
}

/// Sets the shared `is_favorite` flag of a view the caller can see and stamps `updated_at` even when
/// the flag does not change, as PHP's query `update` does. `false` when there is no such view for
/// the caller. `value` `None` flips the flag as stored now, under the row's lock.
pub async fn set_favorite_flag(ws: &CurrentWorkspace, id: u64, value: Option<bool>) -> laravel::Result<bool> {
    let Some(view) = visible_view(ws, Some(id)).await? else {
        return Ok(false);
    };
    db::transaction(async |_| {
        // Deleted since the read above: the route's `404 View not found.`, not the door's `403`.
        let locked = ws
            .lock(&view)
            .await
            .map_err(|error| gone_since_read(error, not_found))?;
        ws.update(
            &locked,
            Flag {
                is_favorite: value.unwrap_or(!locked.is_favorite),
                updated_at: Some(laravel::now().timestamp()),
            },
        )
        .await?;
        Ok(true)
    })
    .await
}

/// `POST /views/{view}/favorite`: anyone who can see the view flips its flag for everyone.
pub async fn favorite(ws: CurrentWorkspace, Params(view): Params<String>) -> laravel::Result<Redirect> {
    let id = route_id_or_404(&view)?.ok_or_else(not_found)?;
    if !set_favorite_flag(&ws, id, None).await? {
        return Err(not_found());
    }
    Ok(Redirect::back())
}
