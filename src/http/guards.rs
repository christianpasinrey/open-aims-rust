use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;

use crate::models::User;

/// The guard for `/mcp`. Session-less routes need a request guard; until bearer tokens are
/// ported it authenticates nobody, so every real request gets the `401` PHP sends to guests.
#[singleton]
pub struct McpTokens;

impl RequestGuard for McpTokens {
    type User = User;

    async fn user(&self, _request: &Request) -> laravel::Result<Option<User>> {
        Ok(None)
    }
}
