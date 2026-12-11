use laravel::auth::Auth;
use laravel::inertia;
use laravel::prelude::*;

use crate::models::User;

pub async fn show(auth: Auth<User>) -> laravel::Result<Response> {
    if auth.check().await? {
        return Ok(Redirect::to("/issues").into_response());
    }

    Ok(inertia::render("Welcome", ()).into_response())
}
