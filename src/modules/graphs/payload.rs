//! The graph payload of `graphs-attach` (PHP: `IngestGraph::validateSchema`), checked without the
//! database (decision D60).
//!
//! PHP hands the payload to Laravel's validator with nested wildcard rules
//! (`references.*.functions.*.name`), `distinct`, `present`, `required_with`, `size` and a closure,
//! and keeps the FIRST message of each failing attribute. This is a typed walk of that one fixed
//! schema which reproduces what the validator does with it:
//! - the attributes come in Laravel's order: the plain fields where they are written, then every
//!   wildcard rule in the order written, each expanded element by element (`ValidationRuleParser::
//!   explodeWildcardRules`). A wildcard rule that ENDS in `*` lists the elements that are scalars,
//!   null or empty arrays first and the non-empty arrays after them (it reads `Arr::dot` of the data,
//!   then appends the prefixes of deeper keys); any other wildcard rule lists one attribute per element
//!   of every array on its path, whatever the element is (`data_set` fills the leaf);
//! - a rule other than `required`, `present` and `required_with` is skipped for a missing value or a
//!   blank string, and for null when the attribute is `nullable`;
//! - the message names the attribute as written (`references.0.class_type`; wildcard attributes are
//!   not humanised), with Laravel's English text, the closure's text as is;
//! - `distinct` compares loosely (`in_array` without `strict`: `"1"`, `"01"` and `1` are one value),
//!   in constant time per element.
//!
//! Each message is prefixed by the readable path (`references.0` → `references[update]` when that
//! element's `id` is a non-empty string), then come the "already used by a reference." problems, and
//! the list is cut at 25. Every text is pinned by `mcp-calls-graphs-ingest.json`.
//!
//! Where PHP answers `-32603` this answers problems (D61): a `references` or `resources` that is not
//! an array, a resource whose `id` is an array or missing matching a reference `id` (Laravel's own
//! messages already say what is wrong), a class `""` without `namespace` or `class_type`, and a
//! function key longer than the column (see [`too_long_keys`]). The port also caps a graph at
//! [`MAX_FUNCTIONS_IN_ALL`] functions and `implements`, `throws` and `side_effects` at [`MAX_LIST`]
//! elements each (D62).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::ControlFlow;

use serde_json::Value;

use super::{keys, vocabulary};
use crate::mcp::validation::{
    is_filled, is_php_int, pcre_matches, php_is_numeric, php_numeric_str, php_string, php_trim,
};

pub const MAX_REFERENCES: usize = 300;
pub const MAX_RESOURCES: usize = 300;
pub const MAX_FUNCTIONS: usize = 100;
pub const MAX_EDGES: usize = 2000;
pub const MAX_TEXT: usize = 2000;
/// Functions of one graph in all (deviation D62; PHP allows 300 references of 100 functions).
pub const MAX_FUNCTIONS_IN_ALL: usize = 2000;
/// Elements of each `implements`, `throws` and `side_effects` (deviation D62; PHP has no cap).
pub const MAX_LIST: usize = 100;
/// Problems one answer lists (PHP's `array_slice($problems, 0, 25)`).
pub const MAX_PROBLEMS: usize = 25;
/// The `graph_nodes.key` column.
pub const MAX_KEY: usize = 1024;

const LOCAL_ID: &str = "/^[A-Za-z0-9_.-]+$/";
const IDENTIFIER: &str = "/^[A-Za-z_$][A-Za-z0-9_$]*$/";
const REPO: &str = "/^[a-z0-9][a-z0-9._-]*$/";
const UNSAFE_PATH: &str = "must be a path relative to the repository root using \"/\", without \"..\", \"#\" or \":\".";

/// The payload broke the schema: PHP's `InvalidGraphPayload`, at most [`MAX_PROBLEMS`] problems.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidGraph(pub Vec<String>);

impl fmt::Display for InvalidGraph {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Invalid graph: {}", self.0.join(" "))
    }
}

impl std::error::Error for InvalidGraph {}

/// A payload that passed [`validate`], in PHP's iteration order.
#[derive(Debug, Clone)]
pub struct GraphPayload {
    pub title: String,
    pub summary: String,
    pub stage: String,
    pub repo: String,
    pub r#ref: String,
    pub references: Vec<ReferenceInput>,
    pub resources: Vec<ResourceInput>,
    pub edges: Vec<EdgeInput>,
}

#[derive(Debug, Clone)]
pub struct ReferenceInput {
    /// The element's key in `references` (its index, or its key when `references` is an object).
    pub key: String,
    pub id: String,
    pub file: String,
    pub context: String,
    pub role: String,
    pub change: String,
    pub description: String,
    pub purpose: String,
    pub summary: String,
    pub language: Option<String>,
    pub class: Option<String>,
    pub namespace: Option<String>,
    pub class_type: Option<String>,
    pub extends: Option<String>,
    pub implements: Option<Value>,
    pub functions: Vec<FunctionInput>,
}

