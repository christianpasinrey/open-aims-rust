//! The OAuth endpoints. `register`, `token`, `revoke` and the two metadata documents run without
//! a session (no cookies, no CSRF), like `/mcp`; `authorize` runs in the `web` group.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::http::{HeaderValue, header};
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use url::Url;

use super::models::OAuthClient;
use super::tokens::{self, Approval, CodeExchange, Issued, Requester};
use super::{ADVERTISED_SCOPE, ErrorKind, OAuthError, issuer, no_store, normalise_scope, pkce, redirect_uri};
use crate::models::User;

const PENDING: &str = "oauth_authorization";
const PENDING_LIFETIME_SECONDS: i64 = 600;
const MAX_REDIRECT_URIS: usize = 10;
const GRANT_TYPES: [&str; 2] = ["authorization_code", "refresh_token"];

/// RFC 9728, with the fields laravel/mcp's `protectedResourceMetadata('')` sends.
pub async fn protected_resource() -> Json<Value> {
    protected_resource_metadata("")
}

/// The path-inserted form (`/.well-known/oauth-protected-resource/mcp`) that clients derive from
/// the resource URL: the same document, naming `<app>/<path>` as the resource, as PHP does.
pub async fn nested_protected_resource(Params(path): Params<String>) -> Json<Value> {
    protected_resource_metadata(&path)
}

/// PHP answers every path-inserted form with the root document.
pub async fn nested_authorization_server(Params(_path): Params<String>) -> Json<Value> {
    authorization_server().await
}

fn protected_resource_metadata(path: &str) -> Json<Value> {
    let path = path.trim_matches('/');
    let resource = if path.is_empty() {
        issuer()
    } else {
        format!("{}/{path}", issuer())
    };

    Json(json!({
        "resource": resource,
        "authorization_servers": [issuer()],
        "scopes_supported": [ADVERTISED_SCOPE],
    }))
}

/// RFC 8414, with the fields laravel/mcp's `authorizationServerMetadata` sends, plus the two this
/// server adds: its revocation endpoint and RFC 9207's `iss` parameter.
pub async fn authorization_server() -> Json<Value> {
    let issuer = issuer();

    Json(json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth/authorize"),
        "token_endpoint": format!("{issuer}/oauth/token"),
        "registration_endpoint": format!("{issuer}/oauth/register"),
        "revocation_endpoint": format!("{issuer}/oauth/revoke"),
        "response_types_supported": ["code"],
        "code_challenge_methods_supported": [pkce::METHOD],
        "scopes_supported": [ADVERTISED_SCOPE],
        "grant_types_supported": GRANT_TYPES,
        "authorization_response_iss_parameter_supported": true,
    }))
}

/// RFC 7591 registration, as laravel/mcp's `OAuthRegisterController`: every client is public,
/// whatever `token_endpoint_auth_method` it asks for.
pub async fn register(request: Request) -> laravel::Result<Response> {
    let metadata: Value = request
        .content()
        .and_then(|body| serde_json::from_slice(body).ok())
        .unwrap_or(Value::Null);

    let redirect_uris = match registrable_redirect_uris(&metadata["redirect_uris"]) {
        Ok(uris) => uris,
        Err(error) => return Ok(Response::new(error)),
    };
    let Some(name) = client_name(&metadata) else {
        return Ok(Response::new(
            ErrorKind::InvalidClientMetadata.with("The client_name field is required."),
        ));
    };

    let client = create!(OAuthClient {
        id: laravel::str::uuid().to_string(),
        name: name,
        redirect_uris: laravel::db::Json(redirect_uris),
    })
    .await?;

    Ok(Response::new(Json(json!({
        "client_id": client.id,
        "grant_types": GRANT_TYPES,
        "response_types": ["code"],
        "redirect_uris": client.redirect_uris.0,
        "scope": ADVERTISED_SCOPE,
        "token_endpoint_auth_method": "none",
    }))))
}

