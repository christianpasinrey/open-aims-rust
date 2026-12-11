//! JSON-RPC 2.0 envelopes, with the messages and edge cases of `laravel/mcp`.

use serde_json::{Map, Value, json};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
pub const RESOURCE_NOT_FOUND: i64 = -32002;

/// A message that expects a reply. `id` is a JSON integer or string, echoed back as received.
pub struct Request {
    pub id: Value,
    pub method: String,
    pub params: Map<String, Value>,
}

pub enum Message {
    Request(Request),
    Notification,
}

pub struct RpcError {
    code: i64,
    message: String,
    id: Option<Box<Value>>,
    data: Option<Box<Value>>,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            id: None,
            data: None,
        }
    }

    /// The error PHP returns when anything unexpected is thrown (with `APP_DEBUG=false`).
    pub fn internal() -> Self {
        Self::new(INTERNAL_ERROR, "Something went wrong while processing the request.")
    }

    pub fn with_id(mut self, id: &Value) -> Self {
        self.id = Some(Box::new(id.clone()));
        self
    }

    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(Box::new(data));
        self
    }

    pub fn into_json(self) -> Value {
        let mut error = json!({ "code": self.code, "message": self.message });
        if let Some(data) = self.data {
            error["data"] = *data;
        }

        let mut envelope = json!({ "jsonrpc": "2.0" });
        if let Some(id) = self.id {
            envelope["id"] = *id;
        }
        envelope["error"] = error;
        envelope
    }
}

pub fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// A message with a non-null `id` is a request; anything else, a JSON array (batch) included,
/// is validated as a notification, exactly as `Laravel\Mcp\Server::handle` does.
pub fn parse(body: &[u8]) -> Result<Message, RpcError> {
    let message: Value = serde_json::from_slice(body)
        .map_err(|_| RpcError::new(PARSE_ERROR, "Parse error: Invalid JSON was received by the server."))?;

    match message {
        Value::Object(fields) if fields.get("id").is_some_and(|id| !id.is_null()) => {
            request(fields).map(Message::Request)
        }
        Value::Object(fields) => notification(&fields),
        Value::Array(_) => notification(&Map::new()),
        _ => Err(RpcError::internal()),
    }
}

fn request(mut fields: Map<String, Value>) -> Result<Request, RpcError> {
    let id = fields.remove("id").unwrap_or_default();

    // PHP would answer 500 here (its error envelope only takes int|string ids), so the id is dropped...
    if !(id.is_i64() || id.is_u64() || id.is_string()) {
        return Err(RpcError::new(
            INVALID_REQUEST,
            "Invalid Request: The [id] member must be a string, number.",
        ));
    }
    if fields.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(RpcError::new(
            INVALID_REQUEST,
            "Invalid Request: The [jsonrpc] member must be exactly [2.0].",
        )
        .with_id(&id));
    }
    let Some(Value::String(method)) = fields.remove("method") else {
        return Err(RpcError::new(
            INVALID_REQUEST,
            "Invalid Request: The [method] member is required and must be a string.",
        )
        .with_id(&id));
    };
    let params = params(fields.remove("params"))?;

    Ok(Request { id, method, params })
}

fn notification(fields: &Map<String, Value>) -> Result<Message, RpcError> {
    if fields.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(RpcError::new(
            INVALID_REQUEST,
            "Invalid Request: Invalid JSON-RPC version. Must be \"2.0\".",
        ));
    }
    if !fields.get("method").is_some_and(Value::is_string) {
        return Err(RpcError::new(
            INVALID_REQUEST,
            "Invalid Request: Invalid or missing \"method\". Must be a string.",
        ));
    }
    params(fields.get("params").cloned())?;

    Ok(Message::Notification)
}

/// PHP keeps `params` as an array: absent or null is empty, a list has no named keys, and a
/// scalar is a type error (an internal error without an id).
fn params(params: Option<Value>) -> Result<Map<String, Value>, RpcError> {
    match params {
        None | Some(Value::Null) | Some(Value::Array(_)) => Ok(Map::new()),
        Some(Value::Object(params)) => Ok(params),
        Some(_) => Err(RpcError::internal()),
    }
}
