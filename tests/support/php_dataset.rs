//! The dump's dataset (`php_dump`) as the MCP tests use it: both workspaces by fixture user name,
//! and each seeded user's door.

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use laravel::Application;

use super::php_dump::{DumpWorkspace, php_dump_dataset};

pub type Seeded = DumpWorkspace;

pub struct PhpDataset {
    pub a: Seeded,
    pub b: Seeded,
}

impl PhpDataset {
    /// The user a fixture case runs `as` (`user_a` or `user_b`).
    pub fn user(&self, name: &str) -> &User {
        match name {
            "user_a" => &self.a.user,
            "user_b" => &self.b.user,
            other => panic!("unknown fixture user {other}"),
        }
    }
}

impl DumpWorkspace {
    /// The door the seeded user opens into their workspace.
    pub async fn door(&self) -> laravel::Result<CurrentWorkspace> {
        Ok(CurrentWorkspace::for_member(self.workspace.clone(), self.user.id)
            .await?
            .expect("the seeded user is a member"))
    }
}

/// Seeds the dump's dataset and leaves the clock at the dump's request time.
pub async fn php_dataset(app: &Application) -> laravel::Result<PhpDataset> {
    let (a, b) = php_dump_dataset(app).await?;
    Ok(PhpDataset { a, b })
}
