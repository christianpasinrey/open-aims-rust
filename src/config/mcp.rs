/// The OAuth settings of PHP's `config/mcp.php`. PHP's `redirect_domains` is `['*']`, so any
/// `https` host is accepted and there is no list to port.
#[derive(Debug, Clone, Copy)]
pub struct McpOAuth {
    /// Private-use URI schemes (RFC 8252) that native clients may register as redirect URIs.
    pub custom_schemes: &'static [&'static str],
}

pub const MCP_OAUTH: McpOAuth = McpOAuth {
    custom_schemes: &["claude", "cursor", "vscode", "mcp"],
};