#[derive(Debug, Clone)]
pub struct FunctionInput {
    pub key: String,
    pub name: String,
    pub signature: String,
    pub visibility: String,
    pub summary: String,
    pub change: Option<String>,
    pub lines: Option<Value>,
    pub side_effects: Option<Value>,
    pub throws: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct ResourceInput {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub change: String,
}

#[derive(Debug, Clone)]
pub struct EdgeInput {
    /// The edge's key in `edges`, as PHP's `foreach ($edges as $index => $edge)` names it.
    pub key: String,
    pub from: String,
    pub to: String,
    pub relation: String,
    pub label: Option<String>,
}

impl ReferenceInput {
    /// The class, as PHP's `$reference['class'] ?? null`: `""` is a class (with the key `…#`).
    pub fn class(&self) -> Option<&str> {
        self.class.as_deref()
    }
}

#[derive(Clone, Copy)]
enum Rule {
    Required,
    Present,
    /// `required_with:` a sibling field of the same element.
    RequiredWith(&'static str),
    Nullable,
    Str,
    Array,
    Integer,
    Max(usize),
    Min(usize),
    Size(usize),
    Regex(&'static str),
    Distinct,
    In(&'static [&'static str]),
    SafePath,
}

impl Rule {
    fn implicit(self) -> bool {
        matches!(self, Self::Required | Self::Present | Self::RequiredWith(_))
    }
}

use Rule::{
    Array, Distinct, In, Integer, Max, Min, Nullable, Present, Regex, Required, RequiredWith, SafePath, Size, Str,
};

const TEXT: &[Rule] = &[Required, Str, Max(MAX_TEXT)];

/// PHP's rules, in the order written (`IngestGraph.php:90-143`), plus the D62 caps.
const RULES: &[(&str, &[Rule])] = &[
    ("title", &[Required, Str, Max(200)]),
    ("summary", TEXT),
    ("stage", &[Required, In(&vocabulary::STAGES)]),
    ("repo", &[Required, Str, Max(100), Regex(REPO)]),
    ("ref", &[Required, Str, Max(191)]),
    ("references", &[Required, Array, Min(1), Max(MAX_REFERENCES)]),
    ("references.*", &[Array]),
    ("references.*.id", &[Required, Str, Max(100), Regex(LOCAL_ID), Distinct]),
    ("references.*.file", &[Required, Str, Max(512), SafePath]),
    ("references.*.context", &[Required, In(&vocabulary::CONTEXTS)]),
    ("references.*.role", &[Required, In(&vocabulary::ROLES)]),
    ("references.*.change", &[Required, In(&vocabulary::CHANGES)]),
    ("references.*.description", TEXT),
    ("references.*.purpose", TEXT),
    ("references.*.summary", TEXT),
    ("references.*.language", &[Nullable, Str, Max(32)]),
    ("references.*.class", &[Nullable, Str, Max(255), Regex(IDENTIFIER)]),
    (
        "references.*.namespace",
        &[RequiredWith("class"), Nullable, Str, Max(255)],
    ),
    (
        "references.*.class_type",
        &[RequiredWith("class"), Nullable, In(&vocabulary::CLASS_TYPES)],
    ),
    ("references.*.extends", &[Nullable, Str, Max(255)]),
    ("references.*.implements", &[Nullable, Array, Max(MAX_LIST)]),
    ("references.*.implements.*", &[Str, Max(255)]),
    ("references.*.functions", &[Present, Array, Max(MAX_FUNCTIONS)]),
    ("references.*.functions.*", &[Array]),
    (
        "references.*.functions.*.name",
        &[Required, Str, Max(255), Regex(IDENTIFIER)],
    ),
    ("references.*.functions.*.signature", &[Required, Str, Max(1024)]),
    (
        "references.*.functions.*.visibility",
        &[Required, In(&vocabulary::VISIBILITIES)],
    ),
    ("references.*.functions.*.summary", TEXT),
    ("references.*.functions.*.change", &[Nullable, In(&vocabulary::CHANGES)]),
    ("references.*.functions.*.lines", &[Nullable, Array, Size(2)]),
    ("references.*.functions.*.lines.*", &[Integer, Min(1)]),
    (
        "references.*.functions.*.side_effects",
        &[Nullable, Array, Max(MAX_LIST)],
    ),
    (
        "references.*.functions.*.side_effects.*",
        &[In(&vocabulary::SIDE_EFFECTS)],
    ),
    ("references.*.functions.*.throws", &[Nullable, Array, Max(MAX_LIST)]),
    ("references.*.functions.*.throws.*", &[Str, Max(255)]),
    ("resources", &[Nullable, Array, Max(MAX_RESOURCES)]),
    ("resources.*", &[Array]),
    ("resources.*.id", &[Required, Str, Max(100), Regex(LOCAL_ID), Distinct]),
    ("resources.*.type", &[Required, In(&vocabulary::RESOURCE_TYPES)]),
    ("resources.*.name", &[Required, Str, Max(255)]),
    ("resources.*.description", TEXT),
    ("resources.*.change", &[Required, In(&vocabulary::CHANGES)]),
    ("edges", &[Nullable, Array, Max(MAX_EDGES)]),
    ("edges.*", &[Array]),
    ("edges.*.from", &[Required, Str, Max(1100)]),
    ("edges.*.to", &[Required, Str, Max(1100)]),
    ("edges.*.relation", &[Required, In(&vocabulary::RELATIONS)]),
    ("edges.*.label", &[Nullable, Str, Max(255)]),
];

/// The entries of a PHP array (a JSON list or object), keys as PHP prints them.
fn entries(value: &Value) -> Option<Vec<(String, &Value)>> {
    let entries = match value {
        Value::Array(items) => Some(
            items
                .iter()
                .enumerate()
                .map(|(index, item)| (index.to_string(), item))
                .collect(),
        ),
        Value::Object(fields) => Some(fields.iter().map(|(key, item)| (key.clone(), item)).collect()),
        _ => None,
    };
    note_held(entries.as_ref().map_or(0, Vec::len));
    entries
}

fn is_array(value: &Value) -> bool {
    value.is_array() || value.is_object()
}

fn child<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    match value {
        Value::Array(items) => key
            .parse::<usize>()
            .ok()
            .filter(|_| canonical_index(key))
            .and_then(|index| items.get(index)),
        Value::Object(fields) => fields.get(key),
        _ => None,
    }
}

fn canonical_index(key: &str) -> bool {
    key == "0" || (!key.starts_with('0') && !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit()))
}

