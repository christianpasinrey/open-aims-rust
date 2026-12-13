//! PHP: `App\Modules\Graphs\Mcp\Tools\GraphsMap`.
//!
//! The workspace, the rules, then one mode of [`MapQuery`]: `node` (one node described, or several
//! listed), `neighbors`, `path`, `hotspots` and `subgraph` (through [`graph_scope`]). Every read goes
//! through the door: a key, a file or a slug only another workspace has answers as a missing one.
//! The caps of D69 are [`map_query`](crate::modules::graphs::map_query)'s and
//! [`view`](crate::modules::graphs::view)'s.

use async_trait::async_trait;
use serde_json::{Map, Value, json};

use crate::mcp::validation::{Rules, php_empty, php_int, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::graphs::map_query::{Criteria, MAX_PATH, MapQuery};
use crate::modules::graphs::models::GraphNode;
use crate::modules::graphs::scope::graph_scope;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Ask the merged workspace map before touching code. mode=node: one node \
     by key, or by file (+class, +function) or namespace — with what it contains and every issue, \
     milestone or project graph that referenced it (several matches come back as a list). \
     mode=neighbors: nodes up to depth 1–3 around a node, with the relations between them. \
     mode=path: shortest connection between a node and `to` (a key). mode=hotspots: most \
     referenced nodes, filterable by context and kind. mode=subgraph: what a project \
     (project_slug) or milestone (milestone id) contributed, including its issues. Keys look like \
     \"open-aims:app/Models/Issue.php#Issue::milestone\" — see graphs-schema.";

const RULES: Rules = &[
    ("mode", "required|string|in:node,neighbors,path,hotspots,subgraph"),
    ("key", "nullable|string|max:1100"),
    ("file", "nullable|string|max:512"),
    ("class", "nullable|string|max:255"),
    ("function", "nullable|string|max:255"),
    ("namespace", "nullable|string|max:255"),
    ("to", "nullable|string|max:1100"),
    ("depth", "nullable|integer|min:1|max:3"),
    // `GraphVocabulary::CONTEXTS` (tied by a test).
    (
        "context",
        "nullable|in:backend,frontend,tests,database,infra,config,docs,other",
    ),
    ("kind", "nullable|in:file,class,function,resource"),
    ("project_slug", "nullable|string|max:200"),
    ("milestone", "nullable|integer|min:1"),
    ("limit", "nullable|integer|min:1|max:100"),
];

/// The criteria fields, in the rules' order (PHP's `Arr::only` of the validated data).
const CRITERIA: [&str; 5] = ["key", "file", "class", "function", "namespace"];

pub struct GraphsMap;

#[async_trait]
impl Tool for GraphsMap {
    fn name(&self) -> &'static str {
        "graphs-map"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "mode": { "description": "node | neighbors | path | hotspots | subgraph", "type": "string" },
                "key": { "description": "Canonical node key.", "type": "string" },
                "file": { "description": "Repo-relative file path (alternative to key).", "type": "string" },
                "class": { "description": "Class name, with or without file.", "type": "string" },
                "function": { "description": "Function name, with file and/or class.", "type": "string" },
                "namespace": { "description": "Namespace: lists its classes.", "type": "string" },
                "to": { "description": "mode=path: canonical key of the destination.", "type": "string" },
                "depth": { "description": "mode=neighbors: 1 to 3 (default 1).", "type": "integer" },
                "context": { "description": "Filter by context (neighbors, hotspots, subgraph).", "type": "string" },
                "kind": { "description": "mode=hotspots: file | class | function | resource.", "type": "string" },
                "project_slug": { "description": "mode=subgraph: project.", "type": "string" },
                "milestone": { "description": "mode=subgraph: milestone id.", "type": "integer" },
                "limit": { "description": "mode=hotspots: 1 to 100 (default 20).", "type": "integer" },
                "workspace_slug": { "description": "Workspace slug; see `current`.", "type": "string" },
            },
            "type": "object",
            "required": ["mode"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(graphs_map(ctx, &arguments)).await)
    }
}

