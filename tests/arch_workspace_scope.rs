//! Every query on a workspace-owned model goes through `CurrentWorkspace` (`src/core/workspace.rs`).
//!
//! The owned models are discovered from their `impl WorkspaceOwned for X` blocks, never listed by
//! hand. Exceptions live in `tests/arch/unscoped-allowlist.txt` as `path :: Type :: reason`; an
//! entry that no longer matches anything fails the test too.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

const DOOR: &str = "src/core/workspace.rs";
const ALLOWLIST: &str = "tests/arch/unscoped-allowlist.txt";

/// Every associated function `#[model]` and `#[factory]` generate that reads or writes rows.
const ENTRY_POINTS: &str = "query|all|find|find_or_fail|find_many|first_where|create|destroy|insert|upsert|\
                            first_or_create|update_or_create|factory|__row";

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Violation {
    path: String,
    line: usize,
    subject: String,
    rule: &'static str,
    text: String,
}

#[test]
fn no_unscoped_queries_on_workspace_owned_models() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources = rust_files(&root.join("src"))
        .into_iter()
        .map(|path| {
            let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            (relative, fs::read_to_string(&path).unwrap())
        })
        .collect::<BTreeMap<_, _>>();

    let owned = owned_models(&sources);
    assert!(
        owned.contains_key("Issue") && owned.contains_key("ProjectMilestone"),
        "the discovery found the WorkspaceOwned impls: {owned:?}"
    );
    let relations = relations_to(&owned, &sources);

    let violations = sources
        .iter()
        .filter(|(path, _)| path.as_str() != DOOR)
        .flat_map(|(path, source)| scan(path, source, &owned, &relations))
        .collect::<Vec<_>>();

    let allowlist = allowlist(&root.join(ALLOWLIST));
    let unexplained = violations
        .iter()
        .filter(|v| !allowlist.contains(&(v.path.clone(), v.subject.clone())))
        .map(|v| format!("{}:{} :: {} :: {} :: {}", v.path, v.line, v.subject, v.rule, v.text))
        .collect::<Vec<_>>();
    let stale = allowlist
        .iter()
        .filter(|(path, subject)| !violations.iter().any(|v| &v.path == path && &v.subject == subject))
        .map(|(path, subject)| format!("{path} :: {subject}"))
        .collect::<Vec<_>>();

    assert!(
        unexplained.is_empty(),
        "workspace-owned data reached outside CurrentWorkspace (use `CurrentWorkspace::query`/`create`, \
         or justify the line in {ALLOWLIST}):\n{}",
        unexplained.join("\n")
    );
    assert!(
        stale.is_empty(),
        "allow-list entries that match nothing any more:\n{}",
        stale.join("\n")
    );
}

/// `Type -> table` for every `impl WorkspaceOwned for Type`.
fn owned_models(sources: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let owned = Regex::new(r"impl\s+WorkspaceOwned\s+for\s+(\w+)").unwrap();
    sources
        .values()
        .flat_map(|source| owned.captures_iter(source).map(|c| c[1].to_owned()).collect::<Vec<_>>())
        .map(|model| {
            let table = declared_table(&model, sources).unwrap_or_else(|| default_table(&model));
            (model, table)
        })
        .collect()
}

