use laravel::http::middleware::LimitUploads;
use laravel::prelude::*;

use super::{files, settings, widget};

/// Inside the `web` group's `Authenticate` routes.
pub fn routes(route: &mut Router) {
    route.get("/projects/{slug}/support", settings::show);
    route.post("/projects/{slug}/support", settings::store);
    route.post("/projects/{slug}/support/rotate", settings::rotate);
    route.get("/support/files/{file}", files::show);
}

/// Outside the `web` group and outside `api/*`: the form's own origins answer its CORS, not the
/// application's configuration.
pub fn public(route: &mut Router) {
    route.get("/widget/v1.js", widget::script);
    route.options("/widget/v1/{key}/tickets", widget::preflight);
    route
        .post("/widget/v1/{key}/tickets", widget::store)
        .middleware(LimitUploads::megabytes(16));
}
