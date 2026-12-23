use laravel::prelude::*;
use laravel::storage;

use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::modules::media::files::{ATTACHMENT, DISK, path_of};
use crate::modules::media::models::{Media, owner_class};

/// The file attached to a resource, for members of its workspace and always as a download: what a
/// member uploads must never run, or even render, on the app's own origin.
pub async fn show(ws: CurrentWorkspace, Params((kind, id)): Params<(String, String)>) -> laravel::Result<Response> {
    let (Some(owner), Some(id)) = (owner_class(&kind), route_id_or_404(&id)?) else {
        return Err(laravel::abort(404));
    };
    let Some(media) = ws
        .query::<Media>()
        .filter(Media::model_type.eq(owner) & Media::model_id.eq(id))
        .filter(Media::collection_name.eq(ATTACHMENT))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    let file = storage::disk(DISK)?
        .download(&path_of(&media))?
        .name(&media.name)
        .content_type("application/octet-stream");
    Ok(file
        .into_response()
        .with_header("content-security-policy", "sandbox")
        .with_header("cache-control", "max-age=600, private"))
}
