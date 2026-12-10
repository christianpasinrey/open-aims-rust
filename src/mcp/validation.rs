//! PHP's `Validator::make($request->all(), [...])->validate()` for tool arguments.
//!
//! The tools declare their rules as PHP's literal rule strings (`"nullable|integer|min:0|max:4"`),
//! and a failure is the tool error laravel/mcp makes of a `ValidationException`
//! (`ValidationMessages::from`): every message, in rule order, joined with a space. Only the rules
//! the ported tools use exist; an unknown rule panics, so a tool cannot rely on one silently.
//!
//! The `php_*` helpers read a validated value the way the PHP tool then does (`(int)`, `empty()`).

use regex::Regex;
use serde_json::Value;

/// Rules that run even when the field is absent, blank or null, and stop the field's other rules
/// when they fail (Laravel's implicit rules).
const IMPLICIT: [&str; 2] = ["required", "prohibited_unless"];

/// One field's rules: `("labels.*", "string|max:64")`.
pub type Rules<'a> = &'a [(&'a str, &'a str)];

/// Checks `arguments` against `rules`; the error is laravel/mcp's message for the failure.
pub fn validate(arguments: &Value, rules: Rules<'_>) -> Result<(), String> {
    let mut messages = Vec::new();
    for &(pattern, field_rules) in rules {
        let rules: Vec<(&str, Vec<&str>)> = field_rules.split('|').map(parse_rule).collect();
        for attribute in attributes(arguments, pattern) {
            match attribute {
                Attribute::Field { label, value } => check_field(arguments, label, value, &rules, &mut messages),
                Attribute::DottedKey { label } => messages.push(format!("The selected {label} is invalid.")),
            }
        }
    }

    if messages.is_empty() {
        Ok(())
    } else {
        Err(messages.join(" "))
    }
}

/// One value a rule pattern names, taken straight from the arguments (a path is never rebuilt
/// from a joined string, so the value checked is the value the tool reads).
enum Attribute<'a> {
    Field {
        label: String,
        value: Option<&'a Value>,
    },
    /// An element under a key that contains a dot. Laravel reads dots in keys as nesting, so such
    /// an element escapes its rules there; here it is refused instead.
    DottedKey {
        label: String,
    },
}

/// `regex:` keeps its whole argument (it may hold commas); other rules split theirs on commas.
fn parse_rule(rule: &str) -> (&str, Vec<&str>) {
    match rule.split_once(':') {
        Some(("regex", pattern)) => ("regex", vec![pattern]),
        Some((name, parameters)) => (name, parameters.split(',').collect()),
        None => (rule, Vec::new()),
    }
}

