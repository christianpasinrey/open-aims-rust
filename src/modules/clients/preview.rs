//! "Ver como cliente": a member looks at a client's portal with their own session, which only
//! remembers the client. `enter_portal` checks the access on every request.

use laravel::prelude::*;

use super::lookup::{NOT_ALLOWED, client_by_id};
use super::show;
use crate::core::portal::PREVIEW_KEY;
use crate::core::workspace::CurrentWorkspace;

pub async fn store(
    ws: CurrentWorkspace,
    Params(client): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    ws.require_editor(NOT_ALLOWED)?;
    let client = client_by_id(&ws, &client).await?;
    if client.archived_at.is_some() {
        return Err(laravel::abort_with(
            409,
            laravel::lang::get!("This client is archived: it has no portal."),
        ));
    }
    request.session()?.put(PREVIEW_KEY, client.id);

    Ok(Redirect::to("/portal"))
}

pub async fn destroy(
    ws: CurrentWorkspace,
    Params(client): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    request.session()?.forget(PREVIEW_KEY);
    let client = client_by_id(&ws, &client).await?;

    Ok(Redirect::route(show::show, client.id))
}
