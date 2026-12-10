//! Every query on a workspace-owned model goes through `CurrentWorkspace` (`src/core/workspace.rs`).
//!
//! The owned models are discovered from their `impl WorkspaceOwned for X` blocks (cross-checked
//! with the compiler by `discovered_owned_models_match_the_compiler`), never listed by hand. The
//! scan reads whole files with comments and string literals blanked out, so rustfmt's line breaks,
//! a builder held in a variable, or a mention in a doc comment change nothing.
//!
//! Exceptions live in `tests/arch/unscoped-allowlist.txt`, one construct per line:
//! `path :: rule :: substring of the flagged line :: reason`. An entry that matches nothing fails.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use app::core::workspace::WorkspaceOwned;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::workspaces::models::WorkspaceMember;
use regex::Regex;

const DOOR: &str = "src/core/workspace.rs";
const ALLOWLIST: &str = "tests/arch/unscoped-allowlist.txt";

/// Every associated function `#[model]` and `#[factory]` generate that reads or writes rows.
const ENTRY_POINTS: &str = "query|all|find|find_or_fail|find_many|first_where|create|destroy|insert|upsert|\
                            first_or_create|update_or_create|factory|__row";

/// The rules of `scan`, plus `unowned-model` from `unowned_models`.
const SCAN_RULES: &[&str] = &[
    "query-entry",
    "self-entry",
    "create-literal",
    "builder-create",
    "binding",
    "relation",
    "raw-sql",
    "alias",
    "plumbing",
    "workspace-id-write",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Violation {
    path: String,
    line: usize,
    rule: &'static str,
    subject: String,
    text: String,
}

#[derive(Debug)]
struct AllowEntry {
    path: String,
    rule: String,
    substring: String,
}

// ---------------------------------------------------------------------------------------------
// The checks over the real sources.

#[test]
fn no_unscoped_queries_on_workspace_owned_models() {
    let root = root();
    let sources = sources(root);
    let owned = owned_models(&sources);
    let relations = relations_to(&owned, &sources);

    let violations = sources
        .iter()
        .filter(|(path, _)| path.as_str() != DOOR)
        .flat_map(|(path, source)| scan(path, source, &owned, &relations))
        .collect::<Vec<_>>();

    assert_allowed(&violations, SCAN_RULES);
}

#[test]
fn every_workspace_table_model_is_workspace_owned() {
    let root = root();
    let violations = unowned_models(&sources(root), &schema(root));

    assert_allowed(&violations, &["unowned-model"]);
}

#[test]
fn workspace_owned_models_declare_their_parents() {
    let root = root();
    let missing = undeclared_parents(&sources(root), &schema(root));

    assert!(
        missing.is_empty(),
        "foreign keys to workspace-owned tables missing from `REFERENCES` \
         (add `Reference::parent::<Parent, _>(Model::column)`):\n{}",
        missing.join("\n")
    );
}

/// The regex discovery and the compiler agree on which models are owned, and on their tables.
/// Adding an `impl WorkspaceOwned` means adding the type here too, or this test fails.
#[test]
fn discovered_owned_models_match_the_compiler() {
    fn owned<M: WorkspaceOwned>() -> (String, String) {
        (M::META.name.to_owned(), M::META.table.to_owned())
    }
    let compiler = BTreeMap::from([
        owned::<WorkspaceMember>(),
        owned::<Team>(),
        owned::<WorkflowState>(),
        owned::<Issue>(),
        owned::<Project>(),
        owned::<ProjectMilestone>(),
    ]);

    assert_eq!(owned_models(&sources(root())), compiler);
}

// ---------------------------------------------------------------------------------------------
// The checks fed synthetic sources: each proves a rule fires, or stays quiet, on purpose.

#[test]
fn undeclared_parent_reference_fails_the_arch_test() {
    let root = root();
    let mut sources = sources(root);
    let issues = sources.get_mut("src/modules/issues/models.rs").unwrap();
    let declaration = "Reference::parent::<Team, _>(Issue::team_id),";
    assert!(
        issues.contains(declaration),
        "the declaration this test removes still exists"
    );
    *issues = issues.replace(declaration, "");

    let missing = undeclared_parents(&sources, &schema(root));

    assert_eq!(missing, vec!["Issue: issues.team_id -> teams".to_owned()]);
}

#[test]
fn unowned_workspace_model_fails_the_arch_test() {
    let root = root();
    let mut sources = sources(root);
    sources.insert(
        "src/modules/initiatives/models.rs".into(),
        "#[model]\n#[derive(Debug)]\npub struct Initiative {\n    pub id: u64,\n    pub workspace_id: u64,\n}\n\n\
         #[model(table = \"comments\")]\npub struct IssueComment {\n    pub id: u64,\n    pub issue_id: u64,\n}\n"
            .into(),
    );

    let flagged = unowned_models(&sources, &schema(root))
        .into_iter()
        .map(|v| (v.path, v.subject))
        .collect::<Vec<_>>();

    assert_eq!(
        flagged,
        vec![
            ("src/modules/initiatives/models.rs".to_owned(), "Initiative".to_owned()),
            (
                "src/modules/initiatives/models.rs".to_owned(),
                "IssueComment".to_owned()
            ),
        ]
    );
}

#[test]
fn path_qualified_and_generic_impls_are_discovered() {
    let sources = BTreeMap::from([(
        "src/x.rs".to_owned(),
        "impl crate::core::workspace::WorkspaceOwned for crate::modules::x::Widget {}\n\
         impl<T> workspace::WorkspaceOwned for Gadget<T> {}\n\
         // impl WorkspaceOwned for Commented {}\n"
            .to_owned(),
    )]);

    let owned = owned_models(&sources);

    assert_eq!(owned.keys().collect::<Vec<_>>(), vec!["Gadget", "Widget"]);
}

#[test]
fn builder_create_is_caught_however_rustfmt_wraps_it() {
    let multiline = "pub async fn store(ws: CurrentWorkspace) -> laravel::Result<()> {
    ws.query::<WorkflowState>()
        .create()
        .team_id(input.team_id)
        .name(&input.name)
        .await?;
    Ok(())
}";
    assert_eq!(rules_hit(multiline), vec![("builder-create", ".create()".to_owned())]);
}