/// The values a pattern names: a top-level field (`"title"`), or each element of the list or
/// object under one (`"labels.*"`). Laravel shows an element's attribute as it is (`labels.1`), and
/// a field's with spaces (`team key`).
fn attributes<'a>(arguments: &'a Value, pattern: &str) -> Vec<Attribute<'a>> {
    let Some(parent) = pattern.strip_suffix(".*") else {
        assert!(
            !pattern.contains('.'),
            "only `field` and `field.*` patterns are ported: `{pattern}`"
        );
        return vec![Attribute::Field {
            label: pattern.replace('_', " "),
            value: arguments.get(pattern),
        }];
    };
    assert!(
        !parent.contains('.'),
        "only `field` and `field.*` patterns are ported: `{pattern}`"
    );

    match arguments.get(parent) {
        Some(Value::Array(items)) => (0..)
            .zip(items)
            .map(|(index, item)| Attribute::Field {
                label: format!("{parent}.{index}"),
                value: Some(item),
            })
            .collect(),
        Some(Value::Object(fields)) => fields
            .iter()
            .map(|(key, item)| {
                let label = format!("{parent}.{key}");
                if key.contains('.') {
                    Attribute::DottedKey { label }
                } else {
                    Attribute::Field {
                        label,
                        value: Some(item),
                    }
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn check_field(
    arguments: &Value,
    label: String,
    value: Option<&Value>,
    rules: &[(&str, Vec<&str>)],
    messages: &mut Vec<String>,
) {
    let has = |names: &[&str]| rules.iter().any(|(name, _)| names.contains(name));
    let field = Field {
        value,
        numeric: has(&["integer", "numeric"]),
        array: has(&["array"]),
        label,
    };

    for (name, parameters) in rules {
        if *name == "nullable" {
            continue;
        }
        let implicit = IMPLICIT.contains(name);
        let present = match value {
            None => false,
            Some(Value::String(text)) => !php_trim(text).is_empty(),
            Some(_) => true,
        };
        let skipped_null = has(&["nullable"]) && matches!(value, Some(Value::Null));
        if !implicit && (!present || skipped_null) {
            continue;
        }

        if !field.passes(arguments, name, parameters) {
            messages.push(field.message(name, parameters));
            if implicit {
                break;
            }
        }
    }
}

struct Field<'a> {
    value: Option<&'a Value>,
    numeric: bool,
    array: bool,
    label: String,
}

impl Field<'_> {
    fn passes(&self, arguments: &Value, rule: &str, parameters: &[&str]) -> bool {
        let value = self.value.unwrap_or(&Value::Null);
        match rule {
            "required" => is_filled(value),
            "string" => value.is_string(),
            "integer" => is_php_int(value),
            "numeric" => php_is_numeric(value),
            "boolean" => {
                matches!(value, Value::Bool(_))
                    || value.as_i64().is_some_and(|number| number == 0 || number == 1)
                    || matches!(value.as_str(), Some("0" | "1"))
            }
            "array" => value.is_array() || value.is_object(),
            "min" => self.size() >= number(parameters[0]),
            "max" => self.size() <= number(parameters[0]),
            "in" => !(value.is_array() || value.is_object()) && parameters.contains(&php_string(value).as_str()),
            "regex" => (value.is_string() || php_is_numeric(value)) && pcre(parameters[0]).is_match(&php_string(value)),
            "prohibited_unless" => {
                let other = arguments.get(parameters[0]).unwrap_or(&Value::Null);
                dependent_value_in(other, &parameters[1..]) || !is_filled(value)
            }
            _ => panic!("validation rule `{rule}` is not ported"),
        }
    }

    /// Laravel's `getSize`: the number for a numeric field, the count for a list, else the length.
    fn size(&self) -> f64 {
        let value = self.value.unwrap_or(&Value::Null);
        if self.numeric && php_is_numeric(value) {
            return number(php_trim(&php_string(value)));
        }
        match value {
            Value::Array(items) => items.len() as f64,
            Value::Object(fields) => fields.len() as f64,
            value => php_string(value).chars().count() as f64,
        }
    }

    fn message(&self, rule: &str, parameters: &[&str]) -> String {
        let label = &self.label;
        let size_kind = if self.numeric {
            "numeric"
        } else if self.array {
            "array"
        } else {
            "string"
        };
        match (rule, size_kind) {
            ("required", _) => format!("The {label} field is required."),
            ("string", _) => format!("The {label} field must be a string."),
            ("integer", _) => format!("The {label} field must be an integer."),
            ("numeric", _) => format!("The {label} field must be a number."),
            ("boolean", _) => format!("The {label} field must be true or false."),
            ("array", _) => format!("The {label} field must be an array."),
            ("in", _) => format!("The selected {label} is invalid."),
            ("regex", _) => format!("The {label} field format is invalid."),
            ("prohibited_unless", _) => format!(
                "The {label} field is prohibited unless {} is in {}.",
                parameters[0].replace('_', " "),
                parameters[1..].join(", ")
            ),
            ("min", "numeric") => format!("The {label} field must be at least {}.", parameters[0]),
            ("min", "array") => format!("The {label} field must have at least {} items.", parameters[0]),
            ("min", _) => format!("The {label} field must be at least {} characters.", parameters[0]),
            ("max", "numeric") => format!("The {label} field must not be greater than {}.", parameters[0]),
            ("max", "array") => format!("The {label} field must not have more than {} items.", parameters[0]),
            ("max", _) => format!(
                "The {label} field must not be greater than {} characters.",
                parameters[0]
            ),
            _ => panic!("validation rule `{rule}` has no message"),
        }
    }
}

/// Laravel's `validateRequired`: not null, not blank text, not an empty list.
fn is_filled(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(text) => !php_trim(text).is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
        _ => true,
    }
}

/// `prohibited_unless`: PHP's loose `in_array` of the other field's value, after Laravel turns
/// `"null"` and `"true"`/`"false"` parameters into null and booleans for a null or boolean value.
fn dependent_value_in(other: &Value, values: &[&str]) -> bool {
    match other {
        Value::Null => values.contains(&"null"),
        Value::Bool(flag) => values.contains(&if *flag { "true" } else { "false" }),
        Value::String(text) => values.contains(&text.as_str()),
        Value::Number(number) => values
            .iter()
            .any(|value| php_numeric_str(value) && number.as_f64() == Some(self::number(value))),
        _ => false,
    }
}

fn number(text: &str) -> f64 {
    php_trim(text).parse().unwrap_or(0.0)
}

/// A PHP pattern `/body/flags` as a Rust regex. PCRE's `$` also matches before a final newline,
/// and PHP's `u` flag makes `\b` Unicode-aware, which is Rust's default.
fn pcre(pattern: &str) -> Regex {
    let (body, flags) = pattern
        .strip_prefix('/')
        .and_then(|rest| rest.rsplit_once('/'))
        .unwrap_or_else(|| panic!("`{pattern}` is not a /pattern/flags regex"));
    let body = match body.strip_suffix('$') {
        Some(head) if !head.ends_with('\\') => format!(r"{head}\n?\z"),
        _ => body.to_owned(),
    };
    let flags: String = flags.chars().filter(|flag| *flag == 'i').collect();
    let source = if flags.is_empty() {
        body
    } else {
        format!("(?{flags}){body}")
    };
    Regex::new(&source).unwrap_or_else(|error| panic!("`{pattern}`: {error}"))
}

/// PHP's `trim` without a character list.
pub fn php_trim(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

/// PHP's `empty()`: missing, null, `false`, `0`, `0.0`, `""`, `"0"` and `[]` are empty.
pub fn php_empty(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::Bool(flag)) => !flag,
        Some(Value::Number(number)) => number.as_f64() == Some(0.0),
        Some(Value::String(text)) => text.is_empty() || text == "0",
        Some(Value::Array(items)) => items.is_empty(),
        Some(Value::Object(fields)) => fields.is_empty(),
    }
}

