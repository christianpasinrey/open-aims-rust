//! Where a webhook may go: a public HTTPS server, never the network the application runs in. The
//! name is resolved here and the request goes to those very addresses, so a DNS answer that changes
//! in between cannot send it elsewhere.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use url::{Host, Url};

const PORTS: [u16; 2] = [443, 8443];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NotHttps,
    Credentials,
    Port,
    Unresolved,
    NotPublic,
}

impl Problem {
    pub fn message(self) -> String {
        match self {
            Self::NotHttps => laravel::lang::get!("The webhook has to be an https:// URL."),
            Self::Credentials => laravel::lang::get!("The webhook URL cannot carry a user or a password."),
            Self::Port => laravel::lang::get!("The webhook can only use port 443 or 8443."),
            Self::Unresolved => laravel::lang::get!("The webhook's domain cannot be resolved."),
            Self::NotPublic => laravel::lang::get!(
                "The webhook points to an internal or reserved address; it has to be a public server."
            ),
        }
    }
}

/// A checked URL, and the addresses it was checked with.
#[derive(Debug)]
pub struct Target {
    pub url: Url,
    pub host: String,
    pub addresses: Vec<SocketAddr>,
}

pub async fn check(url: &str) -> Result<Target, Problem> {
    let url = Url::parse(url.trim()).map_err(|_| Problem::NotHttps)?;
    let host = url
        .host()
        .filter(|_| url.scheme() == "https")
        .ok_or(Problem::NotHttps)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Problem::Credentials);
    }
    let port = url.port_or_known_default().unwrap_or(443);
    if !PORTS.contains(&port) {
        return Err(Problem::Port);
    }
    let addresses: Vec<SocketAddr> = match host {
        Host::Ipv4(ip) => vec![(ip, port).into()],
        Host::Ipv6(ip) => vec![(ip, port).into()],
        Host::Domain(domain) => tokio::net::lookup_host((domain, port))
            .await
            .map_err(|_| Problem::Unresolved)?
            .collect(),
    };
    if addresses.is_empty() {
        return Err(Problem::Unresolved);
    }
    if !addresses.iter().all(|address| is_public(address.ip())) {
        return Err(Problem::NotPublic);
    }
    let host = host.to_string();
    Ok(Target { url, host, addresses })
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let reserved = ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        // Multicast and what is above it.
        || a >= 224
        // Carrier-grade NAT, which Tailscale uses too.
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..20).contains(&b));
    !reserved
}

/// Global unicast only, without the prefixes that carry an IPv4 address inside (6to4 and Teredo).
fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [first, second, ..] = ip.segments();
    first & 0xe000 == 0x2000 && first != 0x2002 && !(first == 0x2001 && (second == 0 || second == 0x0db8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_pass() {
        for ip in [
            "93.184.216.34",
            "1.1.1.1",
            "100.63.0.1",
            "100.128.0.1",
            "2606:4700::1111",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "127.0.0.1",
            "10.0.0.8",
            "172.16.3.4",
            "192.168.1.2",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.255",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:10.0.0.8",
            "::ffff:93.184.216.34",
            "64:ff9b::a00:8",
            "2002:a00:8::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[laravel::test]
    async fn a_url_is_refused_for_its_scheme_credentials_port_and_address() -> laravel::Result<()> {
        for (url, problem) in [
            ("http://example.com/hook", Problem::NotHttps),
            ("ftp://example.com", Problem::NotHttps),
            ("nada", Problem::NotHttps),
            ("https://user:pw@example.com/hook", Problem::Credentials),
            ("https://93.184.216.34:8080/hook", Problem::Port),
            ("https://127.0.0.1/hook", Problem::NotPublic),
            ("https://2130706433/hook", Problem::NotPublic),
            ("https://[::1]/hook", Problem::NotPublic),
        ] {
            assert_eq!(check(url).await.unwrap_err(), problem, "{url}");
        }
        let target = check("https://93.184.216.34:8443/hook").await.unwrap();
        assert_eq!(target.addresses, ["93.184.216.34:8443".parse().unwrap()]);
        Ok(())
    }
}
