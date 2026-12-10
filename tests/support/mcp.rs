//! Calling MCP tools through `POST /mcp`, and comparing their results with the PHP fixtures.

use std::collections::HashMap;
use std::path::Path;

use app::models::User;
use laravel::testing::prelude::*;
use serde_json::{Map, Value};

pub fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/php")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).expect("fixture is JSON")
}

/// The `mcp-calls.json` cases, in file order.
pub fn call_cases() -> Vec<Value> {
    fixture("mcp-calls.json").as_array().expect("a list of cases").clone()
}

/// The `result` of `tools/call` for `tool` with `arguments`, as `user`; fails on a JSON-RPC error.
pub async fn call_tool(app: &Application, user: &User, tool: &str, arguments: Value) -> Value {
    let reply = call(app, user, tool, arguments).await;
    assert!(
        reply.get("error").is_none(),
        "{tool} answered a JSON-RPC error: {reply}"
    );

    reply["result"].clone()
}

/// The whole JSON-RPC reply to `tools/call`, which may be an `error` envelope.
pub async fn call(app: &Application, user: &User, tool: &str, arguments: Value) -> Value {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": tool, "arguments": arguments },
    });
    let response = app
        .post("/mcp")
        .acting_as(user)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(body.to_string())
        .await;
    response.assert_status(200);
    response.json()
}

/// The tool's text (`content[0].text`).
pub fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().expect("a text content")
}

/// The tool's JSON payload, decoded from its text.
pub fn payload(result: &Value) -> Value {
    serde_json::from_str(text(result)).unwrap_or_else(|_| panic!("not JSON: {result}"))
}

/// The tool's error text; fails when the call succeeded.
pub fn error_text(result: &Value) -> &str {
    assert_eq!(result["isError"], true, "expected a tool error: {result}");
    text(result)
}

/// `tools/reference/README.md`'s placeholder rules, applied to a tool's decoded payload: integer
/// `id`/`*_id` values become `<id:{kind}:{n}>` and the host of absolute URLs becomes `<host>`.
///
/// The fixture's plan URLs keep the plan's raw id (`/plans/1/raw`), which depends on the database's
/// auto-increment; the id there is replaced with its ordinal among the plan ids, which is what the
/// PHP dump's fresh database produced.
pub fn normalize(payload: &Value, root_kind: &str) -> Value {
    let mut ids = HashMap::new();
    let normalized = walk(payload, None, root_kind, &mut ids);
    replace_plan_ids(normalized, &ids)
}

type Ordinals = HashMap<String, HashMap<i64, usize>>;

fn walk(value: &Value, key: Option<&str>, parent: &str, ids: &mut Ordinals) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, item)| {
                    let parent = if item.is_object() || item.is_array() {
                        name.as_str()
                    } else {
                        parent
                    };
                    (name.clone(), walk(item, Some(name), parent, ids))
                })
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|item| walk(item, None, parent, ids)).collect()),
        Value::Number(number) if number.is_i64() || number.is_u64() => match key {
            Some(key) if key == "id" || key.ends_with("_id") => {
                let kind = singular(if key == "id" { parent } else { &key[..key.len() - 3] });
                let ordinals = ids.entry(kind.clone()).or_default();
                let next = ordinals.len() + 1;
                let ordinal = *ordinals.entry(number.as_i64().unwrap()).or_insert(next);
                json!(format!("<id:{kind}:{ordinal}>"))
            }
            _ => value.clone(),
        },
        Value::String(text) => json!(host_placeholder(text)),
        _ => value.clone(),
    }
}

fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies") {
        format!("{stem}y")
    } else if word.ends_with('s') && !word.ends_with("ss") {
        word[..word.len() - 1].to_owned()
    } else {
        word.to_owned()
    }
}

fn host_placeholder(text: &str) -> String {
    for scheme in ["http://", "https://"] {
        if let Some(rest) = text.strip_prefix(scheme)
            && let Some(slash) = rest.find('/')
        {
            return format!("{scheme}<host>{}", &rest[slash..]);
        }
    }
    text.to_owned()
}

fn replace_plan_ids(value: Value, ids: &Ordinals) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(name, item)| (name, replace_plan_ids(item, ids)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(|item| replace_plan_ids(item, ids)).collect()),
        Value::String(text) => {
            let ordinal = text
                .strip_prefix("http://<host>/plans/")
                .and_then(|rest| rest.strip_suffix("/raw"))
                .and_then(|id| id.parse::<i64>().ok())
                .and_then(|id| ids.get("plan").and_then(|plans| plans.get(&id)));
            match ordinal {
                Some(ordinal) => json!(format!("http://<host>/plans/{ordinal}/raw")),
                None => Value::String(text),
            }
        }
        other => other,
    }
}

/// The keys of a JSON object, in order.
pub fn keys(value: &Value) -> Vec<String> {
    value
        .as_object()
        .map(|fields| fields.keys().cloned().collect())
        .unwrap_or_default()
}