/// PHP's `json_encode($value, JSON_UNESCAPED_SLASHES)` of a string: `"` and `\` escaped, control
/// characters as `\b \f \n \r \t` or `\u00XX`, every non-ASCII character as `\uXXXX` (UTF-16 code
/// units), `/` and DEL (0x7f) as they are.
fn php_json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='\u{7f}' => out.push(character),
            other => {
                let mut units = [0_u16; 2];
                for unit in other.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

/// PHP's `notFound`: the criteria PHP's `array_filter` keeps (`""` and `"0"` count as empty).
fn not_found(criteria: &[(&str, String)]) -> String {
    let kept: Vec<String> = criteria
        .iter()
        .filter(|(_, value)| !php_empty(Some(&Value::String(value.clone()))))
        .map(|(name, value)| format!("{}:{}", php_json_string(name), php_json_string(value)))
        .collect();
    if kept.is_empty() {
        return "Pass key, or file (+class, +function), or namespace to find a node.".to_owned();
    }
    format!("Node {{{}}} not found in the workspace map.", kept.join(","))
}

async fn graphs_map(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&GraphsMap, arguments)?;
    let text = |name: &str| args.get(name).map(php_string);
    let query = MapQuery::new(&ws);
    let given: Vec<(&str, String)> = CRITERIA
        .iter()
        .filter_map(|name| text(name).map(|value| (*name, value)))
        .collect();
    let value_of = |name: &str| {
        given
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, value)| value.as_str())
    };
    let criteria = Criteria {
        key: value_of("key"),
        file: value_of("file"),
        class: value_of("class"),
        function: value_of("function"),
        namespace: value_of("namespace"),
    };
    let context = text("context");
    let mode = text("mode").unwrap_or_default();

    // PHP's `single`: exactly one node, or the tool's error.
    let single = async || -> Result<GraphNode, ToolError> {
        let mut nodes = query.find(&criteria).await?;
        match nodes.len() {
            0 => Err(ToolError::message(not_found(&given))),
            1 => Ok(nodes.remove(0)),
            _ => {
                let keys: Vec<&str> = nodes.iter().take(10).map(|node| node.key.as_str()).collect();
                Err(ToolError::message(format!(
                    "Several nodes match; pass `key`. Matches: {}",
                    keys.join(", ")
                )))
            }
        }
    };

    match mode.as_str() {
        "node" => {
            let mut nodes = query.find(&criteria).await?;
            match nodes.len() {
                0 => Err(ToolError::message(not_found(&given))),
                1 => Ok(query.describe(&nodes.remove(0)).await?),
                count => Ok(json!({ "count": count, "nodes": MapQuery::listing(&nodes) })),
            }
        }
        "neighbors" => {
            let start = single().await?;
            let depth = args.get("depth").map_or(1, php_int);
            let depth = u8::try_from(depth.clamp(1, 3)).unwrap_or(1);
            Ok(query.neighbors(&start, depth, context.as_deref()).await?)
        }
        "path" => {
            let from = single().await?;
            if php_empty(args.get("to")) {
                return Err(ToolError::message(
                    "mode=path needs `to`: the canonical key of the destination node.",
                ));
            }
            let to_text = text("to").unwrap_or_default();
            let destination = query
                .find(&Criteria {
                    key: Some(&to_text),
                    ..Criteria::default()
                })
                .await?;
            let Some(to) = destination.into_iter().next() else {
                return Err(ToolError::message(format!(
                    "Node '{to_text}' not found in the workspace map."
                )));
            };
            let Some(path) = query.path(&from, &to).await? else {
                return Err(ToolError::message(format!(
                    "No path between '{}' and '{}' within {MAX_PATH} steps.",
                    from.key, to.key
                )));
            };
            let mut out = Map::new();
            out.insert("from".to_owned(), json!(from.key));
            out.insert("to".to_owned(), json!(to.key));
            if let Value::Object(path) = path {
                out.extend(path);
            }
            Ok(Value::Object(out))
        }
        "hotspots" => {
            let limit = args.get("limit").map_or(20, php_int);
            let limit = u64::try_from(limit).unwrap_or(1);
            let kind = text("kind");
            Ok(json!({
                "hotspots": query.hotspots(context.as_deref(), kind.as_deref(), limit).await?,
            }))
        }
        _ => {
            if php_empty(args.get("project_slug")) && php_empty(args.get("milestone")) {
                return Err(ToolError::message("mode=subgraph needs project_slug or milestone."));
            }
            let project_slug = text("project_slug");
            let milestone = args
                .get("milestone")
                .map(php_int)
                .map(|id| u64::try_from(id).unwrap_or_default());
            let scope = graph_scope(&ws, project_slug.as_deref(), milestone)
                .await?
                .map_err(|error| ToolError::message(error.to_string()))?;
            Ok(query.subgraph(scope, context.as_deref()).await?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RULES, not_found, php_json_string};

    #[test]
    fn the_context_rule_lists_the_vocabulary() {
        let rule = RULES.iter().find(|(name, _)| *name == "context").unwrap().1;
        let listed = rule.strip_prefix("nullable|in:").unwrap();
        assert_eq!(listed, crate::modules::graphs::vocabulary::CONTEXTS.join(","));
    }

    #[test]
    fn strings_are_encoded_as_phps_json_encode_with_unescaped_slashes() {
        assert_eq!(php_json_string("app/Models/Issue.php"), r#""app/Models/Issue.php""#);
        assert_eq!(php_json_string(r#"App\"x""#), r#""App\\\"x\"""#);
        assert_eq!(php_json_string("\u{c1}nimo"), r#""\u00c1nimo""#);
        assert_eq!(php_json_string("\u{1f600}"), r#""\ud83d\ude00""#);
        assert_eq!(php_json_string("a\nb\u{1}"), r#""a\nb\u0001""#);
        // DEL is left as is, as PHP's `json_encode` leaves it (review m2).
        assert_eq!(php_json_string("a\u{7f}b"), "\"a\u{7f}b\"");
    }

    #[test]
    fn the_criteria_php_counts_as_empty_are_left_out() {
        let text = |pairs: &[(&'static str, &str)]| {
            let owned: Vec<(&str, String)> = pairs.iter().map(|(name, value)| (*name, (*value).to_owned())).collect();
            not_found(&owned)
        };
        assert_eq!(
            text(&[("key", "0"), ("file", "")]),
            "Pass key, or file (+class, +function), or namespace to find a node."
        );
        assert_eq!(
            text(&[("key", ""), ("file", "a/B.php"), ("class", "0")]),
            r#"Node {"file":"a/B.php"} not found in the workspace map."#
        );
    }
}