/// `Arr::get($data, $attribute)` along segments.
fn value_at<'v>(payload: &'v Value, path: &[String]) -> Option<&'v Value> {
    path.iter().try_fold(payload, |value, key| child(value, key))
}

/// Visits the attributes one rule pattern expands to, in Laravel's order (see the module doc), one
/// at a time; `visit` answers `Break` to stop the walk. Nothing is held per element: the walk owns one
/// path of a few segments, so a payload of hundreds of thousands of elements costs no more memory
/// than a small one (final security review I1: every pattern used to be expanded into one owned path
/// per element before the first check, about 100 times the body).
fn each_attribute(payload: &Value, pattern: &[&str], visit: &mut Visit<'_>) -> ControlFlow<()> {
    let mut prefix = Vec::new();
    if pattern.last() == Some(&"*") {
        walk_dotted(Some(payload), pattern, &mut prefix, Pass::Leaves, visit)?;
        walk_dotted(Some(payload), pattern, &mut prefix, Pass::Containers, visit)
    } else {
        walk_filled(Some(payload), pattern, &mut prefix, visit)
    }
}

type Visit<'v> = dyn FnMut(&[String]) -> ControlFlow<()> + 'v;

/// The attributes of one pattern, collected (tests only: the validator walks them one at a time).
#[cfg(test)]
fn expand(payload: &Value, pattern: &[&str]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let _ = each_attribute(payload, pattern, &mut |path| {
        out.push(path.to_vec());
        ControlFlow::Continue(())
    });
    out
}

// The most attribute paths (or array entries) the validator holds at once: what it allocates in
// proportion to the payload. Read by the tests that pin the validator's memory (final security
// review I1); `note_held` is a no-op outside tests.
#[cfg(test)]
thread_local! {
    static HELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn note_held(count: usize) {
    HELD.with(|held| held.set(held.get().max(count)));
}

#[cfg(not(test))]
fn note_held(_: usize) {}

/// Calls `each` for every entry of a PHP array (a JSON list or object) with the entry's key pushed
/// on `prefix`, in order, until it answers `Break`.
fn each_entry(
    value: &Value,
    prefix: &mut Vec<String>,
    each: &mut dyn FnMut(&mut Vec<String>, &Value) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let mut step = |prefix: &mut Vec<String>, key: String, item: &Value| {
        prefix.push(key);
        let flow = each(prefix, item);
        prefix.pop();
        flow
    };
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                step(prefix, index.to_string(), item)?;
            }
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                step(prefix, key.clone(), item)?;
            }
        }
        _ => {}
    }
    ControlFlow::Continue(())
}

