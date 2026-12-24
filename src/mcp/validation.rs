//! PHP's `Validator::make($request->all(), [...])->validate()` for tool arguments.
//!
//! A tool declares its rules as PHP's literal rule strings (`("priority",
//! "nullable|integer|min:0|max:4")`), returned by `Tool::rules`. A failure is the tool error
//! laravel/mcp makes of a `ValidationException` (`ValidationMessages::from`): every message joined
//! with a space, plain fields first and then wildcard elements, as Laravel's
//! `ValidationRuleParser::explodeRules` orders them.
//!
//! Only the rules listed in [`PORTED`] exist. [`check_rules`] refuses any other, and
//! `Registry::new` runs it on every tool, so an unported rule stops the application at boot and
//! can never be met by a request.
//!
//! [`validate`] hands back the arguments as [`Validated`], which reads only the fields the rules
//! name. The `php_*` helpers read a value the way the PHP tool then does (`(int)`, `empty()`).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use laravel::time::civil::Date;
use regex::Regex;
use serde_json::Value;

use super::{Tool, ToolError};

/// A tool's rules: `("labels.*", "string|max:64")`, in PHP's order.
pub type Rules = &'static [(&'static str, &'static str)];

/// The rules this port implements, with Laravel's English messages.
pub const PORTED: [&str; 18] = [
    "required",
    "nullable",
    "string",
    "integer",
    "numeric",
    "boolean",
    "array",
    "min",
    "max",
    "in",
    "regex",
    "prohibited_unless",
    "sometimes",
    "date",
    "after_or_equal",
    "required_without",
    "required_if",
    "url",
];

/// The most failing elements of one wildcard (`labels.*`) a failure reports (a deliberate
/// deviation: Laravel lists them all, so a huge invalid array made a reply about twenty times the
/// size of the request). The tools that cap an array cap it at 100 items, so for an array within
/// that cap the reply is Laravel's.
pub const MAX_ELEMENT_ERRORS: usize = 100;

/// Rules that run even when the field is absent, blank or null, and stop the field's other rules
/// when they fail (Laravel's implicit rules).
const IMPLICIT: [&str; 4] = ["required", "prohibited_unless", "required_without", "required_if"];

/// Checks that every rule is ported and well formed, and every pattern is `field` or `field.*`.
pub fn check_rules(rules: Rules) -> Result<(), String> {
    for &(pattern, field_rules) in rules {
        let field = pattern.strip_suffix(".*").unwrap_or(pattern);
        if field.is_empty() || field.contains(['.', '*']) {
            return Err(format!(
                "pattern `{pattern}` is not ported (only `field` and `field.*`)"
            ));
        }
        for rule in field_rules.split('|') {
            let (name, parameters) = parse_rule(rule);
            let well_formed = match name {
                "min" | "max" => parameters.len() == 1 && parameters[0].parse::<f64>().is_ok(),
                "in" => !parameters.is_empty(),
                "regex" => parameters.len() == 1 && translate_pcre(parameters[0]).is_ok(),
                "prohibited_unless" | "required_if" => parameters.len() >= 2,
                "required_without" => parameters.len() == 1,
                "url" => !parameters.is_empty(),
                // Only another field the same rules declare (`after_or_equal:starts_at`): never a
                // literal date, nor a word Laravel would read as a relative date (`today`).
                "after_or_equal" => {
                    parameters.len() == 1 && rules.iter().any(|(declared, _)| *declared == parameters[0])
                }
                _ => PORTED.contains(&name) && parameters.is_empty(),
            };
            if !well_formed {
                return Err(format!("rule `{rule}` of `{pattern}` is not ported or is malformed"));
            }
        }
    }
    Ok(())
}

/// The top-level fields the rules name: `labels` for both `labels` and `labels.*`.
pub fn rule_fields(rules: Rules) -> Vec<&'static str> {
    let mut fields: Vec<&str> = rules
        .iter()
        .map(|(pattern, _)| pattern.strip_suffix(".*").unwrap_or(pattern))
        .collect();
    fields.dedup();
    fields
}

/// Checks `arguments` against the tool's own [`Tool::rules`], the set `Registry::new` checked:
/// a tool cannot validate with any other rules.
pub fn validate<'a>(tool: &(impl Tool + ?Sized), arguments: &'a Value) -> Result<Validated<'a>, ToolError> {
    validate_rules(arguments, tool.rules())
}

