mod appearance;
mod handle_inertia_requests;
mod onboarding_gate;
pub mod password_confirmation;

pub use appearance::handle_appearance;
pub use handle_inertia_requests::{HandleInertiaRequests, share_workspace, workspace_color};
pub use onboarding_gate::require_workspace;
pub use password_confirmation::require_password;

pub use crate::core::workspace::resolve_workspace;