#[test]
fn builder_create_is_caught_through_a_variable() {
    let through_variable = "let states = ws.query::<WorkflowState>();
let state = states.create().name(\"x\").await?;";
    assert_eq!(
        rules_hit(through_variable),
        vec![(
            "builder-create",
            "let state = states.create().name(\"x\").await?;".to_owned()
        )]
    );
}

#[test]
fn create_many_is_caught() {
    let many = "ws.query::<Team>()\n    .create_many(drafts)\n    .await?;";
    assert_eq!(
        rules_hit(many),
        vec![("builder-create", ".create_many(drafts)".to_owned())]
    );
}

#[test]
fn comments_and_strings_do_not_trip_the_scanner() {
    let quiet = "/// Never call `.create()` on `ws.query::<Issue>()`, nor `Issue::query()`.
// Issue::query().create()
/* block: Issue::find(1) and .create_many(x) */
let help = \"call .create() or Issue::all() if you dare\";
let c = '\"';
let raw = r#\"Issue::query().create()\"#;";
    assert_eq!(rules_hit(quiet), Vec::<(&str, String)>::new());
}

#[test]
fn the_sanctioned_door_calls_are_not_flagged() {
    let sanctioned = "pub async fn store(ws: CurrentWorkspace, Valid(input): Valid<NewIssue>) -> laravel::Result<()> {
    let issue = ws.create::<Issue>(input).await?;
    let issues = ws
        .query::<Issue>()
        .with(ws.related(Issue::team))
        .with(
            ws.related(Issue::workflow_state),
        )
        .get()
        .await?;
    let teams = ws.query_with_trashed::<Team>().get().await?;
    Ok(())
}";
    assert_eq!(rules_hit(sanctioned), Vec::<(&str, String)>::new());
}

