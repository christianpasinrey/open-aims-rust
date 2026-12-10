use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::User;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;

        // `workspace` and `user_workspaces` carry the PHP app's guest values until workspaces are
        // ported; `sidebarOpen` is true when the PHP sidebar cookie is absent.
        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({ "user": user }),
            workspace => Value::Null,
            user_workspaces => Value::Null,
            sidebarOpen => true,
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
