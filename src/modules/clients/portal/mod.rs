//! The portal, where a client's contact follows their projects and comments. Everything it reads and
//! writes goes through [`ClientPortal`](crate::core::portal::ClientPortal).

pub mod home;
pub mod invitation;
pub mod offers;
mod present;
pub mod project;
pub mod task;
