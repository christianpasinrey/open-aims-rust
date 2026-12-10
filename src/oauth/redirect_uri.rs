//! Which redirect URIs a client may register, and when a presented one matches.

use std::net::{Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

use crate::config::mcp::MCP_OAUTH;

const MAX_LENGTH: usize = 2000;

/// PHP's rules (`https` anywhere, `http` on a loopback host, the configured custom schemes with a
/// host), tightened by RFC 9700: no plain `http` beyond loopback and no fragment.
pub fn is_registrable(uri: &str) -> bool {
    if uri.is_empty() || uri.len() > MAX_LENGTH || uri.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Ok(url) = Url::parse(uri) else {
        return false;
    };
    if url.fragment().is_some() {
        return false;
    }

    match url.scheme() {
        "https" => url.host().is_some(),
        "http" => matches!(url.host(), Some(Host::Domain("localhost"))) || is_loopback_ip(&url),
        scheme => MCP_OAUTH.custom_schemes.contains(&scheme) && url.host_str().is_some_and(|host| !host.is_empty()),
    }
}

/// Exact string comparison with a registered URI, except that a loopback IP redirect may use any
/// port (RFC 8252 section 7.3, as league/oauth2-server allows): native clients listen on
/// ephemeral ports.
pub fn matches(registered: &[String], presented: &str) -> bool {
    if registered.iter().any(|uri| uri == presented) {
        return true;
    }

    let Some(presented) = loopback_without_port(presented) else {
        return false;
    };
    registered
        .iter()
        .filter_map(|uri| loopback_without_port(uri))
        .any(|uri| uri == presented)
}

/// Only for a URI already in canonical form: parsing must not change it, so dot segments,
/// backslashes, hex or octal IPv4 and upper-case schemes never reach the comparison.
fn loopback_without_port(uri: &str) -> Option<String> {
    let mut url = Url::parse(uri).ok()?;
    if url.as_str() != uri || url.scheme() != "http" || !is_loopback_ip(&url) || url.fragment().is_some() {
        return None;
    }
    url.set_port(None).ok()?;

    Some(url.into())
}

fn is_loopback_ip(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip == Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(ip)) => ip == Ipv6Addr::LOCALHOST,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_ports_are_free_but_nothing_else_is() {
        let registered = vec![
            "http://127.0.0.1:33418/cb".to_owned(),
            "http://localhost:3000/cb".to_owned(),
        ];

        assert!(matches(&registered, "http://127.0.0.1:33418/cb"));
        assert!(matches(&registered, "http://127.0.0.1:9/cb"));
        assert!(matches(&registered, "http://127.0.0.1/cb"));
        assert!(!matches(&registered, "http://127.0.0.1:9/other"));
        assert!(!matches(&registered, "http://127.0.0.1:9/cb?x=1"));
        assert!(!matches(&registered, "http://localhost:3001/cb"));
        assert!(!matches(&registered, "https://127.0.0.1:33418/cb"));
    }
}