/// Checks `arguments` against `rules`. The error is laravel/mcp's message for the failure, or a
/// failure (JSON-RPC `-32603`) for rules that [`check_rules`] refuses.
fn validate_rules(arguments: &Value, rules: Rules) -> Result<Validated<'_>, ToolError> {
    check_rules(rules).map_err(|problem| ToolError::Failed(laravel::Error::msg(problem)))?;

    let parsed = |field_rules: &'static str| field_rules.split('|').map(parse_rule).collect::<Vec<_>>();
    let mut messages = Vec::new();
    // The messages of the elements past each wildcard's cut, counted, not kept (D77).
    let mut unlisted = 0_usize;
    // Laravel keeps plain fields where they are declared and appends every wildcard's elements
    // after them, wildcard by wildcard.
    for &(pattern, field_rules) in rules.iter().filter(|(pattern, _)| !pattern.ends_with(".*")) {
        let field = Field::new(arguments.get(pattern), pattern.replace('_', " "), parsed(field_rules));
        field.check(arguments, &mut messages);
    }
    for &(pattern, field_rules) in rules.iter().filter(|(pattern, _)| pattern.ends_with(".*")) {
        let parent = &pattern[..pattern.len() - 2];
        // An element is validated as it is iterated, under its own key, dots included: Laravel
        // escapes dots in data keys and reports the element as `labels.a.b`.
        let elements: Box<dyn Iterator<Item = (String, &Value)>> = match arguments.get(parent) {
            Some(Value::Array(items)) => Box::new((0..).zip(items).map(|(index, item)| (index.to_string(), item))),
            Some(Value::Object(items)) => Box::new(items.iter().map(|(key, item)| (key.clone(), item))),
            _ => Box::new(std::iter::empty()),
        };
        let rules = parsed(field_rules);
        let mut failing = 0;
        let mut cut = Vec::new();
        for (key, element) in elements {
            // Deviation: Laravel reports every element; here a reply lists the first
            // `MAX_ELEMENT_ERRORS` failing ones, so its size cannot grow with a huge array, and counts
            // the rest (linear in the array, which the request already holds).
            let into = if failing < MAX_ELEMENT_ERRORS {
                &mut messages
            } else {
                &mut cut
            };
            let before = into.len();
            Field::new(Some(element), format!("{parent}.{key}"), rules.clone()).check(arguments, into);
            if into.len() > before {
                failing += 1;
            }
            unlisted += cut.len();
            cut.clear();
        }
    }
    if unlisted > 0 {
        // Laravel's own summary of a cut list (`ValidationException::summarize`).
        let noun = if unlisted == 1 { "error" } else { "errors" };
        messages.push(format!("(and {unlisted} more {noun})"));
    }

    if messages.is_empty() {
        Ok(Validated {
            arguments,
            fields: rule_fields(rules),
        })
    } else {
        Err(ToolError::Message(messages.join(" ")))
    }
}

/// The messages of each failing field of `rules` (plain fields only, no `.*` wildcards), in the
/// rules' order: Laravel's `$validator->errors()` for a web request, where each field keeps its own
/// list (a `422` body or the flashed bag). Same rules and messages as [`validate`].
///
/// # Panics
///
/// When `rules` holds a wildcard or a rule [`check_rules`] refuses: rules are literals of the caller,
/// so the first test that reaches them fails.
pub fn field_errors(arguments: &Value, rules: Rules) -> Vec<(&'static str, Vec<String>)> {
    check_rules(rules).expect("ported rules");
    let mut errors = Vec::new();
    for &(field, field_rules) in rules {
        assert!(!field.contains('*'), "`{field}`: wildcards are not supported here");
        let parsed = field_rules.split('|').map(parse_rule).collect();
        let mut messages = Vec::new();
        Field::new(arguments.get(field), field.replace('_', " "), parsed).check(arguments, &mut messages);
        if !messages.is_empty() {
            errors.push((field, messages));
        }
    }
    errors
}

/// The arguments of a call that passed validation, read only through the fields its rules name.
pub struct Validated<'a> {
    arguments: &'a Value,
    fields: Vec<&'static str>,
}

impl<'a> Validated<'a> {
    /// The argument, absent when missing or null (PHP's `$data[$name] ?? null`).
    ///
    /// # Panics
    ///
    /// When `name` is not a field of the tool's rules: a misspelled read fails the first test that
    /// reaches it instead of silently reading nothing.
    pub fn get(&self, name: &str) -> Option<&'a Value> {
        assert!(
            self.fields.contains(&name),
            "`{name}` is not one of the validated fields {:?}",
            self.fields
        );
        self.arguments.get(name).filter(|value| !value.is_null())
    }

    /// The argument as PHP's `$data[$name]` reads it: null included, absent when the key is.
    pub fn present(&self, name: &str) -> Option<&'a Value> {
        self.get(name);
        self.arguments.get(name)
    }

    /// The argument when PHP's `! empty($data[$name])` holds.
    pub fn filled(&self, name: &str) -> Option<&'a Value> {
        self.get(name).filter(|value| !php_empty(Some(value)))
    }

    /// The argument unless it is null or blank text: zero counts.
    pub fn filled_or_zero(&self, name: &str) -> Option<&'a Value> {
        self.get(name)
            .filter(|value| !value.as_str().is_some_and(|text| php_trim(text).is_empty()))
    }

    /// The items of a list argument (or the values of an object, which PHP iterates the same way).
    pub fn items(&self, name: &str) -> Vec<&'a Value> {
        match self.get(name) {
            Some(Value::Array(items)) => items.iter().collect(),
            Some(Value::Object(fields)) => fields.values().collect(),
            _ => Vec::new(),
        }
    }
}

