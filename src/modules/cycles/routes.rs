use laravel::http::middleware::{LimitUploads, Timeout};
use laravel::prelude::*;
use laravel::time::ToSpan;

use crate::modules::cycles::{list, resources, show, write};
use crate::modules::media::files::{UPLOAD_LIMIT_MB, UPLOAD_TIMEOUT_SECONDS};

/// Registered inside the `web` group's `Authenticate` routes: PHP's `['web', 'auth', 'verified']`.
pub fn routes(route: &mut Router) {
    route.get("/cycles", list::index);
    route.post("/cycles", write::store);
    route.get("/cycles/{number}", show::show);
    route.patch("/cycles/{number}", write::update);
    route.post("/cycles/{number}/close", write::close);

    // An upload route: the same body limit and timeout as the issue resources (see `media::files`).
    route
        .post("/cycles/{number}/resources", resources::store)
        .middleware(LimitUploads::megabytes(UPLOAD_LIMIT_MB))
        .middleware(Timeout::after(UPLOAD_TIMEOUT_SECONDS.seconds()));
    route.delete("/cycles/{number}/resources/{id}", resources::destroy);
}