/// PHP's `(int)` cast of a JSON value.
pub fn php_int(value: &Value) -> i64 {
    match value {
        Value::Bool(flag) => i64::from(*flag),
        Value::Number(number) => number
            .as_i64()
            .unwrap_or_else(|| number.as_f64().map_or(0, |float| float as i64)),
        Value::String(text) => numeric_prefix(text) as i64,
        Value::Null | Value::Array(_) | Value::Object(_) => 0,
    }
}

/// PHP's `(float)` cast of a JSON value.
pub fn php_float(value: &Value) -> f64 {
    match value {
        Value::Bool(flag) => f64::from(u8::from(*flag)),
        Value::Number(number) => number.as_f64().unwrap_or(0.0),
        Value::String(text) => numeric_prefix(text),
        Value::Null | Value::Array(_) | Value::Object(_) => 0.0,
    }
}

/// PHP's `(bool)` cast of a JSON value.
pub fn php_bool(value: &Value) -> bool {
    !php_empty(Some(value))
}

/// PHP's `(string)` cast of a JSON scalar (`true` is `"1"`, `false` and null are `""`).
pub fn php_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "1".to_owned(),
        Value::Bool(false) | Value::Null => String::new(),
        Value::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() && float.fract() == 0.0 && float.abs() < 1e15 => {
                format!("{}", float as i64)
            }
            _ => number.to_string(),
        },
        Value::Array(_) | Value::Object(_) => "Array".to_owned(),
    }
}

/// PHP's `is_numeric`.
pub fn php_is_numeric(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::String(text) => php_numeric_str(text),
        _ => false,
    }
}

/// A PHP 8 numeric string: optional surrounding whitespace, a sign, digits with an optional
/// fraction, and an optional exponent.
fn php_numeric_str(text: &str) -> bool {
    let text = text.trim_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match digits.find(['e', 'E']) {
        Some(at) => (&digits[..at], Some(&digits[at + 1..])),
        None => (digits, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let mantissa_ok = !(whole.is_empty() && fraction.is_empty()) && all_digits(whole) && all_digits(fraction);
    let exponent_ok = exponent.is_none_or(|exponent| {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !exponent.is_empty() && all_digits(exponent)
    });
    mantissa_ok && exponent_ok
}

/// PHP's `filter_var($value, FILTER_VALIDATE_INT) !== false`, which Laravel's `integer` rule uses.
fn is_php_int(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) if number.is_f64() => number
            .as_f64()
            .is_some_and(|float| float.fract() == 0.0 && float.abs() < 1e15),
        Value::Number(number) => number.as_i64().is_some(),
        Value::String(text) => {
            let text = text.trim_matches([' ', '\t', '\n', '\r', '\x0B']);
            let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
            let canonical = digits == "0" || (!digits.starts_with('0') && !digits.is_empty());
            canonical && digits.bytes().all(|byte| byte.is_ascii_digit()) && text.parse::<i64>().is_ok()
        }
        Value::Null | Value::Array(_) | Value::Object(_) => false,
    }
}

