use laravel::prelude::*;

use crate::modules::media::handlers;

/// Registered inside the `web` group's `Authenticate` routes.
pub fn routes(route: &mut Router) {
    route.get("/files/{kind}/{id}", handlers::show);
}