/// The day of an argument that passed the `date` rule.
pub fn date_of(value: &Value) -> Option<Date> {
    value.as_str()?.get(..10)?.parse().ok()
}

/// Whether the caller sent `confirm: true`. The tools that delete or send mail do nothing without
/// it and say what they would do.
pub fn confirmed(args: &Validated<'_>) -> bool {
    args.get("confirm").is_some_and(php_bool)
}

/// The argument as text, empty when it was not sent.
pub fn text_of(args: &Validated<'_>, name: &str) -> String {
    args.get(name).map(php_string).unwrap_or_default()
}

/// The text of a nullable field: blank clears it.
pub fn text_or_null(value: &Value) -> Option<String> {
    Some(php_trim(&php_string(value)).to_owned()).filter(|text| !text.is_empty())
}

/// A colour that passed the hex rule, with its `#`.
pub fn hex_color(value: &Value) -> String {
    format!("#{}", php_string(value).trim_start_matches('#'))
}

/// `regex:` keeps its whole argument (it may hold commas); other rules split theirs on commas.
fn parse_rule(rule: &str) -> (&str, Vec<&str>) {
    match rule.split_once(':') {
        Some(("regex", pattern)) => ("regex", vec![pattern]),
        Some((name, parameters)) => (name, parameters.split(',').collect()),
        None => (rule, Vec::new()),
    }
}

struct Field<'a> {
    value: Option<&'a Value>,
    label: String,
    rules: Vec<(&'static str, Vec<&'static str>)>,
    numeric: bool,
    array: bool,
    nullable: bool,
}

impl<'a> Field<'a> {
    fn new(value: Option<&'a Value>, label: String, rules: Vec<(&'static str, Vec<&'static str>)>) -> Self {
        let has = |names: &[&str]| rules.iter().any(|(name, _)| names.contains(name));
        Self {
            value,
            label,
            numeric: has(&["integer", "numeric"]),
            array: has(&["array"]),
            nullable: has(&["nullable"]),
            rules,
        }
    }

    fn check(&self, arguments: &Value, messages: &mut Vec<String>) {
        let present = match self.value {
            None => false,
            Some(Value::String(text)) => !php_trim(text).is_empty(),
            Some(_) => true,
        };
        let skipped_null = self.nullable && matches!(self.value, Some(Value::Null));
        // `sometimes`: a field the request does not carry is not validated at all, `required` included.
        if self.value.is_none() && self.rules.iter().any(|(name, _)| *name == "sometimes") {
            return;
        }

        for (name, parameters) in &self.rules {
            // `sometimes` only matters for an absent field, which is skipped above.
            if matches!(*name, "nullable" | "sometimes") {
                continue;
            }
            let implicit = IMPLICIT.contains(name);
            if !implicit && (!present || skipped_null) {
                continue;
            }
            if !self.passes(arguments, name, parameters) {
                messages.push(self.message(name, parameters));
                if implicit {
                    break;
                }
            }
        }
    }

