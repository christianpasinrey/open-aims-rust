//! Personal tokens, as PHP's `PersonalTokenController`: JSON for the Developer page.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::Valid;
use serde_json::{Value, json};

use crate::models::User;
use crate::models::php_date::iso8601;
use crate::oauth::models::PersonalToken;
use crate::oauth::personal_tokens;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    let tokens = personal_tokens::live_tokens_of(user.id).await?;

    Ok(Json(
        json!({ "tokens": tokens.iter().map(token_json).collect::<Vec<_>>() }),
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewPersonalToken {
    #[validate(required, max_length(60))]
    name: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<NewPersonalToken>,
) -> laravel::Result<Response> {
    let (token, secret) = personal_tokens::issue(user.id, &form.name).await?;

    let mut body = token_json(&token);
    // The only time the secret leaves the server...
    body["token"] = json!(secret);

    Ok((StatusCode::CREATED, Json(body)).into_response())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(token_id): Params<String>,
) -> laravel::Result<StatusCode> {
    let revoked = match token_id.parse() {
        Ok(id) => personal_tokens::revoke(user.id, id).await?,
        Err(_) => false,
    };
    if !revoked {
        return Err(laravel::abort(404));
    }

    Ok(StatusCode::NO_CONTENT)
}

fn token_json(token: &PersonalToken) -> Value {
    json!({
        "id": token.id.to_string(),
        "name": token.name,
        "created_at": token.created_at.as_ref().map(iso8601),
        "expires_at": iso8601(&token.expires_at),
    })
}
