use laravel::config::Section;

/// The reverse proxies whose `X-Forwarded-*` headers are believed, from `TRUSTED_PROXIES`: a
/// comma-separated list of addresses or networks (`10.0.0.0/8`), or `*`. Empty trusts none, so
/// `request.ip()` is the peer address.
#[derive(Debug, Clone, Section)]
pub struct Proxies {
    #[env("TRUSTED_PROXIES")]
    pub trusted: Option<String>,
}

impl Proxies {
    pub fn list(&self) -> Vec<&str> {
        self.trusted
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|proxy| !proxy.is_empty())
            .collect()
    }
}
