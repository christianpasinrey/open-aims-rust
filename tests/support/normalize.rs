//! `normalize_document` of `tools/reference/dump-contract.php` (see `tools/reference/README.md`):
//! integer `id` and `*_id` values become `<id:kind:n>`, string `token` values `<token>`, and the host
//! of absolute URLs `<host>`. A Rust answer is normalized the same way before it is compared with a
//! PHP fixture.

use std::collections::HashMap;

use serde_json::{Map, Value};

pub fn normalize(document: &Value) -> Value {
    let mut ids = HashMap::new();
    walk(document, None, "root", &mut ids)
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