fn declared_table(model: &str, sources: &BTreeMap<String, String>) -> Option<String> {
    let declared = Regex::new(&format!(
        r#"#\[model\([^\]]*table\s*=\s*"(\w+)"[^\]]*\)\]\s*(?:#\[[^\]]*\]\s*)*pub\s+struct\s+{model}\b"#
    ))
    .unwrap();
    sources
        .values()
        .find_map(|source| declared.captures(source).map(|c| c[1].to_owned()))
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
    let structs = Regex::new(r"pub\s+struct\s+(\w+)").unwrap();
    let relation = Regex::new(
        r"#\[(?:belongs_to|has_many|has_one|belongs_to_many|has_many_through|has_one_through|morph_many|morph_one|morph_to_many|morphed_by_many)\b[^\]]*\]\s*pub\s+(\w+)\s*:\s*\w+<\s*(\w+)",
    )
    .unwrap();
    let mut found = Vec::new();
    for source in sources.values() {
        for c in relation.captures_iter(source).filter(|c| owned.contains_key(&c[2])) {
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

fn scan(
    path: &str,
    source: &str,
    owned: &BTreeMap<String, String>,
    relations: &[(String, String, String)],
) -> Vec<Violation> {
    let is_models_file = path.ends_with("/models.rs") || path.starts_with("src/models/");
    let is_binding_layer = path.starts_with("src/http/") || path.starts_with("src/routes/");
    let factory_block = Regex::new(r"^\s*impl\s+\w+Factory\b").unwrap();
    let mut rules: Vec<(String, &'static str, Regex)> = Vec::new();

    for (model, table) in owned {
        let t = regex::escape(model);
        let table = regex::escape(table);
        rules.push((
            model.clone(),
            "query entry point",
            re(&format!(r"\b{t}\s*::\s*(?:{ENTRY_POINTS})\s*(?:::<[^>]*>)?\s*\(")),
        ));
        rules.push((
            model.clone(),
            "create!/row! literal",
            re(&format!(r"\b(?:create|row)!\s*\(\s*\[?\s*{t}\b")),
        ));
        rules.push((
            model.clone(),
            "generic query of the type",
            re(&format!(r"::<\s*{t}\s*>")),
        ));
        rules.push((
            model.clone(),
            "renamed or aliased type",
            re(&format!(r"\b{t}\s+as\s+\w+|\btype\s+\w+\s*=\s*{t}\b")),
        ));
        rules.push((
            model.clone(),
            "raw SQL on the table",
            re(&format!(
                r#"(?i)\b(?:from|join|into|update|table)\s+[`"]?{table}[`"]?(?:\s|$|[,;)])|"{table}""#
            )),
        ));
        if is_binding_layer {
            rules.push((
                model.clone(),
                "route model binding",
                re(&format!(r"\b\w+\s*:\s*(?:Option<\s*)?(?:[\w:]+::)?{t}\s*>?\s*[,)|]")),
            ));
        }
        if source_impls(source, model) {
            rules.push((
                model.clone(),
                "query entry point through Self",
                re(&format!(r"\bSelf\s*::\s*(?:{ENTRY_POINTS})\s*\(")),
            ));
        }
    }
    for (owner, relation, target) in relations {
        let r = regex::escape(relation);
        let o = regex::escape(owner);
        rules.push((
            target.clone(),
            "relation to an owned model",
            re(&format!(r"\.{r}\s*\(|\b{o}\s*::\s*{r}\b")),
        ));
    }
    rules.push((
        "*".into(),
        "framework query plumbing",
        re(r"\b__query\b|\bCreateBuilder\b|\b__into_create\b"),
    ));
    if !is_models_file {
        rules.push((
            "workspace_id".into(),
            "writes workspace_id",
            re(r#"\bworkspace_id\s*:|\.workspace_id\s*\(|"workspace_id""#),
        ));
    }

    let mut violations = Vec::new();
    let mut factory_depth: Option<i32> = None;
    for (index, line) in source.lines().enumerate() {
        let code = line.trim_start();
        if factory_depth.is_none() && factory_block.is_match(line) {
            factory_depth = Some(0);
        }
        let in_factory = factory_depth.is_some();
        if let Some(depth) = factory_depth.as_mut() {
            *depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            if *depth <= 0 && line.contains('}') {
                factory_depth = None;
            }
        }
        if code.starts_with("//") {
            continue;
        }
        for (subject, rule, pattern) in &rules {
            // A factory definition only runs through `Type::factory()`, which this test rejects in `src/`...
            if in_factory && is_models_file && matches!(*rule, "query entry point" | "create!/row! literal") {
                continue;
            }
            let seen = violations
                .iter()
                .any(|v: &Violation| v.line == index + 1 && &v.subject == subject && v.rule == *rule);
            if !seen && pattern.is_match(line) {
                violations.push(Violation {
                    path: path.to_owned(),
                    line: index + 1,
                    subject: subject.clone(),
                    rule,
                    text: code.to_owned(),
                });
            }
        }
    }
    violations
}

fn source_impls(source: &str, model: &str) -> bool {
    re(&format!(
        r"\bimpl(?:<[^>]*>)?\s+(?:[\w:<>, ]+\s+for\s+)?{}\s*\{{",
        regex::escape(model)
    ))
    .is_match(source)
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|error| panic!("bad pattern {pattern}: {error}"))
}

fn allowlist(path: &Path) -> BTreeSet<(String, String)> {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let parts = line.split(" :: ").map(str::trim).collect::<Vec<_>>();
            assert!(
                parts.len() == 3 && parts.iter().all(|part| !part.is_empty()),
                "allow-list lines are `path :: Type :: reason`, got {line:?}"
            );
            (parts[0].to_owned(), parts[1].to_owned())
        })
        .collect()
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
