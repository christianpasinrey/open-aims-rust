//! PHP's `FavouriteController`: star and unstar (`POST /favourites/toggle`), reorder
//! (`PATCH /favourites/{id}`) and remove (`DELETE /favourites/{id}`) a user's favourites of one
//! workspace. A favourite is its user's alone: another user's, another workspace's and a missing one
//! all answer `404 Favourite not found.`.
//!
//! The sidebar's own list is `HandleInertiaRequests`' (already ported); a favourite's `href` is
//! stored as sent (decision D40) and the frontend renders it through `safeFavouriteHref`. Nothing
//! on the server redirects to it.

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes};
use serde_json::json;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::favourites::models::UserFavourite;
use crate::modules::views::lookup::{gone_since_read, not_found as view_not_found, visible_view};
use crate::modules::views::write::set_favorite_flag;
use crate::modules::workspaces::models::WorkspaceMember;

const NOT_FOUND: &str = "Favourite not found.";

#[laravel::input]
#[validate(authenticated)]
struct ToggleFavourite {
    #[validate(
        required,
        one_of("view", "issue", "project", "cycle", "team_view", "inbox", "page").message("The selected kind is invalid."),
        invalid = "The kind field must be a string."
    )]
    kind: String,
    #[validate(max_length(255), invalid = "The target type field must be a string.")]
    target_type: Option<String>,
    #[validate(min_value(0), invalid = "The target id field must be an integer.")]
    target_id: Option<i64>,
    #[validate(required, max_length(500), invalid = "The href field must be a string.")]
    href: String,
    #[validate(required, max_length(200), invalid = "The label field must be a string.")]
    label: String,
    #[validate(max_length(64), invalid = "The icon field must be a string.")]
    icon: Option<String>,
    #[validate(max_length(32), invalid = "The color field must be a string.")]
    color: Option<String>,
}

#[derive(Fill)]
#[fills(UserFavourite)]
struct NewFavourite {
    user_id: u64,
    kind: String,
    target_type: Option<String>,
    target_id: Option<u64>,
    label: String,
    icon: Option<String>,
    color: Option<String>,
    href: String,
    sort_order: u32,
}

/// `POST /favourites/toggle`: the row of (user, kind, target) goes if it is there, and is made if it
/// is not; without a `target_id` the row is found by its `href`. For `kind` `view` with a target the
/// view's shared `is_favorite` flag follows.
///
/// PHP reads, then writes, with nothing between: two taps at once leave two rows of a page favourite
/// (its unique key has a `NULL`) or fail on the key (decision D41). Here the caller's membership row
/// is locked first, so a user's toggles run one after the other.
///
/// A view the caller cannot see (another member's personal view, one of another workspace, one that
/// is not there) cannot be starred: it answers `404 View not found.`, the same for all three
/// (decision D39). A favourite already stored can still be removed.
pub async fn toggle(ws: CurrentWorkspace, request: Request) -> laravel::Result<Response> {
    let form: ToggleFavourite = request.validate().await?;
    let user_id = ws.user_id();
    let target_id = form.target_id.map(|id| u64::try_from(id).unwrap_or_default());
    let membership = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(user_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(403))?;

    let starred = db::transaction(async |_| {
        ws.lock(&membership).await?;
        let mut find = ws
            .query::<UserFavourite>()
            .filter(UserFavourite::user_id.eq(user_id) & UserFavourite::kind.eq(form.kind.as_str()));
        find = match target_id {
            Some(id) => find.filter(
                match &form.target_type {
                    Some(target_type) => UserFavourite::target_type.eq(target_type.as_str()),
                    None => UserFavourite::target_type.is_null(),
                } & UserFavourite::target_id.eq(id),
            ),
            None => find.filter(UserFavourite::target_id.is_null() & UserFavourite::href.eq(form.href.as_str())),
        };
        let view_target = target_id.filter(|_| form.kind == "view");

        if let Some(existing) = find.first().await? {
            ws.force_delete(&existing).await?;
            if let Some(id) = view_target {
                set_favorite_flag(&ws, id, Some(false)).await?;
            }
            return Ok(false);
        }
        if let Some(id) = view_target
            && visible_view(&ws, Some(id)).await?.is_none()
        {
            return Err(view_not_found());
        }
        ws.create(NewFavourite {
            user_id,
            kind: form.kind.clone(),
            target_type: form.target_type.clone(),
            target_id,
            label: form.label.clone(),
            icon: form.icon.clone(),
            color: form.color.clone(),
            href: form.href.clone(),
            sort_order: 0,
        })
        .await?;
        if let Some(id) = view_target {
            set_favorite_flag(&ws, id, Some(true)).await?;
        }
        Ok(true)
    })
    .await?;

    if request.wants_json() && request.header("x-inertia").is_none() {
        return Ok(Json(json!({ "starred": starred })).into_response());
    }
    Ok(Redirect::back().with("favourite_starred", starred).into_response())
}

