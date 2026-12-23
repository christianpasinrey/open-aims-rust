/// The OAuth settings of PHP's `config/mcp.php`.
#[derive(Debug, Clone, Copy)]
pub struct McpOAuth {
    /// The only `https` hosts a client may register a redirect to: the hosted assistants we support.
    /// Registration is open to anyone, so any other host could ask a member for their access.
    pub redirect_hosts: &'static [&'static str],
    /// Private-use URI schemes (RFC 8252) that native clients may register as redirect URIs.
    pub custom_schemes: &'static [&'static str],
}

pub const MCP_OAUTH: McpOAuth = McpOAuth {
    redirect_hosts: &["claude.ai", "claude.com", "chatgpt.com", "chat.openai.com"],
    custom_schemes: &["claude", "cursor", "vscode", "mcp"],
};
