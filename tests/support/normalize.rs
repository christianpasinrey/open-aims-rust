//! `normalize_document` of `tools/reference/dump-contract.php` (see `tools/reference/README.md`):
//! integer `id` and `*_id` values become `<id:kind:n>`, string `token` values `<token>`, and the host
//! of absolute URLs `<host>`. A Rust answer is normalized the same way before it is compared with a
//! PHP fixture.

use std::collections::HashMap;

use serde_json::{Map, Value};

pub fn normalize(document: &Value) -> Value {
    let mut ids = HashMap::new();
    walk(&with_php_colors(document), None, "root", &mut ids)
}

/// `document` with the default colours of this application (the fork's palette) as PHP's, so that a
/// row nobody gave a colour compares equal to PHP's. `tests/spanish.rs` fixes the new ones.
pub fn with_php_colors(document: &Value) -> Value {
    match document {
        Value::Object(map) => {
            let unstarted = map.get("type").is_some_and(|kind| kind == "unstarted");
            Value::Object(
                map.iter()
                    .map(|(key, value)| {
                        let php = match value.as_str().filter(|_| key.ends_with("color")) {
                            Some("#c2552d") => "#6366f1",
                            Some("#8a837d") if unstarted => "#475569",
                            Some("#8a837d") => "#64748b",
                            Some("#e09a1a") => "#94a3b8",
                            Some("#a8a29e") => "#64748b",
                            Some("#d97706") => "#facc15",
                            Some("#3f8f5f") => "#10b981",
                            Some("#b0a59c") => "#ef4444",
                            _ => return (key.clone(), with_php_colors(value)),
                        };
                        (key.clone(), Value::from(php))
                    })
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(with_php_colors).collect()),
        _ => document.clone(),
    }
}

/// A mail or a Telegram message of PHP's in the words and the colour this application uses.
pub fn in_our_words(php: &str) -> String {
    php.replace("incidencia", "tarea")
        .replace("Ciclo:", "Sprint:")
        .replace("del ciclo", "del sprint")
        .replace("#6366f1", "#c2552d")
        // With the space: `/workspace/...` in a link stays.
        .replace(" workspaces", " espacios de trabajo")
        .replace(" workspace", " espacio de trabajo")
}

fn walk(value: &Value, key: Option<&str>, parent_name: &str, ids: &mut HashMap<String, Vec<i64>>) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    let name = if v.is_object() || v.is_array() {
                        k.as_str()
                    } else {
                        parent_name
                    };
                    (k.clone(), walk(v, Some(k), name, ids))
                })
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|v| walk(v, None, parent_name, ids)).collect()),
        Value::Number(number) if number.is_i64() || number.is_u64() => match key {
            Some(key) if key == "id" || key.ends_with("_id") => {
                let kind = singular(if key == "id" {
                    parent_name
                } else {
                    &key[..key.len() - 3]
                });
                let raw = number.as_i64().unwrap();
                let seen = ids.entry(kind.clone()).or_default();
                let ordinal = match seen.iter().position(|id| *id == raw) {
                    Some(index) => index + 1,
                    None => {
                        seen.push(raw);
                        seen.len()
                    }
                };
                Value::String(format!("<id:{kind}:{ordinal}>"))
            }
            _ => value.clone(),
        },
        Value::String(_) if matches!(key, Some("token" | "access_token" | "refresh_token" | "code")) => {
            Value::String("<token>".to_owned())
        }
        Value::String(text) => Value::String(text.replace("//localhost", "//<host>")),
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

/// The paths where two documents differ, so a failing page names the prop instead of dumping both.
pub fn differences_between(path: &str, actual: &Value, expected: &Value, out: &mut Vec<String>) {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            for key in a.keys().chain(e.keys().filter(|k| !a.contains_key(*k))) {
                let (a, e) = (a.get(key).unwrap_or(&Value::Null), e.get(key).unwrap_or(&Value::Null));
                differences_between(&format!("{path}.{key}"), a, e, out);
            }
        }
        (Value::Array(a), Value::Array(e)) if a.len() == e.len() => {
            for (index, (a, e)) in a.iter().zip(e).enumerate() {
                differences_between(&format!("{path}[{index}]"), a, e, out);
            }
        }
        _ if actual != expected => out.push(format!("{path}: actual {actual}, PHP {expected}")),
        _ => {}
    }
}