/// A pattern that does not end in `*`: every element of every array on the path, the leaf present or
/// not (`data_set($copy, $pattern, null, true)`).
fn walk_filled(
    value: Option<&Value>,
    pattern: &[&str],
    prefix: &mut Vec<String>,
    visit: &mut Visit<'_>,
) -> ControlFlow<()> {
    let Some((segment, rest)) = pattern.split_first() else {
        return visit(prefix);
    };
    if *segment == "*" {
        match value {
            Some(value) => each_entry(value, prefix, &mut |prefix, item| {
                walk_filled(Some(item), rest, prefix, visit)
            }),
            None => ControlFlow::Continue(()),
        }
    } else {
        let next = value
            .filter(|value| is_array(value))
            .and_then(|value| child(value, segment));
        prefix.push((*segment).to_owned());
        let flow = walk_filled(next, rest, prefix, visit);
        prefix.pop();
        flow
    }
}

/// The two passes of a pattern ending in `*` (Laravel appends the non-empty arrays after the leaves).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Leaves,
    Containers,
}

/// A pattern ending in `*`, read from the data as `Arr::dot` flattens it: in [`Pass::Leaves`] the
/// leaves (scalars, null, empty arrays) in order, in [`Pass::Containers`] the non-empty arrays, which
/// Laravel appends after the leaves (and only with non-empty keys on the path: its prefix pattern is
/// `[^.]+`).
fn walk_dotted(
    value: Option<&Value>,
    pattern: &[&str],
    prefix: &mut Vec<String>,
    pass: Pass,
    visit: &mut Visit<'_>,
) -> ControlFlow<()> {
    let Some(value) = value else {
        return ControlFlow::Continue(());
    };
    let Some((segment, rest)) = pattern.split_first() else {
        return ControlFlow::Continue(());
    };
    if *segment == "*" {
        each_entry(value, prefix, &mut |prefix, item| {
            if !rest.is_empty() {
                return walk_dotted(Some(item), rest, prefix, pass, visit);
            }
            let empty = element_count(item).is_none_or(|count| count == 0);
            match pass {
                Pass::Leaves if empty => visit(prefix),
                Pass::Containers if !empty && prefix.iter().all(|key| !key.is_empty()) => visit(prefix),
                _ => ControlFlow::Continue(()),
            }
        })
    } else if is_array(value) {
        prefix.push((*segment).to_owned());
        let flow = walk_dotted(child(value, segment), rest, prefix, pass, visit);
        prefix.pop();
        flow
    } else {
        ControlFlow::Continue(())
    }
}

/// A key as PHP's array would hold it: `"5"` is the integer 5, `"05"` stays a string.
fn php_int_key(key: &str) -> Option<i64> {
    let digits = key.strip_prefix('-').unwrap_or(key);
    let canonical =
        digits == "0" || (!digits.is_empty() && !digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit()));
    if !canonical || key == "-0" {
        return None;
    }
    key.parse::<i64>().ok()
}

/// `$array[$int]` of a PHP array decoded from JSON.
fn by_int_key(value: &Value, index: i64) -> Option<&Value> {
    match value {
        Value::Array(items) => usize::try_from(index).ok().and_then(|index| items.get(index)),
        Value::Object(fields) => fields
            .iter()
            .find(|(key, _)| php_int_key(key) == Some(index))
            .map(|(_, item)| item),
        _ => None,
    }
}

/// PHP's `readablePath`: `references.0.functions.1.name` → `references[update].functions.1.name`
/// when element `(int) 0` has a non-empty string `id`.
fn readable_path(attribute: &str, payload: &Value) -> String {
    for root in ["references", "resources"] {
        let Some(rest) = attribute.strip_prefix(root).and_then(|rest| rest.strip_prefix('.')) else {
            continue;
        };
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return attribute.to_owned();
        }
        // `(int)` saturates at PHP_INT_MAX.
        let index = rest[..digits].parse::<i64>().unwrap_or(i64::MAX);
        let id = payload
            .get(root)
            .and_then(|elements| by_int_key(elements, index))
            .and_then(|element| element.get("id").filter(|_| is_array(element)))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        return match id {
            Some(id) => format!("{root}[{id}]{}", &rest[digits..]),
            None => attribute.to_owned(),
        };
    }
    attribute.to_owned()
}

/// PHP 8's loose `==` between a string that passed `LOCAL_ID` and the other values `distinct` sees,
/// counted so each element is checked in constant time.
#[derive(Default)]
struct LooseValues {
    strings: HashMap<String, usize>,
    integers: HashMap<i64, usize>,
    floats: HashMap<u64, usize>,
    trues: usize,
    falses: usize,
}

enum Numeric {
    Int(i64),
    Float(f64),
}

