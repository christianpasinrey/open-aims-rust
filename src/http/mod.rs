pub mod guards;
pub mod handlers;
pub mod middleware;
pub mod route_id;
pub mod toast;

use laravel::http::{HeaderValue, header};
use laravel::prelude::*;

/// `Cache-Control: no-store` on a response that carries a secret or a one-time value.
pub fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
