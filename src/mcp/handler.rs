use serde_json::{Value, json};

use super::protocol::{self, INVALID_PARAMS, METHOD_NOT_FOUND, Message, RESOURCE_NOT_FOUND, Request, RpcError};
use super::{McpContext, Registry, ToolOutput};

pub const SERVER_NAME: &str = "Aims";
pub const SERVER_VERSION: &str = "1.0.0";

/// Copied from `App\Mcp\Servers\AimsServer`; the initialize fixture holds it to the byte.
pub const INSTRUCTIONS: &str = concat!(
    "Operate an AIMS issue tracker from natural language.\n\n",
    "ORIENT BEFORE ANY WRITE: call `current` first. When it lists more than one workspace, pass ",
    "`workspace_slug` on every call — omitting it uses the first membership by id, often the wrong ",
    "board.\n\n",
    "Tools are kebab-case, never dotted: current, workspaces-list, issues-list, issues-create, ",
    "issues-link, projects-list, cycles-create, inbox-list, search. Each area of the web has its ",
    "tools: issues-*, stories-save, projects-*, milestones-*, cycles-*, initiatives-*, teams-*, ",
    "labels-*, clients-*, offers-*, plan-*, views-*, workspace-*, graphs-*.\n\n",
    "Issues are TEAMKEY-N (LAM-275), or pass `query` with words of the title. Cycles are (team_key, ",
    "number), \"current\" by default; 'me' is the caller.\n\n",
    "By voice: briefing first; clients-list, offers-get, plan-get; read `summary` aloud.\n\n",
    "Tools that destroy or send email say first what they would do and act only with confirm: true, ",
    "after the user agreed.\n\n",
    "Clients drawing an interface use board-overview, board-issues, board-issue. Pick up an issue ",
    "with issues-start (branch + brief).\n\n",
    "DOCUMENT EVERY PROJECT, MILESTONE AND ISSUE THE SAME WAY: HTML plan with Mermaid and Chart.js, ",
    "labels and acceptance criteria; name the branch TEAMKEY-N (issues-changes says what it touched). ",
    "A code graph is optional (planned, implemented). Follow aims://guides/documentation; aims://guides/planning covers Scrum, ",
    "aims://guides/diagrams plan markup, aims://guides/graphs and `graphs-schema` the graph model.",
);

const SUPPORTED_PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The protocol versions whose initialize result has no `instructions`.
const VERSIONS_WITHOUT_INSTRUCTIONS: [&str; 2] = ["2024-11-05", "2025-03-26"];

/// What the transport sends back for one HTTP request body.
pub enum McpReply {
    /// `200` with this JSON-RPC envelope.
    Json(Value),
    /// `200` with this envelope and an `MCP-Session-Id` header.
    Initialized { body: Value, session_id: String },
    /// `202` with an empty body: the message was a notification.
    Accepted,
}

pub async fn handle(registry: &Registry, ctx: &McpContext, body: &[u8]) -> McpReply {
    dispatch(registry, ctx, body)
        .await
        .unwrap_or_else(|error| McpReply::Json(error.into_json()))
}

async fn dispatch(registry: &Registry, ctx: &McpContext, body: &[u8]) -> Result<McpReply, RpcError> {
    let request = match protocol::parse(body)? {
        Message::Request(request) => request,
        Message::Notification => return Ok(McpReply::Accepted),
    };

    if request.method == "initialize" {
        return Ok(McpReply::Initialized {
            body: protocol::result(&request.id, initialize(&request)?),
            session_id: laravel::str::uuid().to_string(),
        });
    }

    // PHP builds the tool request from `arguments` before running any method...
    let arguments = arguments(&request)?;

    let result = match request.method.as_str() {
        "ping" => json!({}),
        "tools/list" => json!({ "tools": registry.list_tools() }),
        "tools/call" => call_tool(registry, ctx, &request, arguments).await?,
        "resources/list" => json!({ "resources": registry.list_resources() }),
        "resources/read" => read_resource(registry, &request)?,
        "resources/templates/list" => json!({ "resourceTemplates": [] }),
        "prompts/list" => json!({ "prompts": registry.list_prompts() }),
        "prompts/get" => get_prompt(registry, &request, &arguments)?,
        "completion/complete" => {
            return Err(
                RpcError::new(METHOD_NOT_FOUND, "Server does not support completions capability.").with_id(&request.id),
            );
        }
        method => {
            return Err(
                RpcError::new(METHOD_NOT_FOUND, format!("The method [{method}] was not found.")).with_id(&request.id),
            );
        }
    };

    Ok(McpReply::Json(protocol::result(&request.id, result)))
}