fn numeric_of_text(text: &str) -> Option<Numeric> {
    if !php_numeric_str(text) {
        return None;
    }
    let trimmed = text.trim_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    match trimmed.parse::<i64>() {
        Ok(int) if !trimmed.contains(['.', 'e', 'E']) => Some(Numeric::Int(int)),
        _ => trimmed.parse::<f64>().ok().map(Numeric::Float),
    }
}

fn float_key(float: f64) -> u64 {
    if float == 0.0 {
        0.0_f64.to_bits()
    } else {
        float.to_bits()
    }
}

impl LooseValues {
    fn add(&mut self, value: &Value, by: isize) {
        let bump = |count: &mut usize| *count = count.saturating_add_signed(by);
        match value {
            Value::String(text) => {
                bump(self.strings.entry(text.clone()).or_default());
                match numeric_of_text(text) {
                    Some(Numeric::Int(int)) => bump(self.integers.entry(int).or_default()),
                    Some(Numeric::Float(float)) => bump(self.floats.entry(float_key(float)).or_default()),
                    None => {}
                }
            }
            Value::Number(number) => match number.as_i64() {
                Some(int) => bump(self.integers.entry(int).or_default()),
                None => bump(
                    self.floats
                        .entry(float_key(number.as_f64().unwrap_or(0.0)))
                        .or_default(),
                ),
            },
            Value::Bool(true) => bump(&mut self.trues),
            Value::Bool(false) => bump(&mut self.falses),
            _ => {}
        }
    }

    /// Whether another value equals `text` loosely (`text` is non-empty and has no whitespace).
    fn contains(&self, text: &str) -> bool {
        let positive = |count: Option<&usize>| count.is_some_and(|count| *count > 0);
        if positive(self.strings.get(text)) && numeric_of_text(text).is_none() {
            return true;
        }
        if (self.trues > 0 && text != "0") || (self.falses > 0 && text == "0") {
            return true;
        }
        match numeric_of_text(text) {
            Some(Numeric::Int(int)) => {
                positive(self.integers.get(&int)) || positive(self.floats.get(&float_key(int as f64)))
            }
            Some(Numeric::Float(float)) => {
                positive(self.floats.get(&float_key(float)))
                    || (float.fract() == 0.0 && float.abs() < 9.2e18 && positive(self.integers.get(&(float as i64))))
            }
            None => false,
        }
    }
}

/// The `distinct` values of one array's `id`s (`Arr::dot`: an `id` that is a non-empty array is
/// flattened away and never compared).
fn distinct_values(elements: Option<&Value>) -> LooseValues {
    let mut values = LooseValues::default();
    for element in element_values(elements) {
        if is_array(element)
            && let Some(id) = element.get("id")
            && !element_count(id).is_some_and(|count| count > 0)
        {
            values.add(id, 1);
        }
    }
    values
}

struct Checker<'p> {
    payload: &'p Value,
    messages: Vec<String>,
    distinct: HashMap<&'static str, LooseValues>,
}