/// The caller's own favourite with this id, in this workspace.
async fn own_favourite(ws: &CurrentWorkspace, raw: &str) -> laravel::Result<UserFavourite> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(laravel::abort(404));
    }
    let id: Option<u64> = raw.parse().ok();
    let found = match id {
        Some(id) => {
            ws.query::<UserFavourite>()
                .filter(UserFavourite::id.eq(id) & UserFavourite::user_id.eq(ws.user_id()))
                .first()
                .await?
        }
        None => None,
    };
    found.ok_or_else(|| laravel::abort_with(404, NOT_FOUND))
}

#[laravel::input]
#[validate(authenticated)]
struct EditFavourite {
    #[validate(
        required.message("The sort order field must be an integer."),
        min_value(0),
        max_value(4_294_967_295_i64),
        invalid = "The sort order field must be an integer."
    )]
    sort_order: Sometimes<i64>,
}

#[derive(Fill)]
#[fills(UserFavourite)]
struct FavouriteChanges {
    sort_order: Sometimes<u32>,
}

/// `PATCH /favourites/{id}`: only `sort_order` can change (`min:0`; the column's top is the `max`
/// where PHP's insert fails with a `500`).
pub async fn update(ws: CurrentWorkspace, Params(id): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let favourite = own_favourite(&ws, &id).await?;
    let form: EditFavourite = request.validate().await?;
    let sort_order = match form.sort_order {
        Sometimes::Present(order) => Sometimes::Present(u32::try_from(order).map_err(|_| {
            InvalidInput::new().with(
                "sort_order",
                "The sort order field must not be greater than 4294967295.",
            )
        })?),
        Sometimes::Missing => Sometimes::Missing,
    };
    // Removed since the read above (a toggle, another tab): `404 Favourite not found.` (final review m1).
    ws.update(&favourite, FavouriteChanges { sort_order })
        .await
        .map_err(|error| gone_since_read(error, || laravel::abort_with(404, NOT_FOUND)))?;
    Ok(Redirect::back())
}

/// `DELETE /favourites/{id}`: a favourite of a view also clears the view's shared flag, when the
/// caller can see that view.
pub async fn destroy(ws: CurrentWorkspace, Params(id): Params<String>) -> laravel::Result<Redirect> {
    let favourite = own_favourite(&ws, &id).await?;
    let membership = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(ws.user_id()))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    db::transaction(async |_| {
        ws.lock(&membership).await?;
        // A toggle of the same user may have removed it since it was read: that is a not found.
        let favourite = ws
            .query::<UserFavourite>()
            .filter(UserFavourite::id.eq(favourite.id) & UserFavourite::user_id.eq(ws.user_id()))
            .first()
            .await?
            .ok_or_else(|| laravel::abort_with(404, NOT_FOUND))?;
        ws.force_delete(&favourite).await?;
        if let (true, Some(view)) = (favourite.kind == "view", favourite.target_id) {
            set_favorite_flag(&ws, view, Some(false)).await?;
        }
        Ok(())
    })
    .await?;
    Ok(Redirect::back())
}