/// The consent screen. Every failure is shown here, never redirected: before the user has seen
/// this page name the client, nothing goes to its redirect URI. Clients register themselves, so
/// an error redirect would make this origin an open redirector (RFC 9700 section 4.11).
pub async fn show(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let Some(params) = single_valued(request.uri().query().unwrap_or_default().as_bytes()) else {
        return Err(laravel::abort_with(
            400,
            laravel::lang::get!("The authorization request repeats a parameter."),
        ));
    };
    let client = match params.get("client_id") {
        Some(id) => OAuthClient::find(id.clone()).await?.filter(OAuthClient::is_active),
        None => None,
    };
    let Some(client) = client else {
        return Err(laravel::abort_with(
            400,
            laravel::lang::get!("The client is not registered."),
        ));
    };
    let Some(redirect_uri) = params
        .get("redirect_uri")
        .filter(|uri| redirect_uri::matches(&client.redirect_uris.0, uri))
    else {
        return Err(laravel::abort_with(
            400,
            laravel::lang::get!("The redirect URI is not registered for this client."),
        ));
    };
    let state = params.get("state").map(String::as_str);

    let code_challenge = match validate_request(&params) {
        Ok(code_challenge) => code_challenge,
        Err(error) => return Ok(request_error_page(&client, redirect_uri, &error)),
    };

    let pending = Pending {
        auth_token: tokens::generate(),
        user_id: user.id,
        client_id: client.id.clone(),
        redirect_uri: redirect_uri.clone(),
        code_challenge: code_challenge.to_owned(),
        state: state.map(str::to_owned),
        created_at: laravel::now().timestamp().as_second(),
    };
    request.session()?.put(PENDING, &pending);

    let mut response = Response::new(inertia::render(
        "oauth/Authorize",
        props! {
            client => json!({ "id": client.id, "name": client.name }),
            redirect_origin => redirect_origin(&pending.redirect_uri),
            redirect_uri => pending.redirect_uri,
            scope => super::SCOPE,
            auth_token => pending.auth_token,
        },
    ));
    // Stricter than the global SAMEORIGIN: nothing may frame the page that grants access...
    let headers = response.headers_mut();
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("frame-ancestors 'none'"),
    );

    Ok(no_store(response))
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConsentAnswer {
    #[validate(required)]
    decision: String,
    #[validate(required)]
    auth_token: String,
}

/// Approve or deny the request the session holds. The browser sends only the decision and the
/// request's one-time `auth_token`; everything the code is bound to stays server-side.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<ConsentAnswer>,
) -> laravel::Result<Response> {
    let pending: Option<Pending> = input.request().session()?.pull(PENDING);
    let Some(pending) = pending.filter(|pending| {
        pending.user_id == user.id
            && laravel::now().timestamp().as_second() - pending.created_at <= PENDING_LIFETIME_SECONDS
            && bool::from(pending.auth_token.as_bytes().ct_eq(input.auth_token.as_bytes()))
    }) else {
        return Err(laravel::abort_with(
            400,
            laravel::lang::get!("This authorization request has expired. Start again from the application."),
        ));
    };
    let Some(client) = OAuthClient::find(pending.client_id.clone())
        .await?
        .filter(OAuthClient::is_active)
    else {
        return Err(laravel::abort_with(
            400,
            laravel::lang::get!("The client is not registered."),
        ));
    };
    let state = pending.state.as_deref();

    if input.decision != "approve" {
        let denied = ErrorKind::AccessDenied.with("The user denied the request.");
        return back_to_client(&pending.redirect_uri, &error_params(&denied), state);
    }

    let code = tokens::create_code(Approval {
        client: &client,
        user_id: user.id,
        redirect_uri: &pending.redirect_uri,
        code_challenge: &pending.code_challenge,
    })
    .await?;

    back_to_client(&pending.redirect_uri, &[("code", code.as_str())], state)
}

/// RFC 6749 section 3.2, for public clients: `client_id` identifies the client.
pub async fn token(request: Request) -> laravel::Result<Response> {
    let params = match form_params(&request) {
        Ok(params) => params,
        Err(error) => return Ok(Response::new(error)),
    };
    if let Err(error) = known_client(params.get("client_id")).await? {
        return Ok(Response::new(error));
    }
    let client_id = &params["client_id"];
    // Per client and address, so one noisy sender can't exhaust another client's exchanges...
    let key = format!("oauth-token:{client_id}|{}", request.ip_network());
    rate_limit::attempt(&key, Limit::per_minute(60)).await??;
    let param = |name: &str| params.get(name).map(String::as_str);
    let requester = Requester {
        user_agent: request
            .header("user-agent")
            .map(|agent| agent.chars().take(500).collect()),
        ip: request.ip().to_string(),
    };

    let issued = match param("grant_type") {
        Some("authorization_code") => {
            let (Some(code), Some(redirect_uri)) = (param("code"), param("redirect_uri")) else {
                return Ok(Response::new(
                    ErrorKind::InvalidRequest.with("The code and redirect_uri fields are required."),
                ));
            };
            let exchange = CodeExchange {
                client_id,
                code,
                redirect_uri,
                code_verifier: param("code_verifier").unwrap_or_default(),
            };
            tokens::exchange_code(exchange, requester).await?
        }
        Some("refresh_token") => {
            let Some(refresh_token) = param("refresh_token") else {
                return Ok(Response::new(
                    ErrorKind::InvalidRequest.with("The refresh_token field is required."),
                ));
            };
            if param("scope").is_some() && normalise_scope(param("scope")).is_none() {
                return Ok(Response::new(
                    ErrorKind::InvalidScope.with("The scope is not available."),
                ));
            }
            tokens::refresh(client_id, refresh_token, requester).await?
        }
        Some(_) => Err(ErrorKind::UnsupportedGrantType.with("The grant type is not supported.")),
        None => Err(ErrorKind::InvalidRequest.with("The grant_type field is required.")),
    };

    Ok(match issued {
        Ok(issued) => token_response(issued),
        Err(error) => Response::new(error),
    })
}