impl Checker<'_> {
    fn full(&self) -> bool {
        self.messages.len() >= MAX_PROBLEMS
    }

    fn check(&mut self, pattern: &'static str, path: &[String], rules: &[Rule]) {
        let value = value_at(self.payload, path);
        let blank = matches!(value, Some(Value::String(text)) if php_trim(text).is_empty());
        let nullable = rules.iter().any(|rule| matches!(rule, Nullable));
        let attribute = path.join(".");
        for &rule in rules {
            if matches!(rule, Nullable) {
                continue;
            }
            if !rule.implicit() && (value.is_none() || blank || (nullable && matches!(value, Some(Value::Null)))) {
                continue;
            }
            if let Some(message) = self.fails(pattern, path, &attribute, value, rule, rules) {
                let readable = readable_path(&attribute, self.payload);
                self.messages.push(format!("{readable}: {message}"));
                return;
            }
        }
    }

    fn fails(
        &mut self,
        pattern: &'static str,
        path: &[String],
        attribute: &str,
        value: Option<&Value>,
        rule: Rule,
        rules: &[Rule],
    ) -> Option<String> {
        let null = Value::Null;
        let given = value.unwrap_or(&null);
        let kind = if rules.iter().any(|rule| matches!(rule, Integer)) {
            "numeric"
        } else if rules.iter().any(|rule| matches!(rule, Array)) {
            "array"
        } else {
            "string"
        };
        let size = || -> f64 {
            if kind == "numeric" && php_is_numeric(given) {
                return php_trim(&php_string(given)).parse().unwrap_or(0.0);
            }
            match given {
                Value::Array(items) => items.len() as f64,
                Value::Object(fields) => fields.len() as f64,
                other => php_string(other).chars().count() as f64,
            }
        };
        let passes = match rule {
            Required => is_filled(given),
            Present => value.is_some(),
            RequiredWith(sibling) => {
                let mut other = path[..path.len() - 1].to_vec();
                other.push(sibling.to_owned());
                let other = value_at(self.payload, &other).unwrap_or(&null);
                !is_filled(other) || is_filled(given)
            }
            Nullable => true,
            Str => given.is_string(),
            Array => is_array(given),
            Integer => is_php_int(given),
            Max(max) => size() <= max as f64,
            Min(min) => size() >= min as f64,
            Size(expected) => size() == expected as f64,
            Regex(pattern) => (given.is_string() || php_is_numeric(given)) && pcre_matches(pattern, &php_string(given)),
            In(values) => !is_array(given) && values.contains(&php_string(given).as_str()),
            SafePath => given.as_str().is_none_or(|path| !unsafe_path(path)),
            Distinct => {
                let root = &path[..path.len() - 2];
                let payload = self.payload;
                let values = self
                    .distinct
                    .entry(pattern)
                    .or_insert_with(|| distinct_values(value_at(payload, root)));
                values.add(given, -1);
                let duplicate = given.as_str().is_some_and(|text| values.contains(text));
                values.add(given, 1);
                !duplicate
            }
        };
        if passes {
            return None;
        }
        Some(match rule {
            Required => format!("The {attribute} field is required."),
            Present => format!("The {attribute} field must be present."),
            RequiredWith(sibling) => {
                let mut other = path[..path.len() - 1].to_vec();
                other.push(sibling.to_owned());
                format!("The {attribute} field is required when {} is present.", other.join("."))
            }
            Str => format!("The {attribute} field must be a string."),
            Array => format!("The {attribute} field must be an array."),
            Integer => format!("The {attribute} field must be an integer."),
            Max(max) => match kind {
                "numeric" => format!("The {attribute} field must not be greater than {max}."),
                "array" => format!("The {attribute} field must not have more than {max} items."),
                _ => format!("The {attribute} field must not be greater than {max} characters."),
            },
            Min(min) => match kind {
                "numeric" => format!("The {attribute} field must be at least {min}."),
                "array" => format!("The {attribute} field must have at least {min} items."),
                _ => format!("The {attribute} field must be at least {min} characters."),
            },
            Size(size) => match kind {
                "array" => format!("The {attribute} field must contain {size} items."),
                _ => format!("The {attribute} field must be {size} characters."),
            },
            Regex(_) => format!("The {attribute} field format is invalid."),
            In(_) => format!("The selected {attribute} is invalid."),
            Distinct => format!("The {attribute} field has a duplicate value."),
            SafePath => UNSAFE_PATH.to_owned(),
            Nullable => unreachable!("nullable never fails"),
        })
    }
}

/// PHP's `safePath` closure.
fn unsafe_path(path: &str) -> bool {
    path.starts_with('/')
        || path.contains(['\\', '#', ':'])
        || path.split('/').any(|segment| segment == ".." || segment.is_empty())
}

/// The problems of `payload` in PHP's order, before the cut; empty when it is valid.
fn problems(payload: &Value) -> Vec<String> {
    let mut checker = Checker {
        payload,
        messages: Vec::new(),
        distinct: HashMap::new(),
    };
    // Laravel keeps the plain fields where they are written and appends every wildcard's attributes.
    let ordered = RULES
        .iter()
        .filter(|(pattern, _)| !pattern.contains('*'))
        .chain(RULES.iter().filter(|(pattern, _)| pattern.contains('*')));
    for (pattern, rules) in ordered {
        let segments: Vec<&str> = pattern.split('.').collect();
        let flow = each_attribute(payload, &segments, &mut |path| {
            if checker.full() {
                return ControlFlow::Break(());
            }
            checker.check(pattern, path, rules);
            ControlFlow::Continue(())
        });
        if flow.is_break() {
            return checker.messages;
        }
    }
    let mut problems = checker.messages;

    // PHP: a resource whose `id` is strictly one of the references' ids. A missing or array `id` made
    // PHP fail on the message itself (D61); Laravel's messages above already name it. One set of the
    // references' ids, so each resource is one lookup (final security review M1: it was a scan).
    let reference_ids: HashSet<StrictKey> = element_values(payload.get("references"))
        .filter_map(|reference| reference.get("id").filter(|_| is_array(reference)))
        .filter_map(StrictKey::of)
        .collect();
    for resource in element_values(payload.get("resources")) {
        let Some(id) = resource.get("id").filter(|_| is_array(resource)) else {
            continue;
        };
        if StrictKey::of(id).is_some_and(|key| reference_ids.contains(&key)) {
            problems.push(format!(
                "resources[{}].id: already used by a reference.",
                php_string(id)
            ));
        }
    }

    // D62: functions of the whole graph.
    let functions: usize = element_values(payload.get("references"))
        .filter_map(|reference| reference.get("functions").filter(|_| is_array(reference)))
        .filter_map(element_count)
        .sum();
    if functions > MAX_FUNCTIONS_IN_ALL {
        problems.push(format!("functions: at most {MAX_FUNCTIONS_IN_ALL} functions in all."));
    }
    problems
}