/// The number at the start of `text`, as PHP's `(int)` reads a string (`"12abc"` is 12).
///
/// One pass over the grammar (sign, digits, fraction, an exponent only when digits follow), so
/// the cost is linear in the argument's length.
fn numeric_prefix(text: &str) -> f64 {
    let text = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    let bytes = text.as_bytes();
    let digits_from = |from: usize| {
        bytes[from.min(bytes.len())..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };

    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits_from(end);
    end += whole;
    if bytes.get(end) == Some(&b'.') {
        let fraction = digits_from(end + 1);
        if whole + fraction > 0 {
            end += 1 + fraction;
        }
    }
    if !bytes[..end].iter().any(u8::is_ascii_digit) {
        return 0.0;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits_from(end + 1 + sign);
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }

    text[..end].parse().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn messages_follow_laravel_rule_by_rule() {
        let rules: Rules<'_> = &[
            ("team_key", "required|string|max:16"),
            ("priority", "nullable|integer|min:0|max:4"),
            ("labels", "nullable|array"),
            ("labels.*", "string|max:64"),
            ("plan_format", "nullable|string|in:md,html"),
            ("plan_libs", "nullable|array|prohibited_unless:plan_format,html"),
        ];

        let error = validate(
            &json!({
                "priority": 9,
                "labels": ["ok", 5],
                "plan_format": "md",
                "plan_libs": ["mermaid"],
            }),
            rules,
        )
        .unwrap_err();

        assert_eq!(
            error,
            "The team key field is required. The priority field must not be greater than 4. \
             The labels.1 field must be a string. \
             The plan libs field is prohibited unless plan format is in html."
        );
    }

    #[test]
    fn blank_and_null_values_skip_the_rules_of_nullable_fields() {
        let rules: Rules<'_> = &[
            ("priority", "nullable|integer|min:0|max:4"),
            ("state", "nullable|string"),
        ];

        assert!(validate(&json!({ "priority": null, "state": "  " }), rules).is_ok());
        assert!(validate(&json!({ "priority": "3" }), rules).is_ok());
        assert_eq!(
            validate(&json!({ "priority": "x" }), rules).unwrap_err(),
            "The priority field must be an integer."
        );
    }

    #[test]
    fn integer_follows_filter_var() {
        for valid in [json!(3), json!(3.0), json!("3"), json!(" 3 "), json!("-0"), json!(true)] {
            assert!(is_php_int(&valid), "{valid}");
        }
        for invalid in [
            json!(3.5),
            json!("03"),
            json!("3a"),
            json!(""),
            json!(false),
            json!([1]),
        ] {
            assert!(!is_php_int(&invalid), "{invalid}");
        }
    }

    #[test]
    fn regex_dollar_allows_a_final_newline_like_pcre() {
        let rules: Rules<'_> = &[("parent", r"nullable|string|regex:/^[A-Za-z]+-\d+$/")];

        assert!(validate(&json!({ "parent": "LAM-12\n" }), rules).is_ok());
        assert_eq!(
            validate(&json!({ "parent": "LAM-12x" }), rules).unwrap_err(),
            "The parent field format is invalid."
        );
    }

    #[test]
    fn dotted_keys_cannot_bypass_wildcard_rules() {
        let rules: Rules<'_> = &[("labels", "nullable|array"), ("labels.*", "string|max:5")];

        // Read back by re-splitting "labels.a.b", this element was never found and skipped its rules.
        let error = validate(&json!({ "labels": { "a.b": ["not", "a", "string"] } }), rules).unwrap_err();
        assert_eq!(error, "The selected labels.a.b is invalid.");

        // Nor may it borrow the value of the element its dotted name points at.
        let error = validate(
            &json!({ "labels": { "a": { "b": "short" }, "a.b": "far too long" } }),
            rules,
        )
        .unwrap_err();
        assert_eq!(
            error,
            "The labels.a field must be a string. The selected labels.a.b is invalid."
        );
        assert!(validate(&json!({ "labels": { "a": "ok", "b": "fine" } }), rules).is_ok());
    }

    #[test]
    fn numeric_prefix_is_linear() {
        // A short number before a long tail that never parses: trying every prefix from the end
        // was quadratic here.
        let tail = format!("7{}", "x".repeat(1 << 20));
        let digits = format!("{}abc", "7".repeat(1 << 20));

        let started = std::time::Instant::now();
        assert_eq!(numeric_prefix(&tail), 7.0);
        assert!(numeric_prefix(&digits).is_infinite());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "took {:?}",
            started.elapsed()
        );

        assert_eq!(numeric_prefix(" 12.5e3x"), 12500.0);
        assert_eq!(numeric_prefix("1e+x"), 1.0);
        assert_eq!(numeric_prefix("-.5."), -0.5);
        assert_eq!(numeric_prefix("3.e2"), 300.0);
        assert_eq!(numeric_prefix("."), 0.0);
        assert_eq!(numeric_prefix("+"), 0.0);
        assert_eq!(numeric_prefix("abc"), 0.0);
    }

    #[test]
    fn php_casts() {
        assert_eq!(php_int(&json!("12abc")), 12);
        assert_eq!(php_int(&json!("1e3")), 1000);
        assert_eq!(php_int(&json!("")), 0);
        assert!(php_empty(Some(&json!("0"))));
        assert!(!php_empty(Some(&json!(" "))));
        assert_eq!(php_string(&json!(2.0)), "2");
    }
}