/// RFC 7009: once the client is identified, the answer is `200` whether or not the token existed.
pub async fn revoke(request: Request) -> laravel::Result<Response> {
    let params = match form_params(&request) {
        Ok(params) => params,
        Err(error) => return Ok(Response::new(error)),
    };
    if let Err(error) = known_client(params.get("client_id")).await? {
        return Ok(Response::new(error));
    }

    if let Some(token) = params.get("token").filter(|token| !token.is_empty()) {
        tokens::revoke(&params["client_id"], token).await?;
    }

    Ok(no_store(Response::new(StatusCode::OK)))
}

/// The authorization request the consent screen is showing, kept in the session.
#[derive(Serialize, Deserialize)]
struct Pending {
    auth_token: String,
    user_id: u64,
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    state: Option<String>,
    /// Unix seconds; the consent is honoured for `PENDING_LIFETIME_SECONDS`.
    created_at: i64,
}

/// The checks whose failure may be reported to the (already validated) redirect URI.
fn validate_request(params: &HashMap<String, String>) -> Result<&str, OAuthError> {
    match params.get("response_type").map(String::as_str) {
        Some("code") => {}
        Some(_) => return Err(ErrorKind::UnsupportedResponseType.with("Only the code response type is supported.")),
        None => return Err(ErrorKind::InvalidRequest.with("The response_type field is required.")),
    }
    let Some(code_challenge) = params
        .get("code_challenge")
        .filter(|challenge| pkce::is_valid_challenge(challenge))
    else {
        return Err(ErrorKind::InvalidRequest.with("A PKCE code_challenge is required."));
    };
    if params.get("code_challenge_method").map(String::as_str) != Some(pkce::METHOD) {
        return Err(ErrorKind::InvalidRequest.with("The code_challenge_method must be S256."));
    }
    if normalise_scope(params.get("scope").map(String::as_str)).is_none() {
        return Err(ErrorKind::InvalidScope.with("The requested scope is not available."));
    }

    Ok(code_challenge)
}

/// Sends the browser back to a validated redirect URI with `params`, `state` and `iss`.
fn back_to_client(redirect_uri: &str, params: &[(&str, &str)], state: Option<&str>) -> laravel::Result<Response> {
    let mut url = Url::parse(redirect_uri)
        .map_err(|_| laravel::abort_with(400, laravel::lang::get!("The redirect URI is invalid.")))?;
    {
        let mut query = url.query_pairs_mut();
        for (name, value) in params {
            query.append_pair(name, value);
        }
        if let Some(state) = state {
            query.append_pair("state", state);
        }
        query.append_pair("iss", &issuer());
    }

    // An Inertia visit can't follow a redirect to another origin, or to a custom scheme...
    Ok(no_store(Response::new(inertia::location(url.as_str())?)))
}

fn error_params(error: &OAuthError) -> [(&'static str, &'static str); 2] {
    [("error", error.kind.code()), ("error_description", error.description)]
}

/// The framework's `Error` page (status 400, no link onwards) for a malformed authorization
/// request from a known client. It names the client and where it would have sent the user.
fn request_error_page(client: &OAuthClient, redirect_uri: &str, error: &OAuthError) -> Response {
    let origin = redirect_origin(redirect_uri);
    let message = format!(
        "“{}” sent an invalid authorization request ({}: {}). It would have returned you to {origin}. \
         Close this tab and start again from the application.",
        client.name,
        error.kind.code(),
        error.description,
    );

    Response::new(
        inertia::render(
            "Error",
            props! {
                error => json!({ "status": 400, "message": message }),
                oauth_error => json!({
                    "error": error.kind.code(),
                    "error_description": error.description,
                    "client": client.name,
                    "redirect_origin": origin,
                }),
            },
        )
        .with_status(400),
    )
}