/// A scalar as PHP's `===` compares it (`in_array(.., true)`): two values are strictly equal exactly
/// when their keys are equal. Integers by value; other numbers (floats, integers past `i64`) by
/// whether they are floats and by their value (`-0.0` is `0.0`); strings, booleans and null as
/// themselves. An array or object compares with no scalar and has no key.
#[derive(PartialEq, Eq, Hash)]
enum StrictKey {
    Int(i64),
    Number { float: bool, bits: u64 },
    Text(String),
    Bool(bool),
    Null,
}

impl StrictKey {
    fn of(value: &Value) -> Option<Self> {
        Some(match value {
            Value::Number(number) => match number.as_i64() {
                Some(int) => Self::Int(int),
                None => {
                    let value = number.as_f64().unwrap_or(0.0);
                    let value = if value == 0.0 { 0.0 } else { value };
                    Self::Number {
                        float: number.is_f64(),
                        bits: value.to_bits(),
                    }
                }
            },
            Value::String(text) => Self::Text(text.clone()),
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Null => Self::Null,
            Value::Array(_) | Value::Object(_) => return None,
        })
    }
}

/// The elements of a PHP array (a JSON list or object), without their keys.
fn element_values(value: Option<&Value>) -> Box<dyn Iterator<Item = &Value> + '_> {
    match value {
        Some(Value::Array(items)) => Box::new(items.iter()),
        Some(Value::Object(fields)) => Box::new(fields.values()),
        _ => Box::new(std::iter::empty()),
    }
}

/// How many elements a PHP array has; `None` for a scalar.
fn element_count(value: &Value) -> Option<usize> {
    match value {
        Value::Array(items) => Some(items.len()),
        Value::Object(fields) => Some(fields.len()),
        _ => None,
    }
}

/// Checks `payload` (the tool's arguments reduced to PHP's eight keys) against the schema, and reads
/// it into a [`GraphPayload`]. No database: the edge endpoints that name existing nodes are checked
/// by [`unknown_endpoints`](super::ingest::unknown_endpoints).
pub fn validate(payload: &Value) -> Result<GraphPayload, InvalidGraph> {
    let mut problems = problems(payload);
    if !problems.is_empty() {
        problems.truncate(MAX_PROBLEMS);
        return Err(InvalidGraph(problems));
    }
    Ok(read(payload))
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).map(php_string).unwrap_or_default()
}

fn optional_text(value: &Value, key: &str) -> Option<String> {
    value.get(key).filter(|value| !value.is_null()).map(php_string)
}

fn optional_list(value: &Value, key: &str) -> Option<Value> {
    value.get(key).filter(|value| !value.is_null()).cloned()
}

/// A valid payload as typed values.
fn read(payload: &Value) -> GraphPayload {
    let list = |key: &str| payload.get(key).and_then(entries).unwrap_or_default();
    GraphPayload {
        title: text(payload, "title"),
        summary: text(payload, "summary"),
        stage: text(payload, "stage"),
        repo: text(payload, "repo"),
        r#ref: text(payload, "ref"),
        references: list("references")
            .into_iter()
            .map(|(key, reference)| ReferenceInput {
                key,
                id: text(reference, "id"),
                file: text(reference, "file"),
                context: text(reference, "context"),
                role: text(reference, "role"),
                change: text(reference, "change"),
                description: text(reference, "description"),
                purpose: text(reference, "purpose"),
                summary: text(reference, "summary"),
                language: optional_text(reference, "language"),
                class: optional_text(reference, "class"),
                namespace: optional_text(reference, "namespace"),
                class_type: optional_text(reference, "class_type"),
                extends: optional_text(reference, "extends"),
                implements: optional_list(reference, "implements"),
                functions: reference
                    .get("functions")
                    .and_then(entries)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(key, function)| FunctionInput {
                        key,
                        name: text(function, "name"),
                        signature: text(function, "signature"),
                        visibility: text(function, "visibility"),
                        summary: text(function, "summary"),
                        change: optional_text(function, "change"),
                        lines: optional_list(function, "lines"),
                        side_effects: optional_list(function, "side_effects"),
                        throws: optional_list(function, "throws"),
                    })
                    .collect(),
            })
            .collect(),
        resources: list("resources")
            .into_iter()
            .map(|(_, resource)| ResourceInput {
                id: text(resource, "id"),
                kind: text(resource, "type"),
                name: text(resource, "name"),
                description: text(resource, "description"),
                change: text(resource, "change"),
            })
            .collect(),
        edges: list("edges")
            .into_iter()
            .map(|(key, edge)| EdgeInput {
                key,
                from: text(edge, "from"),
                to: text(edge, "to"),
                relation: text(edge, "relation"),
                label: optional_text(edge, "label"),
            })
            .collect(),
    }
}

