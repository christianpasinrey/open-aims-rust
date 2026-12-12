//! What a view's `filters` JSON is allowed to be, and how `GET /views/{view}` turns it into the URL of
//! the issue list.
//!
//! PHP stores any array a member sends. Here the shape and the size are bounded when it is written
//! ([`FiltersShape`]), so what a page echoes and what a redirect is built from is small. The redirect
//! is never built from SQL: the stored value is read as plain JSON, every piece goes through
//! `urlencode`, and the target always starts with the literal `/issues`, so no stored value can make
//! it point anywhere else.

use laravel::validation::{Field, InputValue, RuleError, ValidationRule};
use serde_json::{Map, Value};

use crate::modules::views::models::IssueView;

/// The most bytes of JSON a view's filters may take (PHP: whatever the column holds).
pub const MAX_BYTES: usize = 16_384;
/// The deepest nesting of arrays and objects (the filter bar writes one level).
pub const MAX_DEPTH: usize = 10;
/// A redirect names at most this many labels, whatever an older row holds.
const MAX_LABELS: usize = 1_000;

/// PHP's `array` rule for `filters`, plus the bounds above. `null` and a missing field pass (the
/// field is nullable); anything else must be a JSON array or object.
pub struct FiltersShape;

impl ValidationRule for FiltersShape {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(value) = field.value else { return Ok(()) };
        if value.is_null() {
            return Ok(());
        }
        if !matches!(value, InputValue::Array(_) | InputValue::Object(_)) {
            return Err(field.reject("The :attribute field must be an array."));
        }
        let (mut bytes, mut deepest) = (0_usize, 0_usize);
        measure(value, 1, &mut bytes, &mut deepest);
        if deepest > MAX_DEPTH {
            return Err(field.reject(format!(
                "The :attribute field must not be nested more than {MAX_DEPTH} levels deep."
            )));
        }
        if bytes > MAX_BYTES {
            return Err(field.reject(format!(
                "The :attribute field must not be greater than {MAX_BYTES} bytes."
            )));
        }
        Ok(())
    }
}

/// Counts the JSON a value takes (as it would be stored: the exact text of a number, a string with
/// its escapes) and how many containers deep it goes, stopping early once it is past the bounds so a
/// hostile body costs no more than the bound. A scalar is no level: `{"a": 1}` is one level deep.
fn measure(value: &InputValue, depth: usize, bytes: &mut usize, deepest: &mut usize) {
    if *deepest > MAX_DEPTH || *bytes > MAX_BYTES {
        return;
    }
    let text = |text: &str| serde_json::to_string(text).map_or(0, |json| json.len());
    match value {
        InputValue::Array(items) => {
            *deepest = (*deepest).max(depth);
            *bytes += 2 + items.len().saturating_sub(1);
            for item in items {
                measure(item, depth + 1, bytes, deepest);
                if *deepest > MAX_DEPTH || *bytes > MAX_BYTES {
                    return;
                }
            }
        }
        InputValue::Object(map) => {
            *deepest = (*deepest).max(depth);
            *bytes += 2 + map.len().saturating_sub(1);
            for (key, item) in map {
                *bytes += text(key) + 1;
                measure(item, depth + 1, bytes, deepest);
                if *deepest > MAX_DEPTH || *bytes > MAX_BYTES {
                    return;
                }
            }
        }
        InputValue::String(string) => *bytes += text(string),
        InputValue::Number(number) => *bytes += number.as_str().len(),
        InputValue::Bool(true) => *bytes += 4,
        InputValue::Bool(false) => *bytes += 5,
        _ => *bytes += 4,
    }
}

/// A text column's limit in bytes (MySQL `text`): PHP's insert past it is a `500`.
pub struct MaxBytes(pub usize);

impl ValidationRule for MaxBytes {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value {
            Some(InputValue::String(text)) if text.len() > self.0 => Err(field.reject(format!(
                "The :attribute field must not be greater than {} bytes.",
                self.0
            ))),
            _ => Ok(()),
        }
    }
}

/// What PHP stores for a JSON value it decoded into arrays and encoded again: an empty object is
/// `[]`, and an object whose keys are `0`, `1`, … in order is a list.
pub fn as_php_array(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(as_php_array).collect()),
        Value::Object(map) => {
            let is_list = map
                .keys()
                .enumerate()
                .all(|(position, key)| *key == position.to_string());
            let values = map.into_iter().map(|(key, item)| (key, as_php_array(item)));
            if is_list {
                Value::Array(values.map(|(_, item)| item).collect())
            } else {
                Value::Object(values.collect::<Map<_, _>>())
            }
        }
        other => other,
    }
}

// ---------------------------------------------------------------------------------------------
// The redirect of `GET /views/{view}`

