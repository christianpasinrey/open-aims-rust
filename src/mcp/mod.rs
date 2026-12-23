//! The MCP server: JSON-RPC 2.0 over `POST /mcp`, reproducing the contract of `laravel/mcp`.
//!
//! Nothing here may depend on the application modules (the architecture test in
//! `tests/mcp_protocol.rs` enforces it); they hand their tools, resources and prompts to
//! [`Registry::new`] in `src/app.rs`.

mod handler;
pub mod names;
mod prompt;
mod protocol;
mod registry;
mod resource;
mod tool;
mod tool_error;
pub mod validation;

pub use handler::{McpReply, handle};
pub use prompt::{Prompt, PromptArgument};
pub use registry::Registry;
pub use resource::Resource;
pub use tool::{McpContext, Tool, ToolOutput};
pub use tool_error::ToolError;