/// D61: what PHP's write fails on (`-32603`) in a payload that passed every check, as problems, at most
/// [`MAX_PROBLEMS`]: a class `""` (a class to PHP, which then reads `namespace` and `class_type`
/// unchecked) without one of them, and a function key longer than `graph_nodes.key`. PHP gets that far
/// only with a payload whose edges passed too, so the caller checks this last.
pub fn unwritable(payload: &GraphPayload, original: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    for (key, reference) in original.get("references").and_then(entries).unwrap_or_default() {
        if reference.get("class").and_then(Value::as_str) == Some("") {
            for field in ["namespace", "class_type"] {
                if reference.get(field).is_none() && problems.len() < MAX_PROBLEMS {
                    let attribute = format!("references.{key}.{field}");
                    problems.push(format!(
                        "{}: The {attribute} field is required when references.{key}.class is present.",
                        readable_path(&attribute, original)
                    ));
                }
            }
        }
    }
    for reference in &payload.references {
        for function in &reference.functions {
            let key = keys::function(&payload.repo, &reference.file, reference.class(), &function.name);
            if key.chars().count() > MAX_KEY && problems.len() < MAX_PROBLEMS {
                let attribute = format!("references.{}.functions.{}.name", reference.key, function.key);
                problems.push(format!(
                    "{}: the canonical key is longer than {MAX_KEY} characters.",
                    readable_path(&attribute, original)
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{HELD, MAX_PROBLEMS, expand, problems, readable_path};

    fn joined(payload: &serde_json::Value, pattern: &str) -> Vec<String> {
        let segments: Vec<&str> = pattern.split('.').collect();
        expand(payload, &segments)
            .into_iter()
            .map(|path| path.join("."))
            .collect()
    }

    #[test]
    fn a_wildcard_ending_in_a_star_lists_leaves_before_non_empty_arrays() {
        let payload = json!({ "references": [{ "implements": [["a"], 5, [], null, { "b": 1 }, "ok"] }, "x"] });
        assert_eq!(
            joined(&payload, "references.*.implements.*"),
            [
                "references.0.implements.1",
                "references.0.implements.2",
                "references.0.implements.3",
                "references.0.implements.5",
                "references.0.implements.0",
                "references.0.implements.4",
            ]
        );
        assert_eq!(
            joined(&payload, "references.*.id"),
            ["references.0.id", "references.1.id"]
        );
        assert_eq!(joined(&payload, "references.*.functions.*.name"), Vec::<String>::new());
    }

    /// About 700,000 empty objects in `references` fit the 2 MiB body: the validator walks them
    /// without holding a path (or an entry) per element, and still answers PHP's 25 problems (final
    /// security review I1: two expansions of 700,000 paths were held before the cut).
    #[test]
    fn an_attacker_sized_array_is_walked_without_holding_its_paths() {
        let references: Vec<serde_json::Value> = (0..700_000).map(|_| json!({})).collect();
        let payload = json!({ "references": references });
        HELD.with(|held| held.set(0));
        let problems = problems(&payload);
        let held = HELD.with(std::cell::Cell::get);
        assert_eq!(problems.len(), MAX_PROBLEMS);
        assert_eq!(problems[0], "title: The title field is required.");
        assert_eq!(
            problems[5],
            "references: The references field must not have more than 300 items."
        );
        assert_eq!(problems[6], "references.0.id: The references.0.id field is required.");
        assert_eq!(
            problems[24],
            "references.18.id: The references.18.id field is required."
        );
        assert!(held <= 64, "{held} paths held at once");
    }

    #[test]
    fn the_readable_path_follows_phps_int_cast() {
        let payload = json!({ "references": { "5": { "id": "five" }, "07": { "id": "seven" }, "1a": { "id": "x" } } });
        assert_eq!(readable_path("references.5.role", &payload), "references[five].role");
        assert_eq!(readable_path("references.07.role", &payload), "references.07.role");
        assert_eq!(readable_path("references.1a.role", &payload), "references.1a.role");
        assert_eq!(readable_path("edges.0.to", &payload), "edges.0.to");
    }
}