/// Scheme and host (and port) of a redirect URI, in full: what the user must recognise. The
/// host is the parser's ASCII form, so an internationalised look-alike shows as `xn--…`.
fn redirect_origin(redirect_uri: &str) -> String {
    let Ok(url) = Url::parse(redirect_uri) else {
        return redirect_uri.to_owned();
    };

    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{}://{host}:{port}", url.scheme()),
        (Some(host), None) => format!("{}://{host}", url.scheme()),
        (None, _) => format!("{}:", url.scheme()),
    }
}

fn token_response(issued: Issued) -> Response {
    no_store(Response::new(Json(json!({
        "token_type": "Bearer",
        "expires_in": tokens::ACCESS_TOKEN_LIFETIME_SECONDS,
        "scope": super::SCOPE,
        "access_token": issued.access_token,
        "refresh_token": issued.refresh_token,
    }))))
}

/// PHP's rules (a non-empty list of strings, each a permitted redirect URI), capped at ten because
/// registration is unauthenticated.
fn registrable_redirect_uris(uris: &Value) -> Result<Vec<String>, OAuthError> {
    let invalid = ErrorKind::InvalidRedirectUri.with("The redirect_uris field must list 1 to 10 valid redirect URIs.");
    let Some(uris) = uris
        .as_array()
        .filter(|uris| (1..=MAX_REDIRECT_URIS).contains(&uris.len()))
    else {
        return Err(invalid);
    };

    uris.iter()
        .map(|uri| match uri.as_str() {
            Some(uri) if redirect_uri::is_registrable(uri) => Ok(uri.to_owned()),
            _ => Err(invalid.clone()),
        })
        .collect()
}

/// `client_name`, or PHP's fallback `name`: a string of 1 to 255 characters.
fn client_name(metadata: &Value) -> Option<String> {
    let valid = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty() && name.chars().count() <= 255)
            .map(str::to_owned)
    };

    match (&metadata["client_name"], &metadata["name"]) {
        (Value::Null, Value::Null) => None,
        (Value::Null, name) => valid(name),
        (name, _) => valid(name),
    }
}

/// A form-encoded body (RFC 6749 section 3.2) in which no parameter appears twice.
fn form_params(request: &Request) -> Result<HashMap<String, String>, OAuthError> {
    let invalid = ErrorKind::InvalidRequest.with("The request must be an application/x-www-form-urlencoded body.");
    let is_form = request.header("content-type").is_some_and(|content_type| {
        let media_type = content_type.split(';').next().unwrap_or_default().trim();
        media_type.eq_ignore_ascii_case("application/x-www-form-urlencoded")
    });
    if !is_form {
        return Err(invalid);
    }

    let body = request.content().map(|body| body.as_ref()).unwrap_or_default();
    single_valued(body).ok_or(ErrorKind::InvalidRequest.with("A parameter is repeated."))
}

fn single_valued(encoded: &[u8]) -> Option<HashMap<String, String>> {
    let mut params = HashMap::new();
    for (name, value) in url::form_urlencoded::parse(encoded) {
        if params.insert(name.into_owned(), value.into_owned()).is_some() {
            return None;
        }
    }

    Some(params)
}

async fn known_client(client_id: Option<&String>) -> laravel::Result<Result<(), OAuthError>> {
    let Some(client_id) = client_id.filter(|id| !id.is_empty()) else {
        return Ok(Err(ErrorKind::InvalidRequest.with("The client_id field is required.")));
    };
    let known = OAuthClient::find(client_id.clone())
        .await?
        .is_some_and(|client| client.is_active());

    Ok(known
        .then_some(())
        .ok_or(ErrorKind::InvalidClient.with("The client is not registered.")))
}

#[cfg(test)]
mod tests {
    use super::redirect_origin;

    #[test]
    fn redirect_origin_shows_scheme_and_ascii_host_in_full() {
        assert_eq!(
            redirect_origin("https://client.example.test/a/very/long/path?x=1"),
            "https://client.example.test"
        );
        assert_eq!(redirect_origin("http://127.0.0.1:51234/cb"), "http://127.0.0.1:51234");
        assert_eq!(redirect_origin("http://[::1]:8080"), "http://[::1]:8080");
        assert_eq!(
            redirect_origin("cursor://anysphere.cursor-mcp/cb"),
            "cursor://anysphere.cursor-mcp"
        );
        assert_eq!(redirect_origin("https://exаmple.com/cb"), "https://xn--exmple-4nf.com");
    }
}