    fn passes(&self, arguments: &Value, rule: &str, parameters: &[&'static str]) -> bool {
        let value = self.value.unwrap_or(&Value::Null);
        match rule {
            "required" => is_filled(value),
            "required_without" => is_filled(value) || arguments.get(parameters[0]).is_some_and(is_filled),
            "required_if" => {
                is_filled(value)
                    || !arguments
                        .get(parameters[0])
                        .is_some_and(|other| dependent_value_in(other, &parameters[1..]))
            }
            "url" => value
                .as_str()
                .and_then(|text| url::Url::parse(text).ok())
                .is_some_and(|url| url.has_host() && parameters.contains(&url.scheme())),
            "string" => value.is_string(),
            "integer" => is_php_int(value),
            "numeric" => php_is_numeric(value),
            "boolean" => {
                matches!(value, Value::Bool(_))
                    || value.as_i64().is_some_and(|number| number == 0 || number == 1)
                    || matches!(value.as_str(), Some("0" | "1"))
            }
            "array" => value.is_array() || value.is_object(),
            "date" => is_valid_date(value),
            "after_or_equal" => after_or_equal(value, arguments.get(parameters[0])),
            "min" => self.size() >= number(parameters[0]),
            "max" => self.size() <= number(parameters[0]),
            "in" => !(value.is_array() || value.is_object()) && parameters.contains(&php_string(value).as_str()),
            "regex" => (value.is_string() || php_is_numeric(value)) && pcre_matches(parameters[0], &php_string(value)),
            "prohibited_unless" => {
                let other = arguments.get(parameters[0]).unwrap_or(&Value::Null);
                dependent_value_in(other, &parameters[1..]) || !is_filled(value)
            }
            // `check_rules` admits nothing else, and `validate` runs it first.
            _ => unreachable!("rule `{rule}` passed check_rules"),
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
            ("required_without", _) => format!(
                "The {label} field is required when {} is not present.",
                parameters[0].replace('_', " ")
            ),
            ("required_if", _) => format!(
                "The {label} field is required when {} is {}.",
                parameters[0].replace('_', " "),
                parameters[1..].join(", ")
            ),
            ("url", _) => format!("The {label} field must be a valid URL."),
            ("string", _) => format!("The {label} field must be a string."),
            ("integer", _) => format!("The {label} field must be an integer."),
            ("numeric", _) => format!("The {label} field must be a number."),
            ("boolean", _) => format!("The {label} field must be true or false."),
            ("array", _) => format!("The {label} field must be an array."),
            ("date", _) => format!("The {label} field must be a valid date."),
            ("after_or_equal", _) => format!(
                "The {label} field must be a date after or equal to {}.",
                parameters[0].replace('_', " ")
            ),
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
            _ => unreachable!("rule `{rule}` passed check_rules"),
        }
    }
}

/// What the `date` rule reads, in the forms task 3.10's dump fixtures pin (`mcp-calls-planning.json`,
/// `*_date_*` cases): `YYYY-MM-DD`, optionally followed, after a space or a `T`/`t`, by `HH:MM[:SS[.fraction]]`
/// and then `Z`/`z` or an offset `+HH:MM`/`+HHMM`/`+HH` (`strtotime` reads the hour alone too); the day must
/// exist (`checkdate`).
/// Recorded deviation: PHP's `strtotime` reads far more ("tomorrow", "03/16/2026", "2026-03-01 10:00:00 UTC", a
/// bare number as a Unix time), and these are refused because their meaning is not pinned.
struct DateParts {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    /// Minutes east of UTC, as written (`0` for `Z` and for no offset).
    offset: i64,
}

fn date_parts(text: &str) -> Option<DateParts> {
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^([0-9]{4})-([0-9]{2})-([0-9]{2})(?:[ Tt]([01][0-9]|2[0-3]):([0-5][0-9])(?::([0-5][0-9])(?:\.[0-9]+)?)?(?:[Zz]|([+-])([01][0-9]|2[0-3])(?::?([0-5][0-9]))?)?)?$",
        )
        .expect("a valid pattern")
    });
    let parts = DATE.captures(text)?;
    let number = |index: usize| {
        parts
            .get(index)
            .map_or(0, |part| part.as_str().parse::<i64>().unwrap_or(0))
    };
    let (year, month, day) = (number(1), number(2), number(3));
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let longest = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if year < 1 || !(1..=longest).contains(&day) {
        return None;
    }
    let sign = if parts.get(7).is_some_and(|sign| sign.as_str() == "-") {
        -1
    } else {
        1
    };
    Some(DateParts {
        year,
        month,
        day,
        hour: number(4),
        minute: number(5),
        second: number(6),
        offset: sign * (number(8) * 60 + number(9)),
    })
}

pub fn is_valid_date(value: &Value) -> bool {
    value.as_str().and_then(date_parts).is_some()
}

/// What a tool stores for a date argument [`is_valid_date`] accepts: the wall-clock time as written, to the
/// second, in UTC. PHP's Eloquent stores `2026-03-01T10:00:00+02:00` as `2026-03-01 10:00:00`: the offset is
/// dropped, not converted (fixture cases `cycles_create_date_offset_*`). A date without a time is midnight. Every
/// tool that stores a timestamp from MCP input goes through this one function.
pub fn wall_clock_timestamp(text: &str) -> Option<laravel::time::Timestamp> {
    let parts = date_parts(text)?;
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        parts.year, parts.month, parts.day, parts.hour, parts.minute, parts.second
    )
    .parse()
    .ok()
}

/// Laravel's `validateAfterOrEqual` against another field (`compareDates`): both sides become
/// timestamps (`null` when not a date), and PHP compares them with `>=`. So a date passes against a
/// missing, null or unreadable other side (`int >= null`), a value that is not a date fails against a
/// date (`null >= int`) and passes against another non-date (`null >= null`), and a value that is
/// neither a string nor a number always fails. "A date" is what [`is_valid_date`] accepts; the times
/// compare to the second, as timestamps do.
fn after_or_equal(value: &Value, other: Option<&Value>) -> bool {
    if !(value.is_string() || value.is_number()) {
        return false;
    }
    match (instant(value), other.and_then(instant)) {
        (Some(own), Some(other)) => own >= other,
        (_, None) => true,
        (None, Some(_)) => false,
    }
}

/// The seconds since the epoch of a date [`is_valid_date`] accepts, offset included: `compareDates` goes through
/// `strtotime`, so `after_or_equal` compares instants (while storage keeps the wall clock). The fraction is dropped.
fn instant(value: &Value) -> Option<i64> {
    let parts = date_parts(value.as_str()?)?;
    // Days from 1970-01-01 (Howard Hinnant's civil algorithm).
    let (year, month) = if parts.month <= 2 {
        (parts.year - 1, parts.month + 9)
    } else {
        (parts.year, parts.month - 3)
    };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * month + 2) / 5 + parts.day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + parts.hour * 3_600 + parts.minute * 60 + parts.second - parts.offset * 60)
}

