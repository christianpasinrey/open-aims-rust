//! What the form embedded in a client's app talks to: no session, no cookies, no CSRF. The origin check
//! only keeps other sites from using the form (outside a browser it can be forged); what holds abuse
//! back are the limits per address and per form, the hidden field and the sizes.

use laravel::http::header::{self, HeaderMap};
use laravel::http::{StatusCode, UploadedFile};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::time::ToSpan;
use laravel::validation::InvalidInput;
use serde_json::json;

use super::intake::{self, Submission};
use super::models::{IMPROVEMENT, INCIDENT, QUESTION, SupportWidget};
use super::{identity, images};
use crate::core::workspace::CurrentWorkspace;

const SCRIPT: &str = include_str!("../../../resources/widget/aims-widget-v1.js");

const PER_ADDRESS: u32 = 10;
const PER_WIDGET: Limit = Limit::per_hour(300);

pub async fn script() -> Response {
    SCRIPT
        .into_response()
        .with_header("content-type", "application/javascript; charset=UTF-8")
        .with_header("cache-control", "public, max-age=3600")
        .with_header("access-control-allow-origin", "*")
        .with_header("x-content-type-options", "nosniff")
}

pub async fn preflight(Params(key): Params<String>, headers: HeaderMap) -> laravel::Result<Response> {
    let (_, widget) = named(&key).await?;
    let origin = origin_of(&headers);
    if !widget.allows(origin) {
        return Ok(StatusCode::NO_CONTENT.into_response().with_header("vary", "Origin"));
    }
    Ok(readable_by(origin, StatusCode::NO_CONTENT.into_response())
        .with_header("access-control-allow-methods", "POST, OPTIONS")
        .with_header("access-control-allow-headers", "Content-Type, Accept")
        .with_header("access-control-max-age", "600"))
}

#[laravel::input]
#[validate(anyone)]
struct NewTicket {
    #[validate(required, one_of([INCIDENT, QUESTION, IMPROVEMENT]))]
    kind: String,
    #[validate(required, max_length(200))]
    title: String,
    #[validate(required, max_length(10000))]
    description: String,
    #[validate(required_without(identity), max_length(120))]
    name: Option<String>,
    #[validate(required_without(identity), email, max_length(255))]
    email: Option<String>,
    #[validate(max_length(4096))]
    identity: Option<String>,
    #[validate(max_length(2048))]
    page_url: Option<String>,
    #[validate(max_length(500))]
    user_agent: Option<String>,
    #[validate(max_length(64))]
    app_version: Option<String>,
    #[validate(max_length(32))]
    viewport: Option<String>,
    #[validate(max_items(3), mimes("png", "jpg", "webp"), max_kilobytes(5120))]
    screenshots: Option<Vec<UploadedFile>>,
    /// Hidden in the form: only a bot fills it.
    website: Option<String>,
}

pub async fn store(Params(key): Params<String>, request: Request) -> laravel::Result<Response> {
    let (ws, widget) = named(&key).await?;
    let origin = origin_of(request.headers()).to_owned();
    if !widget.allows(&origin) {
        let refusal = json!({ "message": laravel::lang::get!("Origin not allowed.") });
        return Ok((StatusCode::FORBIDDEN, Json(refusal))
            .into_response()
            .with_header("vary", "Origin"));
    }
    let answer = match receive(&ws, &widget, request).await {
        Ok(answer) => answer,
        Err(error) => match error.downcast_ref::<InvalidInput>() {
            Some(invalid) => {
                let message = invalid.errors().values().flatten().next().cloned().unwrap_or_default();
                let body = json!({ "message": message, "errors": invalid.errors() });
                (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response()
            }
            None => return Err(error),
        },
    };
    Ok(readable_by(&origin, answer))
}

async fn receive(ws: &CurrentWorkspace, widget: &SupportWidget, request: Request) -> laravel::Result<Response> {
    let by_address = format!("support-widget:{}:{}", widget.id, request.ip_network());
    let by_widget = format!("support-widget:{}", widget.id);
    if rate_limit::attempt(&by_address, Limit::per(PER_ADDRESS, 10.minutes()))
        .await?
        .is_err()
        || rate_limit::attempt(&by_widget, PER_WIDGET).await?.is_err()
    {
        let refusal = json!({ "message": laravel::lang::get!("Too many submissions. Try again in a while.") });
        return Ok((StatusCode::TOO_MANY_REQUESTS, Json(refusal)).into_response());
    }

    let form: NewTicket = request.validate().await?;
    let created = |identifier: Option<String>| {
        Ok((StatusCode::CREATED, Json(json!({ "identifier": identifier }))).into_response())
    };
    if form.website.is_some_and(|website| !website.trim().is_empty()) {
        return created(None);
    }
    let identity = match form
        .identity
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        // Never taken as an unsigned one instead: the page would think it was accepted.
        Some(token) => Some(identity::verify(token, &widget.secret).await.ok_or_else(|| {
            InvalidInput::new().with(
                "identity",
                laravel::lang::get!("The signed identity is not valid or has expired."),
            )
        })?),
        None => None,
    };
    let images = images::clean(form.screenshots.unwrap_or_default()).await?;
    let sent = Submission {
        kind: form.kind,
        title: form.title,
        description: form.description,
        name: form.name,
        email: form.email,
        page_url: form.page_url,
        user_agent: form.user_agent,
        app_version: form.app_version,
        viewport: form.viewport,
        identity,
    };
    created(Some(intake::receive(ws, widget, sent, images).await?))
}

async fn named(key: &str) -> laravel::Result<(CurrentWorkspace, SupportWidget)> {
    intake::open(key).await?.ok_or_else(|| laravel::abort(404))
}

fn origin_of(headers: &HeaderMap) -> &str {
    headers
        .get(header::ORIGIN)
        .and_then(|origin| origin.to_str().ok())
        .unwrap_or_default()
}

fn readable_by(origin: &str, response: Response) -> Response {
    response
        .with_header("access-control-allow-origin", origin)
        .with_header("vary", "Origin")
}
