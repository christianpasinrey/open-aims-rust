//! Settings → Developer: how to connect an MCP client, and the clients connected, as PHP's
//! `DeveloperController` with the labels of its `CaptureMcpClientMetadata`.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::User;
use crate::models::php_date::iso8601;
use crate::oauth;
use crate::oauth::connections::{self, ConnectedClient};

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let url = oauth::issuer();
    let clients: Vec<Value> = connections::connected_clients(user.id)
        .await?
        .iter()
        .map(client_json)
        .collect();
    let connected = !clients.is_empty();

    Ok(inertia::render(
        "settings/Developer",
        props! {
            mcp => json!({
                "endpoint": format!("{url}/mcp"),
                "oauth_authorize": format!("{url}/oauth/authorize"),
                "oauth_token": format!("{url}/oauth/token"),
                "clients": clients,
                "connected": connected,
                "status": if connected { "connected" } else { "not_connected" },
            }),
        },
    ))
}

/// Reached with the password just confirmed: back to the page that needed it.
pub async fn confirmed() -> laravel::Result<Redirect> {
    Ok(Redirect::route(show, ()))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(client_id): Params<String>,
) -> laravel::Result<Redirect> {
    connections::disconnect(user.id, &client_id).await?;

    Ok(Redirect::route(show, ()).with("status", "mcp-client-revoked"))
}

pub async fn keep_latest(
    Authenticated(user): Authenticated<User>,
    Params(client_id): Params<String>,
) -> laravel::Result<Redirect> {
    connections::keep_latest(user.id, Some(&client_id)).await?;

    Ok(Redirect::route(show, ()).with("status", "mcp-client-deduped"))
}

pub async fn dedupe(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    connections::keep_latest(user.id, None).await?;

    Ok(Redirect::route(show, ()).with("status", "mcp-clients-deduped"))
}

fn client_json(connected: &ConnectedClient) -> Value {
    let redirect_uri = connected.client.redirect_uris.first().map(String::as_str);
    let platform = connected.device.as_ref().map(|device| platform(&device.user_agent));
    let browser = connected.device.as_ref().map(|device| browser(&device.user_agent));

    json!({
        "client_id": connected.client.id,
        "name": connected.client.name,
        "kind": kind(&connected.client.name, redirect_uri, browser),
        "redirect_uri": redirect_uri,
        "platform": platform,
        "browser": browser,
        "ip": connected.device.as_ref().and_then(|device| device.ip.as_deref()),
        "token_count": connected.grants,
        "scopes": [connected.scope],
        "last_authorised_at": connected.last_authorised_at.as_ref().map(iso8601),
    })
}

/// PHP's `classifyClient`: a name for the client's kind, whatever name it registered with.
fn kind(name: &str, redirect_uri: Option<&str>, browser: Option<&str>) -> &'static str {
    let known = format!(
        "{name} {} {}",
        redirect_uri.unwrap_or_default(),
        browser.unwrap_or_default()
    )
    .to_ascii_lowercase();

    if known.contains("claude.ai") {
        "Claude (web)"
    } else if known.contains("claude://") || browser == Some("Claude") {
        "Claude Desktop"
    } else if known.contains("localhost") || known.contains("127.0.0.1") {
        "Claude Code (local)"
    } else if known.contains("cursor") {
        "Cursor"
    } else if known.contains("vscode") {
        "VS Code"
    } else {
        "MCP client"
    }
}

fn platform(user_agent: &str) -> &'static str {
    first_match(
        user_agent,
        &[
            ("mac os x", "macOS"),
            ("macintosh", "macOS"),
            ("windows", "Windows"),
            ("iphone", "iOS"),
            ("ipad", "iPadOS"),
            ("android", "Android"),
            ("linux", "Linux"),
        ],
    )
    .unwrap_or("Unknown")
}

fn browser(user_agent: &str) -> &'static str {
    first_match(
        user_agent,
        &[
            ("claude", "Claude"),
            ("cursor", "Cursor"),
            ("vscode", "VS Code"),
            ("edg/", "Edge"),
            ("firefox", "Firefox"),
            ("chrome", "Chrome"),
            ("safari", "Safari"),
        ],
    )
    .unwrap_or("Other")
}

/// The label of the first needle in `user_agent`, whatever its case.
fn first_match(user_agent: &str, labels: &[(&str, &'static str)]) -> Option<&'static str> {
    let user_agent = user_agent.to_ascii_lowercase();
    labels
        .iter()
        .find(|(needle, _)| user_agent.contains(needle))
        .map(|(_, label)| *label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_are_classified_as_php_does() {
        for (name, redirect_uri, browser, expected) in [
            (
                "Claude",
                Some("https://claude.ai/api/mcp/auth_callback"),
                Some("Other"),
                "Claude (web)",
            ),
            ("X", Some("claude://callback"), None, "Claude Desktop"),
            ("X", Some("http://localhost:1/cb"), Some("Claude"), "Claude Desktop"),
            (
                "Claude Code",
                Some("http://localhost:1/cb"),
                Some("Other"),
                "Claude Code (local)",
            ),
            ("X", Some("http://127.0.0.1:1/cb"), None, "Claude Code (local)"),
            ("Cursor", Some("https://example.test/cb"), None, "Cursor"),
            ("X", Some("vscode://cb"), None, "VS Code"),
            ("X", None, None, "MCP client"),
        ] {
            assert_eq!(
                kind(name, redirect_uri, browser),
                expected,
                "{name} {redirect_uri:?} {browser:?}"
            );
        }
    }

    #[test]
    fn user_agents_name_their_platform_and_browser() {
        for (user_agent, expected) in [
            (
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15) Chrome/120 Safari/537",
                ("macOS", "Chrome"),
            ),
            (
                "Mozilla/5.0 (Windows NT 10.0) Chrome/120 Safari/537 Edg/120",
                ("Windows", "Edge"),
            ),
            // PHP's order: an iPhone's agent also says "like Mac OS X".
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 17 like Mac OS X) Safari/604",
                ("macOS", "Safari"),
            ),
            ("Mozilla/5.0 (Linux; Android 14) Firefox/120", ("Android", "Firefox")),
            ("claude-code/2.0 (linux)", ("Linux", "Claude")),
            ("node", ("Unknown", "Other")),
        ] {
            assert_eq!((platform(user_agent), browser(user_agent)), expected, "{user_agent}");
        }
    }
}