/// Laravel's `validateRequired`: not null, not blank text, not an empty list.
pub(crate) fn is_filled(value: &Value) -> bool {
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

/// Whether `text` matches the PHP pattern; each pattern is compiled once.
pub(crate) fn pcre_matches(pattern: &'static str, text: &str) -> bool {
    static COMPILED: LazyLock<Mutex<HashMap<&'static str, Regex>>> = LazyLock::new(Mutex::default);

    let mut compiled = COMPILED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let regex = compiled.entry(pattern).or_insert_with(|| {
        let source = translate_pcre(pattern).expect("check_rules accepted the pattern");
        Regex::new(&source).expect("check_rules compiled the pattern")
    });
    regex.is_match(text)
}

/// A PHP pattern `/body/flags` as a Rust regex source:
/// - PCRE's `$` also matches before a final newline;
/// - without PHP's `u` flag, `\d \w \s \b` and their negations are ASCII-only (Rust's are
///   Unicode);
/// - `i` is kept, and other flags are refused.
fn translate_pcre(pattern: &str) -> Result<String, String> {
    let (body, flags) = pattern
        .strip_prefix('/')
        .and_then(|rest| rest.rsplit_once('/'))
        .ok_or_else(|| format!("`{pattern}` is not a /pattern/flags regex"))?;
    if let Some(flag) = flags.chars().find(|flag| !matches!(flag, 'i' | 'u')) {
        return Err(format!("`{pattern}`: flag `{flag}` is not ported"));
    }
    let unicode = flags.contains('u');

    let mut source = String::new();
    let mut chars = body.chars().peekable();
    while let Some(char) = chars.next() {
        if char != '\\' {
            if char == '$' && chars.peek().is_none() {
                source.push_str(r"\n?\z");
            } else {
                source.push(char);
            }
            continue;
        }
        let Some(escaped) = chars.next() else {
            return Err(format!("`{pattern}` ends with a backslash"));
        };
        let ascii = match escaped {
            'd' => "[0-9]",
            'D' => "[^0-9]",
            'w' => "[0-9A-Za-z_]",
            'W' => "[^0-9A-Za-z_]",
            's' => r"[\t\n\x0B\x0C\r ]",
            'S' => r"[^\t\n\x0B\x0C\r ]",
            'b' => r"(?-u:\b)",
            'B' => r"(?-u:\B)",
            _ => "",
        };
        if unicode || ascii.is_empty() {
            source.push('\\');
            source.push(escaped);
        } else {
            source.push_str(ascii);
        }
    }

    let source = if flags.contains('i') {
        format!("(?i){source}")
    } else {
        source
    };
    Regex::new(&source).map_err(|error| format!("`{pattern}`: {error}"))?;
    Ok(source)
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
pub(crate) fn php_numeric_str(text: &str) -> bool {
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
pub(crate) fn is_php_int(value: &Value) -> bool {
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

    fn message(arguments: &Value, rules: Rules) -> String {
        match validate_rules(arguments, rules) {
            Err(ToolError::Message(message)) => message,
            Err(ToolError::Failed(error)) => panic!("failed: {error}"),
            Ok(_) => panic!("{arguments} passed"),
        }
    }

    /// Laravel's `explodeRules` keeps plain fields in place and appends each wildcard's elements
    /// after them (pinned by the fixture `issues_create_validation_errors_wildcards` too).
    #[test]
    fn messages_follow_laravel_rule_by_rule() {
        const RULES: Rules = &[
            ("team_key", "required|string|max:16"),
            ("priority", "nullable|integer|min:0|max:4"),
            ("labels", "nullable|array"),
            ("labels.*", "string|max:64"),
            ("criteria", "nullable|array"),
            ("criteria.*", "string"),
            ("plan_format", "nullable|string|in:md,html"),
            ("plan_libs", "nullable|array|prohibited_unless:plan_format,html"),
        ];

        let error = message(
            &json!({
                "priority": 9,
                "labels": ["ok", 5],
                "criteria": [true],
                "plan_format": "md",
                "plan_libs": ["mermaid"],
            }),
            RULES,
        );

        assert_eq!(
            error,
            "The team key field is required. The priority field must not be greater than 4. \
             The plan libs field is prohibited unless plan format is in html. \
             The labels.1 field must be a string. The criteria.0 field must be a string."
        );
    }

    /// Deviation (Phase 3 close-out): a wildcard reports at most [`MAX_ELEMENT_ERRORS`] failing
    /// elements, so a huge invalid array cannot make a reply many times the size of the request.
    /// Laravel reports every element; within the cap (every PHP fixture case, and any array of at
    /// most 100 items) the reply is the same.
    #[test]
    fn a_wildcard_reports_at_most_a_hundred_failing_elements() {
        const RULES: Rules = &[
            ("team_keys", "nullable|array|max:100"),
            ("team_keys.*", "string|max:16"),
            ("labels", "nullable|array"),
            ("labels.*", "string|max:64"),
        ];
        let many = |count: usize| Value::Array(vec![json!(1); count]);

        let error = message(&json!({ "team_keys": many(100), "labels": many(100) }), RULES);
        assert_eq!(error.matches("The team_keys.").count(), 100);
        assert_eq!(error.matches("The labels.").count(), 100);
        assert!(error.ends_with("The labels.99 field must be a string."));

        let error = message(&json!({ "team_keys": many(100_000), "labels": many(100_000) }), RULES);
        assert!(error.starts_with("The team keys field must not have more than 100 items. "));
        assert_eq!(error.matches("The team_keys.").count(), 100);
        assert_eq!(error.matches("The labels.").count(), 100);
        // D77 (Task 4.2): one last sentence counts what was cut, every wildcard together.
        assert!(
            error.ends_with("The labels.99 field must be a string. (and 199800 more errors)"),
            "{}",
            &error[error.len().saturating_sub(120)..]
        );
        assert!(error.len() < 10_000, "reply of {} bytes", error.len());

        // An object counts its failing entries the same way; passing elements do not count.
        let mut object = serde_json::Map::new();
        for index in 0..1000 {
            object.insert(format!("k{index}"), if index % 2 == 0 { json!("ok") } else { json!(1) });
        }
        let error = message(&json!({ "labels": object }), RULES);
        assert_eq!(error.matches("The labels.").count(), 100);
        assert!(error.ends_with("The labels.k199 field must be a string. (and 400 more errors)"));
    }

    /// D77 (Task 4.2): the cut is announced. At 100 failing elements nothing is cut and no line is
    /// added; at 101 one error is not listed; at 100,000, 99,900. Passing elements are not counted.
    #[test]
    fn a_cut_wildcard_ends_with_how_many_errors_it_did_not_list() {
        const RULES: Rules = &[("labels", "nullable|array"), ("labels.*", "string|max:64")];
        let many = |count: usize| Value::Array(vec![json!(1); count]);

        let error = message(&json!({ "labels": many(100) }), RULES);
        assert!(error.ends_with("The labels.99 field must be a string."), "{error}");
        assert!(!error.contains("more error"));

        let error = message(&json!({ "labels": many(101) }), RULES);
        assert!(
            error.ends_with("The labels.99 field must be a string. (and 1 more error)"),
            "{error}"
        );

        let error = message(&json!({ "labels": many(100_000) }), RULES);
        assert!(error.ends_with("The labels.99 field must be a string. (and 99900 more errors)"));

        let mut mixed = vec![json!("ok"); 50];
        mixed.extend(vec![json!(1); 150]);
        mixed.extend(vec![json!("ok"); 50]);
        let error = message(&json!({ "labels": mixed }), RULES);
        assert_eq!(error.matches("The labels.").count(), 100);
        assert!(
            error.ends_with("The labels.149 field must be a string. (and 50 more errors)"),
            "{error}"
        );
    }

    #[test]
    fn blank_and_null_values_skip_the_rules_of_nullable_fields() {
        const RULES: Rules = &[
            ("priority", "nullable|integer|min:0|max:4"),
            ("state", "nullable|string"),
        ];

        assert!(validate_rules(&json!({ "priority": null, "state": "  " }), RULES).is_ok());
        assert!(validate_rules(&json!({ "priority": "3" }), RULES).is_ok());
        assert_eq!(
            message(&json!({ "priority": "x" }), RULES),
            "The priority field must be an integer."
        );
    }

    /// `sometimes` changes nothing for a field that is absent and nothing for one that is given: the
    /// rest of its rules run on a present value, an explicit `null` included (Laravel).
    #[test]
    fn sometimes_skips_an_absent_field_only() {
        const RULES: Rules = &[("unarchive", "sometimes|boolean")];

        assert!(validate_rules(&json!({}), RULES).is_ok());
        assert!(validate_rules(&json!({ "unarchive": true }), RULES).is_ok());
        assert!(validate_rules(&json!({ "unarchive": "0" }), RULES).is_ok());
        for refused in [json!(null), json!("maybe"), json!(2)] {
            assert_eq!(
                message(&json!({ "unarchive": refused }), RULES),
                "The unarchive field must be true or false.",
                "{refused}"
            );
        }
    }

    /// `sometimes` with an implicit rule (`required`, `prohibited_unless`) is Laravel's own idiom: the
    /// field is not validated at all when the request does not carry it, and fully when it does.
    /// (The base refused the combination at boot; `issues-update`'s `title` needs it.)
    #[test]
    fn sometimes_with_an_implicit_rule_skips_an_absent_field_only() {
        const RULES: Rules = &[
            ("title", "sometimes|required|string"),
            ("libs", "sometimes|nullable|array|prohibited_unless:format,html"),
        ];

        assert!(check_rules(RULES).is_ok());
        assert!(validate_rules(&json!({}), RULES).is_ok());
        assert_eq!(
            message(&json!({ "title": null }), RULES),
            "The title field is required."
        );
        assert_eq!(
            message(&json!({ "libs": ["a"], "format": "md" }), RULES),
            "The libs field is prohibited unless format is in html."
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
        const RULES: Rules = &[("parent", r"nullable|string|regex:/^[A-Za-z]+-\d+$/")];

        assert!(validate_rules(&json!({ "parent": "LAM-12\n" }), RULES).is_ok());
        assert_eq!(
            message(&json!({ "parent": "LAM-12x" }), RULES),
            "The parent field format is invalid."
        );
    }

    /// Without PHP's `u` flag, `\d` is ASCII: Arabic-Indic digits are not digits there.
    #[test]
    fn regex_classes_are_ascii_without_the_u_flag() {
        const RULES: Rules = &[("parent", r"nullable|string|regex:/^[A-Za-z]+-\d+$/")];
        const UNICODE: Rules = &[("parent", r"nullable|string|regex:/^[A-Za-z]+-\d+$/u")];

        assert_eq!(
            message(&json!({ "parent": "ENG-١٢" }), RULES),
            "The parent field format is invalid."
        );
        assert!(validate_rules(&json!({ "parent": "ENG-١٢" }), UNICODE).is_ok());
        assert!(validate_rules(&json!({ "parent": "ENG-12" }), RULES).is_ok());
    }

    /// Laravel escapes dots in data keys, so an element under `"a.b"` is validated in place and
    /// reported as `labels.a.b` (pinned by the fixture `issues_create_validation_errors_dotted_key`).
    #[test]
    fn dotted_keys_cannot_bypass_wildcard_rules() {
        const RULES: Rules = &[("labels", "nullable|array"), ("labels.*", "string|max:5")];

        assert_eq!(
            message(&json!({ "labels": { "a.b": ["not", "a", "string"] } }), RULES),
            "The labels.a.b field must be a string."
        );
        assert_eq!(
            message(
                &json!({ "labels": { "a": { "b": "short" }, "a.b": "far too long" } }),
                RULES
            ),
            "The labels.a field must be a string. \
             The labels.a.b field must not be greater than 5 characters."
        );
        assert!(validate_rules(&json!({ "labels": { "a.b": "fine", "c": "ok" } }), RULES).is_ok());
    }

    /// An unported rule is refused before any argument is read, whatever the request sends.
    #[test]
    fn unported_rules_are_refused_up_front() {
        const RULES: Rules = &[("title", "required|string"), ("contact", "nullable|email")];

        assert!(check_rules(RULES).is_err());
        for arguments in [json!({}), json!({ "title": "x", "contact": "a@example.test" })] {
            assert!(
                matches!(validate_rules(&arguments, RULES), Err(ToolError::Failed(_))),
                "{arguments}"
            );
        }
        assert!(
            check_rules(&[("a.*.b", "string")]).is_err(),
            "nested wildcards are not ported"
        );
        assert!(
            check_rules(&[("x", "regex:/[/x")]).is_err(),
            "a pattern that does not compile"
        );
        assert!(check_rules(&[("x", "max:abc")]).is_err());
    }

    #[test]
    fn validated_reads_only_rule_fields() {
        const RULES: Rules = &[
            ("team", "nullable|string"),
            ("labels", "nullable|array"),
            ("labels.*", "string"),
        ];
        let arguments = json!({ "team": "0", "labels": ["a"], "other": 1 });
        let Ok(validated) = validate_rules(&arguments, RULES) else {
            panic!("valid");
        };

        assert_eq!(validated.get("team"), Some(&json!("0")));
        assert_eq!(validated.filled("team"), None, "PHP's empty(\"0\")");
        assert_eq!(validated.items("labels"), [&json!("a")]);
        let misspelled = std::panic::catch_unwind(|| validated.get("teams"));
        assert!(misspelled.is_err(), "a name the rules do not declare is refused");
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

    /// `sometimes` skips a field the request does not carry (`required` included); a key that is
    /// there, null or not, is validated.
    #[test]
    fn sometimes_validates_only_the_keys_that_are_present() {
        const RULES: Rules = &[
            ("title", "sometimes|required|string|max:5"),
            ("priority", "sometimes|integer|min:0"),
            ("due_date", "sometimes|nullable|date"),
        ];

        assert!(validate_rules(&json!({}), RULES).is_ok());
        assert_eq!(
            message(&json!({ "title": null, "priority": null }), RULES),
            "The title field is required. The priority field must be an integer."
        );
        assert_eq!(
            message(&json!({ "title": "too long" }), RULES),
            "The title field must not be greater than 5 characters."
        );
        assert!(validate_rules(&json!({ "due_date": null }), RULES).is_ok());
    }

    /// The `date` rule here is narrower than PHP's `strtotime`: ISO dates that exist, with an optional time
    /// and an optional `Z` or offset (the forms the dump fixtures pin). Everything else is refused.
    #[test]
    fn date_accepts_iso_dates_that_exist() {
        for valid in [
            "2026-03-01",
            "2024-02-29",
            "2026-03-01 14:30",
            "2026-03-01T14:30:05",
            "2026-03-01 14:30:05.25",
            "2026-03-01T10:00:00Z",
            "2026-03-01T10:00:00+02:00",
            "2026-03-01T10:00:00-0500",
            "2026-03-01T10:00:00+05",
            "2026-03-01T10:00:00.123Z",
            "2026-03-18t10:00:00z",
        ] {
            assert!(is_valid_date(&json!(valid)), "{valid}");
        }
        for invalid in [
            json!("2026-02-29"),
            json!("2026-13-01"),
            json!("2026-00-10"),
            json!("2026-3-1"),
            json!("tomorrow"),
            json!("2026-03-01 25:00"),
            json!(20_260_301),
            json!(""),
            // Deliberate deviations: PHP's `date_parse` reads all of these as dates (a bare number as a
            // Unix time), and their meaning is not pinned by a fixture.
            json!("2026-03-01 10:00:00 UTC"),
            json!("03/16/2026"),
            json!("2026-03-01T10:00:00+25:00"),
            json!("20260301"),
            json!("2026-03-01 23:59:60"),
            json!("5 Jan 2026"),
            json!("01/02/2026"),
            // Not dates in PHP either.
            json!("0000-00-00"),
            json!("0000-01-01"),
            json!("10000-01-01"),
            json!("-2026-01-01"),
            json!(null),
            json!(true),
        ] {
            assert!(!is_valid_date(&invalid), "{invalid}");
        }
        const RULES: Rules = &[("due_date", "nullable|date")];
        assert_eq!(
            message(&json!({ "due_date": "someday" }), RULES),
            "The due date field must be a valid date."
        );
    }

    /// Laravel's `after_or_equal:<field>`, as `cycles-create` declares it.
    #[test]
    fn after_or_equal_compares_with_the_other_field() {
        const RULES: Rules = &[
            ("starts_at", "required|date"),
            ("ends_at", "required|date|after_or_equal:starts_at"),
        ];
        let passes = |starts: Value, ends: Value| {
            validate_rules(&json!({ "starts_at": starts, "ends_at": ends }), RULES).is_ok()
        };
        // Equal, after, before.
        assert!(passes(json!("2026-03-01"), json!("2026-03-01")));
        assert!(passes(json!("2026-03-01"), json!("2026-03-02")));
        assert!(passes(json!("2026-03-01 10:00"), json!("2026-03-01T10:00:00.9")));
        // Offset-aware, as PHP's `strtotime` comparison is (fixtures `cycles_create_date_mixed_forms_*`).
        assert!(passes(
            json!("2026-03-20T10:00:00+02:00"),
            json!("2026-03-20T09:00:00Z")
        ));
        assert!(!passes(
            json!("2026-03-21T10:00:00+02:00"),
            json!("2026-03-21T07:00:00Z")
        ));
        assert!(!passes(json!("2026-03-22T10:00:00Z"), json!("2026-03-22T09:59:59Z")));
        assert_eq!(
            message(&json!({ "starts_at": "2026-03-02", "ends_at": "2026-03-01" }), RULES),
            "The ends at field must be a date after or equal to starts at."
        );
        assert_eq!(
            message(
                &json!({ "starts_at": "2026-03-01 10:00:01", "ends_at": "2026-03-01 10:00" }),
                RULES
            ),
            "The ends at field must be a date after or equal to starts at."
        );

        // The other side not a date, or absent: the comparison passes (`int >= null`); the other
        // field's own rules report it.
        assert_eq!(
            message(&json!({ "starts_at": "someday", "ends_at": "2026-03-01" }), RULES),
            "The starts at field must be a valid date."
        );
        assert_eq!(
            message(&json!({ "ends_at": "2026-03-01" }), RULES),
            "The starts at field is required."
        );
        const OPTIONAL_START: Rules = &[
            ("starts_at", "nullable|date"),
            ("ends_at", "nullable|date|after_or_equal:starts_at"),
        ];
        assert!(validate_rules(&json!({ "ends_at": "2026-03-01" }), OPTIONAL_START).is_ok());
        assert!(validate_rules(&json!({ "starts_at": null, "ends_at": "2026-03-01" }), OPTIONAL_START).is_ok());

        // This side not a date: fails against a date (`null >= int`), as Laravel lists both messages.
        assert_eq!(
            message(&json!({ "starts_at": "2026-03-01", "ends_at": "someday" }), RULES),
            "The ends at field must be a valid date. The ends at field must be a date after or equal to starts at."
        );
        // A field that is absent, blank or null is not compared (the rule is not implicit).
        assert!(validate_rules(&json!({ "starts_at": "2026-03-01", "ends_at": null }), OPTIONAL_START).is_ok());
        assert!(validate_rules(&json!({ "starts_at": "2026-03-01" }), OPTIONAL_START).is_ok());
    }

    #[test]
    fn after_or_equal_names_a_field_never_a_literal_date() {
        assert!(check_rules(&[("starts_at", "date"), ("ends_at", "after_or_equal:starts_at")]).is_ok());
        // A word Laravel reads as a relative date (`strtotime('today')`), or any name the rules do
        // not declare, would be compared with a missing argument and always pass: refused.
        assert!(check_rules(&[("ends_at", "after_or_equal:today")]).is_err());
        assert!(check_rules(&[("ends_at", "after_or_equal:starts_at")]).is_err());
        assert!(check_rules(&[("ends_at", "after_or_equal:2026-01-01")]).is_err());
        assert!(check_rules(&[("ends_at", "after_or_equal")]).is_err());
        assert!(check_rules(&[("ends_at", "after_or_equal:a,b")]).is_err());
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