#[test]
fn unsanctioned_relationships_and_entry_points_are_flagged() {
    let leaky = "let issues = ws.query::<Issue>().with(Issue::team).get().await?;
let team = issue.team().first().await?;
let all = Issue
    ::query()
    .get()
    .await?;
let rows = laravel::db::table(\"issues\").get::<Row>().await?;";
    assert_eq!(
        rules_hit(leaky),
        vec![
            ("query-entry", "let all = Issue".to_owned()),
            (
                "raw-sql",
                "let rows = laravel::db::table(\"issues\").get::<Row>().await?;".to_owned()
            ),
            (
                "relation",
                "let issues = ws.query::<Issue>().with(Issue::team).get().await?;".to_owned()
            ),
            ("relation", "let team = issue.team().first().await?;".to_owned()),
        ]
    );
}

#[test]
fn an_allow_list_entry_exempts_one_construct_only() {
    let violations = [
        violation("src/a.rs", "builder-create", "configure().create()"),
        violation("src/a.rs", "builder-create", "states.create().name(x)"),
    ];
    let entries = [AllowEntry {
        path: "src/a.rs".into(),
        rule: "builder-create".into(),
        substring: "configure().create()".into(),
    }];

    let (unexplained, stale) = judge(&violations, &entries, SCAN_RULES);

    assert_eq!(unexplained.len(), 1);
    assert!(unexplained[0].contains("states.create()"));
    assert!(stale.is_empty());

    let stale_entry = [AllowEntry {
        path: "src/a.rs".into(),
        rule: "builder-create".into(),
        substring: "gone()".into(),
    }];
    let (_, stale) = judge(&violations, &stale_entry, SCAN_RULES);
    assert_eq!(stale.len(), 1);
}

/// The rules a synthetic handler file trips, as `(rule, flagged line)`, sorted.
fn rules_hit(source: &str) -> Vec<(&'static str, String)> {
    let sources = sources(root());
    let owned = owned_models(&sources);
    let relations = relations_to(&owned, &sources);
    let mut hits = scan("src/http/handlers/synthetic.rs", source, &owned, &relations)
        .into_iter()
        .map(|v| (v.rule, v.text))
        .collect::<Vec<_>>();
    hits.sort();
    hits.dedup();
    hits
}

fn violation(path: &str, rule: &'static str, text: &str) -> Violation {
    Violation {
        path: path.into(),
        line: 1,
        rule,
        subject: "*".into(),
        text: text.into(),
    }
}

// ---------------------------------------------------------------------------------------------
// Discovery.

/// `Type -> table` for every `impl WorkspaceOwned for Type`, path-qualified or generic.
fn owned_models(sources: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let owned = re(r"\bimpl\s*(?:<[^>{]*>)?\s*(?:[\w:]+::)?WorkspaceOwned\s+for\s+(?:[\w:]+::)?(\w+)");
    let models = models(sources);
    sources
        .values()
        .flat_map(|source| {
            owned
                .captures_iter(&strip(source, false))
                .map(|c| c[1].to_owned())
                .collect::<Vec<_>>()
        })
        .map(|model| {
            let table = models
                .iter()
                .find(|(name, _, _)| *name == model)
                .map_or_else(|| default_table(&model), |(_, table, _)| table.clone());
            (model, table)
        })
        .collect()
}

/// `(struct, table, path)` for every `#[model]` struct.
fn models(sources: &BTreeMap<String, String>) -> Vec<(String, String, String)> {
    let model = re(r#"#\[(?:laravel::)?(?:model::)?model\b(\([^\]]*\))?\]\s*(?:#\[[^\]]*\]\s*)*pub\s+struct\s+(\w+)"#);
    let table = re(r#"\btable\s*=\s*"(\w+)""#);
    let mut found = Vec::new();
    for (path, source) in sources {
        for c in model.captures_iter(&strip(source, true)) {
            let name = c[2].to_owned();
            let declared = c
                .get(1)
                .and_then(|args| table.captures(args.as_str()))
                .map(|t| t[1].to_owned());
            found.push((
                name.clone(),
                declared.unwrap_or_else(|| default_table(&name)),
                path.clone(),
            ));
        }
    }
    found
}

/// The framework's convention: the struct name in snake case, made plural.
fn default_table(model: &str) -> String {
    let mut snake = String::new();
    for (i, c) in model.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            snake.push('_');
        }
        snake.push(c.to_ascii_lowercase());
    }
    match snake.strip_suffix('y') {
        Some(stem) => format!("{stem}ies"),
        None => format!("{snake}s"),
    }
}

/// `(Owner, relation, Target)` for every relationship field whose target is workspace-owned.
fn relations_to(owned: &BTreeMap<String, String>, sources: &BTreeMap<String, String>) -> Vec<(String, String, String)> {
    let structs = re(r"pub\s+struct\s+(\w+)");
    let relation = re(
        r"#\[(?:belongs_to|has_many|has_one|belongs_to_many|has_many_through|has_one_through|morph_many|morph_one|morph_to_many|morphed_by_many)\b[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*pub\s+(\w+)\s*:\s*\w+<\s*(?:Option<\s*)?(?:[\w:]+::)?(\w+)",
    );
    let mut found = Vec::new();
    for source in sources.values() {
        let source = strip(source, false);
        for c in relation.captures_iter(&source).filter(|c| owned.contains_key(&c[2])) {
            let before = &source[..c.get(0).unwrap().start()];
            let owner = structs
                .captures_iter(before)
                .last()
                .map(|s| s[1].to_owned())
                .unwrap_or_default();
            found.push((owner, c[1].to_owned(), c[2].to_owned()));
        }
    }
    found
}

// ---------------------------------------------------------------------------------------------
// The scan.

struct Rule {
    id: &'static str,
    subject: String,
    pattern: Regex,
    /// Matched against the source with string literals kept (SQL, column names in strings).
    on_strings: bool,
    /// A match directly inside `<this>(` is the sanctioned form, such as `ws.related(Issue::team)`.
    sanctioned_inside: Option<&'static str>,
    /// Factory definitions in model files build their parents with `Parent::factory()` and
    /// `create!`; they only run through `Type::factory()`, which this scan rejects in `src/`.
    skip_in_factories: bool,
}

fn scan(
    path: &str,
    source: &str,
    owned: &BTreeMap<String, String>,
    relations: &[(String, String, String)],
) -> Vec<Violation> {
    let is_models_file = path.ends_with("/models.rs") || path.starts_with("src/models/");
    let is_binding_layer = path.starts_with("src/http/") || path.starts_with("src/routes/");
    let code = strip(source, false);
    let with_strings = strip(source, true);
    let factories = if is_models_file {
        factory_blocks(&code)
    } else {
        Vec::new()
    };

    let mut rules = Vec::new();
    let mut rule = |id, subject: &str, pattern: &str, on_strings, sanctioned_inside, skip_in_factories| {
        rules.push(Rule {
            id,
            subject: subject.to_owned(),
            pattern: re(pattern),
            on_strings,
            sanctioned_inside,
            skip_in_factories,
        });
    };

    for (model, table) in owned {
        let t = regex::escape(model);
        let table = regex::escape(table);
        rule(
            "query-entry",
            model,
            &format!(r"\b{t}\s*::\s*(?:{ENTRY_POINTS})\s*(?:::<[^>]*>)?\s*\("),
            false,
            None,
            true,
        );
        rule(
            "create-literal",
            model,
            &format!(r"\b(?:create|row)!\s*\(\s*\[?\s*{t}\b"),
            false,
            None,
            true,
        );
        rule(
            "alias",
            model,
            &format!(r"\b{t}\s+as\s+\w+|\btype\s+\w+\s*=\s*(?:[\w:]+::)?{t}\b"),
            false,
            None,
            false,
        );
        rule(
            "raw-sql",
            model,
            &format!(r#"(?i)\b(?:from|join|into|update|table)\s+[`"]?{table}[`"]?(?:\s|$|[,;)])|"{table}""#),
            true,
            None,
            false,
        );
        if is_binding_layer {
            rule(
                "binding",
                model,
                &format!(r"\b\w+\s*:\s*(?:mut\s+)?(?:Option<\s*)?(?:[\w:]+::)?{t}\s*>?\s*[,)|]"),
                false,
                None,
                false,
            );
        }
        if impls(&code, model) {
            rule(
                "self-entry",
                model,
                &format!(r"\bSelf\s*::\s*(?:{ENTRY_POINTS})\s*\("),
                false,
                None,
                false,
            );
        }
    }
    for (owner, relation, target) in relations {
        let (r, o) = (regex::escape(relation), regex::escape(owner));
        rule("relation", target, &format!(r"\.\s*{r}\s*\("), false, None, false);
        rule(
            "relation",
            target,
            &format!(r"\b{o}\s*::\s*{r}\b"),
            false,
            Some("related"),
            false,
        );
    }
    rule(
        "plumbing",
        "*",
        r"\b__(?:query|find|destroy|delete|insert|upsert|update_values|update_or_create|first_or_create|fresh|refresh|load|into_create|create_many)\b|\bCreateBuilder\b",
        false,
        None,
        false,
    );
    rule(
        "builder-create",
        "*",
        r"\.\s*create\s*\(\s*\)|\.\s*create_many\s*\(",
        false,
        None,
        false,
    );
    if !is_models_file {
        rule(
            "workspace-id-write",
            "workspace_id",
            r#"\bworkspace_id\s*:|\.\s*workspace_id\s*\(|"workspace_id""#,
            true,
            None,
            false,
        );
    }

    let mut violations = Vec::new();
    for rule in &rules {
        let text = if rule.on_strings { &with_strings } else { &code };
        for found in rule.pattern.find_iter(text) {
            let start = found.start();
            if rule.skip_in_factories && factories.iter().any(|block| block.contains(&start)) {
                continue;
            }
            if let Some(callee) = rule.sanctioned_inside
                && is_inside_call(&code[..start], callee)
            {
                continue;
            }
            let line = code[..start].matches('\n').count();
            violations.push(Violation {
                path: path.to_owned(),
                line: line + 1,
                rule: rule.id,
                subject: rule.subject.clone(),
                text: source.lines().nth(line).unwrap_or_default().trim().to_owned(),
            });
        }
    }
    violations.sort();
    violations.dedup();
    violations
}

/// Whether the code before a match ends with `callee(`, ignoring whitespace.
fn is_inside_call(before: &str, callee: &str) -> bool {
    let before = before.trim_end();
    before.strip_suffix('(').is_some_and(|rest| {
        let rest = rest.trim_end();
        rest.ends_with(callee)
            && !rest[..rest.len() - callee.len()].ends_with(|c: char| c.is_alphanumeric() || c == '_')
    })
}

fn impls(code: &str, model: &str) -> bool {
    re(&format!(
        r"\bimpl\s*(?:<[^>{{]*>)?\s+(?:[\w:<>, ]+\s+for\s+)?(?:[\w:]+::)?{}\s*\{{",
        regex::escape(model)
    ))
    .is_match(code)
}

/// The byte ranges of `impl XFactory { .. }` blocks.
fn factory_blocks(code: &str) -> Vec<Range<usize>> {
    re(r"\bimpl\s+\w+Factory\b[^{]*\{")
        .find_iter(code)
        .map(|found| found.start()..closing_brace(code, found.end() - 1))
        .collect()
}

fn closing_brace(code: &str, open: usize) -> usize {
    let mut depth = 0;
    for (i, byte) in code.bytes().enumerate().skip(open) {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// The source with comments blanked out, and string and char literals too unless `keep_strings`.
/// Every blanked byte becomes a space and newlines stay, so offsets and line numbers still match.
fn strip(source: &str, keep_strings: bool) -> String {
    let bytes = source.as_bytes();
    let mut out = bytes.to_vec();
    let blank = |out: &mut Vec<u8>, range: Range<usize>| {
        for byte in &mut out[range] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    };
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        if rest.starts_with(b"//") {
            let end = rest.iter().position(|&b| b == b'\n').map_or(bytes.len(), |p| i + p);
            blank(&mut out, i..end);
            i = end;
        } else if rest.starts_with(b"/*") {
            let mut depth = 0;
            let mut j = i;
            while j < bytes.len() {
                if bytes[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if bytes[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            blank(&mut out, i..j);
            i = j;
        } else if let Some((open, hashes)) = raw_string_start(rest) {
            let close = format!("\"{}", "#".repeat(hashes));
            let body = i + open;
            let end = source[body..]
                .find(&close)
                .map_or(bytes.len(), |p| body + p + close.len());
            if !keep_strings {
                blank(&mut out, body..end - close.len());
            }
            i = end;
        } else if bytes[i] == b'"' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'"' {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            if !keep_strings {
                blank(&mut out, i + 1..j.min(bytes.len()));
            }
            i = j + 1;
        } else if bytes[i] == b'\'' {
            // A char literal is `'x'`, `'\n'` or `'\u{..}'`; anything else is a lifetime...
            let end = if rest.get(1) == Some(&b'\\') {
                rest.iter().skip(2).position(|&b| b == b'\'').map(|p| i + 2 + p + 1)
            } else {
                let width = source[i + 1..].chars().next().map_or(1, char::len_utf8);
                (rest.get(1 + width) == Some(&b'\'')).then_some(i + 2 + width)
            };
            match end {
                Some(end) => {
                    if !keep_strings {
                        blank(&mut out, i + 1..end - 1);
                    }
                    i = end;
                }
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    String::from_utf8(out).expect("blanking whole bytes keeps UTF-8 valid")
}

/// `(offset of the body, number of #)` when `rest` starts a raw string such as `r#"`, `br"`.
fn raw_string_start(rest: &[u8]) -> Option<(usize, usize)> {
    let after_prefix = if rest.starts_with(b"br") {
        2
    } else if rest.starts_with(b"r") {
        1
    } else {
        return None;
    };
    let hashes = rest[after_prefix..].iter().take_while(|&&b| b == b'#').count();
    (rest.get(after_prefix + hashes) == Some(&b'"')).then_some((after_prefix + hashes + 1, hashes))
}

// ---------------------------------------------------------------------------------------------
// The schema checks.

/// Models whose table belongs to a workspace (a `workspace_id` column, or a foreign key to an
/// owned model's table) but that do not implement `WorkspaceOwned`.
fn unowned_models(sources: &BTreeMap<String, String>, schema: &serde_json::Value) -> Vec<Violation> {
    let owned = owned_models(sources);
    let owned_tables = owned.values().cloned().collect::<BTreeSet<_>>();
    let mut violations = Vec::new();
    for (name, table, path) in models(sources) {
        if owned.contains_key(&name) {
            continue;
        }
        let Some(table_schema) = schema.get(&table) else {
            continue;
        };
        let has_workspace_id = table_schema["columns"]
            .as_array()
            .unwrap()
            .iter()
            .any(|column| column["name"] == "workspace_id");
        let points_at_owned = table_schema["foreign_keys"]
            .as_array()
            .unwrap()
            .iter()
            .any(|fk| owned_tables.contains(fk["references_table"].as_str().unwrap()));
        if has_workspace_id || points_at_owned {
            violations.push(Violation {
                path,
                line: 0,
                rule: "unowned-model",
                subject: name.clone(),
                text: format!("pub struct {name}"),
            });
        }
    }
    violations.sort();
    violations
}

/// `"Model: table.column -> parent_table"` for each foreign key of an owned model's table that
/// points at a workspace-owned table and is not declared, or is declared with the wrong parent.
fn undeclared_parents(sources: &BTreeMap<String, String>, schema: &serde_json::Value) -> Vec<String> {
    let owned = owned_models(sources);
    let owned_tables = schema
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, table)| {
            table["columns"]
                .as_array()
                .unwrap()
                .iter()
                .any(|column| column["name"] == "workspace_id")
        })
        .map(|(name, _)| name.clone())
        .chain(owned.values().cloned())
        .collect::<BTreeSet<_>>();
    let parent = re(r"Reference::parent::<\s*(\w+)\s*,\s*_\s*>\(\s*(\w+)::(\w+)\s*\)");

    let mut missing = Vec::new();
    for (model, table) in &owned {
        let block = impl_block(sources, model);
        let declared = parent
            .captures_iter(&block)
            .filter(|c| &c[2] == model || &c[2] == "Self")
            .map(|c| (c[3].to_owned(), owned.get(&c[1]).cloned().unwrap_or_default()))
            .collect::<BTreeSet<_>>();
        for foreign_key in schema[table.as_str()]["foreign_keys"].as_array().unwrap() {
            let column = foreign_key["columns"][0].as_str().unwrap();
            let target = foreign_key["references_table"].as_str().unwrap();
            if column == "workspace_id" || !owned_tables.contains(target) {
                continue;
            }
            if !declared.contains(&(column.to_owned(), target.to_owned())) {
                missing.push(format!("{model}: {table}.{column} -> {target}"));
            }
        }
    }
    missing
}

/// The comment-free text of `impl WorkspaceOwned for Model { .. }`.
fn impl_block(sources: &BTreeMap<String, String>, model: &str) -> String {
    let start = re(&format!(
        r"\bimpl\s*(?:<[^>{{]*>)?\s*(?:[\w:]+::)?WorkspaceOwned\s+for\s+(?:[\w:]+::)?{model}\b[^{{]*\{{"
    ));
    sources
        .values()
        .find_map(|source| {
            let code = strip(source, false);
            let found = start.find(&code)?;
            Some(code[found.start()..closing_brace(&code, found.end() - 1)].to_owned())
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// The allow-list.

fn assert_allowed(violations: &[Violation], rules: &[&str]) {
    let entries = allowlist(&root().join(ALLOWLIST));
    let (unexplained, stale) = judge(violations, &entries, rules);

    assert!(
        unexplained.is_empty(),
        "workspace-owned data reached outside CurrentWorkspace (use `CurrentWorkspace::query`/`create`/`related`, \
         or justify the construct in {ALLOWLIST} as `path :: rule :: substring :: reason`):\n{}",
        unexplained.join("\n")
    );
    assert!(
        stale.is_empty(),
        "allow-list entries that match nothing any more:\n{}",
        stale.join("\n")
    );
}

/// `(violations no entry explains, entries of these rules that explain nothing)`.
fn judge(violations: &[Violation], entries: &[AllowEntry], rules: &[&str]) -> (Vec<String>, Vec<String>) {
    let explains = |entry: &AllowEntry, v: &Violation| {
        entry.path == v.path && entry.rule == v.rule && v.text.contains(&entry.substring)
    };
    let unexplained = violations
        .iter()
        .filter(|v| !entries.iter().any(|entry| explains(entry, v)))
        .map(|v| format!("{}:{} :: {} :: {} :: {}", v.path, v.line, v.rule, v.subject, v.text))
        .collect();
    let stale = entries
        .iter()
        .filter(|entry| rules.contains(&entry.rule.as_str()))
        .filter(|entry| !violations.iter().any(|v| explains(entry, v)))
        .map(|entry| format!("{} :: {} :: {}", entry.path, entry.rule, entry.substring))
        .collect();
    (unexplained, stale)
}

fn allowlist(path: &Path) -> Vec<AllowEntry> {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let parts = line.split(" :: ").map(str::trim).collect::<Vec<_>>();
            assert!(
                parts.len() == 4 && parts.iter().all(|part| !part.is_empty()),
                "allow-list lines are `path :: rule :: substring :: reason`, got {line:?}"
            );
            assert!(
                SCAN_RULES.contains(&parts[1]) || parts[1] == "unowned-model",
                "unknown rule {:?} in {line:?}",
                parts[1]
            );
            AllowEntry {
                path: parts[0].to_owned(),
                rule: parts[1].to_owned(),
                substring: parts[2].to_owned(),
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn sources(root: &Path) -> BTreeMap<String, String> {
    rust_files(&root.join("src"))
        .into_iter()
        .map(|path| {
            let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            (relative, fs::read_to_string(&path).unwrap())
        })
        .collect()
}

fn schema(root: &Path) -> serde_json::Value {
    let path = root.join("tests/fixtures/php/schema.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|error| panic!("bad pattern {pattern}: {error}"))
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}