/// The URL of the issue list for a saved view: `/issues` and, when there is anything to say,
/// `?` + PHP's `http_build_query` of the pieces in PHP's order (`team`, `assignee`, `state`,
/// `priority`, `project`, `labels`, `group`, `sort`). `team_key` is the key of the view's own team
/// when it is a team view with a team.
pub fn issues_url(view: &IssueView, team_key: Option<&str>) -> String {
    let empty = Map::new();
    let filters = view.filters.as_object().unwrap_or(&empty);
    let mut params: Vec<(&str, String)> = Vec::new();

    if let (Some(key), "team") = (team_key, view.scope.as_str()) {
        params.push(("team", key.to_owned()));
    } else if let Some(team) = non_empty_text(filters.get("team")) {
        params.push(("team", team.to_owned()));
    }
    for key in ["assignee", "state"] {
        if let Some(text) = non_empty_text(filters.get(key)) {
            params.push((key, text.to_owned()));
        }
    }
    for key in ["priority", "project"] {
        if let Some(value) = filters.get(key).filter(|value| is_numeric(value)) {
            params.push((key, to_int(value).to_string()));
        }
    }
    let labels: Vec<String> = match filters.get("labels") {
        Some(Value::Array(items)) => label_ids(items.iter()),
        Some(Value::Object(map)) => label_ids(map.values()),
        _ => Vec::new(),
    };
    if !labels.is_empty() {
        params.push(("labels", labels.join(",")));
    }
    if !view.grouping.is_empty() && view.grouping != "status" {
        params.push(("group", view.grouping.clone()));
    }
    if !view.sorting.is_empty() && view.sorting != "priority" {
        params.push(("sort", view.sorting.clone()));
    }

    if params.is_empty() {
        return "/issues".to_owned();
    }
    let query: Vec<String> = params
        .iter()
        .map(|(key, value)| format!("{}={}", urlencode(key), urlencode(value)))
        .collect();
    format!("/issues?{}", query.join("&"))
}

fn label_ids<'a>(values: impl Iterator<Item = &'a Value>) -> Vec<String> {
    values
        .take(MAX_LABELS)
        .filter(|value| is_numeric(value))
        .map(|value| to_int(value).to_string())
        .collect()
}

/// PHP's `! empty($x) && is_string($x)`: a text that is neither `""` nor `"0"`.
fn non_empty_text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && *text != "0")
}

/// PHP's `urlencode` (the `RFC 1738` flavour of `http_build_query`): letters, digits and `-_.` stay,
/// a space is `+`, every other byte is `%XX`.
fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(char::from(byte)),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// PHP's numbers

/// PHP's `is_numeric` of a decoded JSON value: numbers, and strings that read as one (optional
/// leading and trailing whitespace, a sign, digits with an optional fraction and exponent).
fn is_numeric(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::String(text) => numeric_string(text).is_some(),
        _ => false,
    }
}

enum Numeric {
    Int(i64),
    Float(f64),
}

/// The number a PHP numeric string holds, or `None` when it is not numeric.
fn numeric_string(text: &str) -> Option<Numeric> {
    let is_space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{0b}' | '\u{0c}');
    let body = text.trim_matches(is_space);
    let bytes = body.as_bytes();
    let mut i = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits_from = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let int_digits = i - digits_from;
    let mut is_float = false;
    let mut fraction_digits = 0;
    if bytes.get(i) == Some(&b'.') {
        is_float = true;
        i += 1;
        let from = i;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        fraction_digits = i - from;
    }
    if int_digits + fraction_digits == 0 {
        return None;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(bytes.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let from = j;
        while bytes.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        if j == from {
            return None;
        }
        is_float = true;
        i = j;
    }
    if i != bytes.len() {
        return None;
    }
    if !is_float && let Ok(int) = body.parse::<i64>() {
        return Some(Numeric::Int(int));
    }
    body.parse::<f64>().ok().map(Numeric::Float)
}

/// PHP's `(int)` of a value `is_numeric` accepted. A string past the range of an integer is capped
/// to it (`zend_dval_to_lval_cap`); a float is wrapped modulo 2^64 (`zend_dval_to_lval`), as PHP 8 does on
/// a 64-bit build.
fn to_int(value: &Value) -> i64 {
    match value {
        Value::Number(number) => number.as_i64().unwrap_or_else(|| wrap(number.as_f64().unwrap_or(0.0))),
        Value::String(text) => match numeric_string(text) {
            Some(Numeric::Int(int)) => int,
            Some(Numeric::Float(float)) => cap(float),
            None => 0,
        },
        _ => 0,
    }
}

fn cap(float: f64) -> i64 {
    if float.is_nan() {
        0
    } else if float >= 9_223_372_036_854_775_808.0 {
        i64::MAX
    } else if float < -9_223_372_036_854_775_808.0 {
        i64::MIN
    } else {
        float as i64
    }
}

fn wrap(float: f64) -> i64 {
    const TWO_64: f64 = 18_446_744_073_709_551_616.0;
    if !float.is_finite() {
        return 0;
    }
    if (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&float) {
        return float as i64;
    }
    let mut modulo = float % TWO_64;
    if modulo < 0.0 {
        if modulo == -TWO_64 {
            return 0;
        }
        modulo += TWO_64;
    }
    if modulo > 9_223_372_036_854_775_807.0 {
        modulo -= TWO_64;
    }
    modulo as i64
}
