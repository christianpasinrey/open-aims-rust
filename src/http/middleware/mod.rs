mod appearance;
mod handle_inertia_requests;
pub mod password_confirmation;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use appearance::handle_appearance;
pub use handle_inertia_requests::{HandleInertiaRequests, share_workspace};
pub use password_confirmation::require_password;

pub use crate::core::workspace::resolve_workspace;

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}
