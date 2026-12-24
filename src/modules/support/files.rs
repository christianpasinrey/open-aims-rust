use laravel::prelude::*;
use laravel::storage;

use crate::core::portal::support_file;
use crate::http::route_id::route_id_or_404;
use crate::models::User;

/// A screenshot, for the team and for the client's contacts; a `404` for anybody else.
pub async fn show(user: Authenticated<User>, Params(file): Params<String>) -> laravel::Result<Response> {
    let not_found = || laravel::abort(404);
    let id = route_id_or_404(&file)?.ok_or_else(not_found)?;
    let file = support_file(&user, id).await?.ok_or_else(not_found)?;
    let extension = file.path.rsplit('.').next().unwrap_or_default();
    let name = format!("captura-{}.{extension}", file.id);

    Ok(storage::disk(&file.disk)?
        .response(&file.path)?
        .name(&name)
        .content_type(&file.mime)
        .into_response()
        .with_header("x-content-type-options", "nosniff")
        .with_header("content-security-policy", "sandbox")
        .with_header("cache-control", "private, max-age=600"))
}
