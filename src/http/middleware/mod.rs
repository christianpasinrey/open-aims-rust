mod appearance;
mod client_confinement;
mod handle_inertia_requests;
mod onboarding_gate;
pub mod password_confirmation;
mod response_headers;

pub use appearance::handle_appearance;
pub use client_confinement::confine_clients;
pub use handle_inertia_requests::{HandleInertiaRequests, share_workspace, workspace_color};
pub use onboarding_gate::require_workspace;
pub use password_confirmation::require_password;
pub use response_headers::{pin_https, security_headers};

pub use crate::core::workspace::resolve_workspace;