fn initialize(request: &Request) -> Result<Value, RpcError> {
    let requested = request
        .params
        .get("protocolVersion")
        .filter(|version| !version.is_null());

    let version = match requested {
        None => SUPPORTED_PROTOCOL_VERSIONS[0],
        Some(Value::String(version)) if SUPPORTED_PROTOCOL_VERSIONS.contains(&version.as_str()) => version.as_str(),
        Some(unsupported) => {
            return Err(RpcError::new(INVALID_PARAMS, "Unsupported protocol version")
                .with_id(&request.id)
                .with_data(json!({
                    "supported": SUPPORTED_PROTOCOL_VERSIONS,
                    "requested": unsupported,
                })));
        }
    };

    let mut result = json!({
        "protocolVersion": version,
        "capabilities": {
            "tools": { "listChanged": false },
            "resources": { "listChanged": false },
            "prompts": { "listChanged": false },
        },
        "serverInfo": { "name": SERVER_NAME, "version": SERVER_VERSION },
    });
    if !VERSIONS_WITHOUT_INSTRUCTIONS.contains(&version) {
        result["instructions"] = json!(INSTRUCTIONS);
    }

    Ok(result)
}

async fn call_tool(
    registry: &Registry,
    ctx: &McpContext,
    request: &Request,
    arguments: Value,
) -> Result<Value, RpcError> {
    let name = match request.params.get("name") {
        None | Some(Value::Null) => {
            return Err(RpcError::new(INVALID_PARAMS, "Missing [name] parameter.").with_id(&request.id));
        }
        Some(name) => name,
    };
    let Some(tool) = name.as_str().and_then(|name| registry.find(name)) else {
        return Err(
            RpcError::new(INVALID_PARAMS, format!("Tool [{}] not found.", php_string(name))).with_id(&request.id),
        );
    };

    let (text, is_error) = match tool.call(ctx, arguments).await {
        ToolOutput::Json(value) => (value.to_string(), false),
        ToolOutput::Text(text) => (text, false),
        ToolOutput::Error(message) => (message, true),
        ToolOutput::Failure => return Err(RpcError::internal().with_id(&request.id)),
    };

    Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
}

fn read_resource(registry: &Registry, request: &Request) -> Result<Value, RpcError> {
    let missing = || RpcError::new(RESOURCE_NOT_FOUND, "Missing [uri] parameter.").with_id(&request.id);
    let uri = required_string(request, "uri")?.ok_or_else(missing)?;
    let resource = registry.find_resource(uri).ok_or_else(|| {
        RpcError::new(RESOURCE_NOT_FOUND, format!("Resource [{uri}] not found.")).with_id(&request.id)
    })?;

    Ok(json!({
        "contents": [{ "text": resource.text(), "uri": uri, "mimeType": resource.mime_type() }],
    }))
}

fn get_prompt(registry: &Registry, request: &Request, arguments: &Value) -> Result<Value, RpcError> {
    let missing = || RpcError::new(INVALID_PARAMS, "Missing [name] parameter.").with_id(&request.id);
    let name = required_string(request, "name")?.ok_or_else(missing)?;
    let prompt = registry
        .find_prompt(name)
        .ok_or_else(|| RpcError::new(INVALID_PARAMS, format!("Prompt [{name}] not found.")).with_id(&request.id))?;

    Ok(json!({
        "description": prompt.description(),
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": prompt.message(arguments) },
        }],
    }))
}

/// `params.arguments`: `{}` when absent; PHP fails with a type error when it isn't an array.
fn arguments(request: &Request) -> Result<Value, RpcError> {
    match request.params.get("arguments") {
        None | Some(Value::Null) => Ok(json!({})),
        Some(arguments @ (Value::Object(_) | Value::Array(_))) => Ok(arguments.clone()),
        Some(_) => Err(RpcError::internal().with_id(&request.id)),
    }
}

/// A `?string` parameter that PHP tests with `! $value`: absent, null, `""` and `"0"` are missing,
/// and any other non-string is a type error.
fn required_string<'a>(request: &'a Request, key: &str) -> Result<Option<&'a str>, RpcError> {
    match request.params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.is_empty() || value == "0" => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(RpcError::internal().with_id(&request.id)),
    }
}

/// How PHP interpolates a decoded JSON value into a string.
fn php_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "1".to_owned(),
        Value::Bool(false) | Value::Null => String::new(),
        Value::Number(number) => number.to_string(),
        Value::Array(_) | Value::Object(_) => "Array".to_owned(),
    }
}
