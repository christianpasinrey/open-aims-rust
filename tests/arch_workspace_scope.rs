//! Every query on a workspace-owned model goes through `CurrentWorkspace` (`src/core/workspace.rs`).
//!
//! Each file under `src/` is parsed with `syn` (a file that does not parse fails the test) and walked
//! with a visitor; the bodies of macro invocations, which `syn` keeps as token streams, are walked
//! token by token with the same rules. Comments are not tokens and string literals are literals, so
//! neither can hide nor fake a violation.
//!
//! The owned models are discovered from their `impl WorkspaceOwned for X` blocks and confronted with
//! the compiler by `every_model_is_classified_and_named_like_the_compiler_names_it`.
//!
//! Exceptions live in `tests/arch/unscoped-allowlist.txt`, one construct per line:
//! `path :: rule :: substring of the flagged line :: reason`. Each entry must match exactly one
//! violation.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use app::core::workspace::WorkspaceOwned;
use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::workspaces::models::{Workspace, WorkspaceMember};
use laravel::model::Model;
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

const DOOR: &str = "src/core/workspace.rs";
const ALLOWLIST: &str = "tests/arch/unscoped-allowlist.txt";

/// Every associated function `#[model]` and `#[factory]` generate that reads or writes rows.
const ENTRY_POINTS: &[&str] = &[
    "query",
    "all",
    "find",
    "find_or_fail",
    "find_many",
    "first_where",
    "create",
    "destroy",
    "insert",
    "upsert",
    "first_or_create",
    "update_or_create",
    "factory",
    "__row",
];

/// The framework's `#[doc(hidden)]` query plumbing, which only the door may use.
const PLUMBING: &[&str] = &[
    "__query",
    "__find",
    "__destroy",
    "__delete",
    "__insert",
    "__upsert",
    "__update_values",
    "__update_or_create",
    "__first_or_create",
    "__fresh",
    "__refresh",
    "__load",
    "__into_create",
    "__create_many",
    "CreateBuilder",
];

const RELATION_KINDS: &[&str] = &[
    "belongs_to",
    "has_many",
    "has_one",
    "belongs_to_many",
    "has_many_through",
    "has_one_through",
    "morph_many",
    "morph_one",
    "morph_to_many",
    "morphed_by_many",
];

/// The rules of `scan`.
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

/// The rules of `unowned_models`.
const MODEL_RULES: &[&str] = &["unowned-model", "unknown-table"];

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
    let world = World::new(&sources, &schema(root));

    let violations = sources
        .iter()
        .filter(|(path, _)| path.as_str() != DOOR)
        .flat_map(|(path, source)| scan(path, source, &world))
        .collect::<Vec<_>>();

    assert_allowed(&violations, SCAN_RULES);
}

#[test]
fn every_workspace_table_model_is_workspace_owned() {
    let root = root();
    let violations = unowned_models(&sources(root), &schema(root));

    assert_allowed(&violations, MODEL_RULES);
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

/// Every `#[model]` struct is classified here, owned or not, and the table this test computes for
/// it is the table the compiler's `#[model]` gave it. A new model fails the test until it is added
/// to one of the two lists.
#[test]
fn every_model_is_classified_and_named_like_the_compiler_names_it() {
    fn owned<M: WorkspaceOwned>() -> (String, String) {
        (M::META.name.to_owned(), M::META.table.to_owned())
    }
    fn unowned<M: Model>(_reason: &str) -> (String, String) {
        (M::META.name.to_owned(), M::META.table.to_owned())
    }
    let owned_list = BTreeMap::from([
        owned::<WorkspaceMember>(),
        owned::<Team>(),
        owned::<WorkflowState>(),
        owned::<Issue>(),
        owned::<Project>(),
        owned::<ProjectMilestone>(),
    ]);
    let unowned_list = BTreeMap::from([
        unowned::<User>("an account, which belongs to workspaces through workspace_members"),
        unowned::<Workspace>("the workspace itself"),
    ]);
    let sources = sources(root());

    assert_eq!(owned_models(&sources), owned_list, "the WorkspaceOwned impls");
    let discovered = models(&sources)
        .into_iter()
        .map(|model| (model.name, model.table))
        .collect::<BTreeMap<_, _>>();
    let mut classified = owned_list.clone();
    for (name, table) in &unowned_list {
        assert!(
            classified.insert(name.clone(), table.clone()).is_none(),
            "{name} is in both lists"
        );
    }
    assert_eq!(discovered, classified, "discovered #[model] structs and their tables");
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
        .map(|v| (v.path, v.rule, v.subject))
        .collect::<Vec<_>>();

    let path = "src/modules/initiatives/models.rs".to_owned();
    assert_eq!(
        flagged,
        vec![
            (path.clone(), "unowned-model", "Initiative".to_owned()),
            (path, "unowned-model", "IssueComment".to_owned()),
        ]
    );
}

#[test]
fn models_with_unusual_plurals_or_no_pub_are_still_checked() {
    let root = root();
    let mut sources = sources(root);
    sources.insert(
        "src/modules/telegram/models.rs".into(),
        "#[model]\npub struct TelegramBatch {\n    pub id: u64,\n    pub workspace_id: u64,\n}\n\n\
         #[model(table = \"graphs\")]\nstruct HiddenGraph {\n    id: u64,\n}\n\n\
         #[laravel::model::model]\nstruct Ghost {\n    id: u64,\n}\n"
            .into(),
    );

    let mut flagged = unowned_models(&sources, &schema(root))
        .into_iter()
        .map(|v| (v.rule, v.subject))
        .collect::<Vec<_>>();
    flagged.sort();

    assert_eq!(
        flagged,
        vec![
            ("unknown-table", "Ghost".to_owned()),
            ("unowned-model", "HiddenGraph".to_owned()),
            ("unowned-model", "TelegramBatch".to_owned()),
        ]
    );
}

#[test]
fn tables_are_named_like_the_framework_names_them() {
    for (model, table) in [
        ("TelegramBatch", "telegram_batches"),
        ("Person", "people"),
        ("Category", "categories"),
        ("WorkflowState", "workflow_states"),
        ("ProjectMilestone", "project_milestones"),
        ("Issue", "issues"),
    ] {
        assert_eq!(framework_table(model), table, "{model}");
    }
}

#[test]
fn a_source_that_does_not_parse_fails_instead_of_being_skipped() {
    let result = std::panic::catch_unwind(|| parse("src/broken.rs", "fn broken( {"));

    assert!(result.is_err());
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
    assert_quiet(quiet);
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
    assert_quiet(sanctioned);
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
fn create_macro_with_an_expression_target_is_flagged() {
    let source = "let state = create!(ws.query::<WorkflowState>() { team_id: b_team_id, name: \"x\" }).await?;";
    assert_flags(source, &[("create-literal", "let state = create!(ws.query")]);
    assert_flags(
        &format!(
            "let all = vec![{}];",
            source.trim_start_matches("let state = ").trim_end_matches(';')
        ),
        &[("create-literal", "let all = vec![create!(")],
    );
}

#[test]
fn create_macro_with_a_path_qualified_type_is_flagged() {
    let source = "let issue = laravel::model::create!(crate::modules::issues::models::Issue {
        workspace: &b_ws,
        team: &b_team,
    })
    .await?;";
    assert_flags(source, &[("create-literal", "let issue = laravel::model::create!(")]);
    assert_flags(
        "let rows = Issue::insert(row!([Issue { title: \"x\" }])).await?;",
        &[("create-literal", "row!(")],
    );
}

#[test]
fn ufcs_builder_create_is_flagged() {
    for (source, line) in [
        (
            "let s = Builder::create(&ws.query::<WorkflowState>()).name(\"x\").await?;",
            "let s = Builder::create(",
        ),
        (
            "let s = Builder::<Issue>::create(&q).await?;",
            "let s = Builder::<Issue>::create(&q)",
        ),
        (
            "let s = <Builder<_>>::create(&q).await?;",
            "let s = <Builder<_>>::create(&q)",
        ),
        (
            "let s = Builder::create_many(&q, drafts).await?;",
            "let s = Builder::create_many(",
        ),
        ("let f = Builder::create;", "let f = Builder::create;"),
        (
            "let s = json!({ \"id\": Builder::create(&q).await?.id });",
            "Builder::create(&q)",
        ),
        (
            "let s = json!({ \"id\": <Builder<_>>::create_many(&q, d).await? });",
            "create_many(&q, d)",
        ),
    ] {
        assert_flags(source, &[("builder-create", line)]);
    }
}

#[test]
fn builder_create_inside_a_macro_body_is_flagged() {
    assert_flags(
        "tracing::info!(\"{:?}\", ws.query::<Team>().create().name(\"x\").await);",
        &[("builder-create", "tracing::info!(")],
    );
    assert_flags("dbg!(q.create_many(drafts));", &[("builder-create", "dbg!(")]);
}

#[test]
fn handler_create_actions_and_the_door_create_are_not_flagged() {
    let source = "use crate::http::handlers::issues;
pub async fn create() -> &'static str { \"form\" }
pub fn routes(route: &mut Router) {
    route.get(\"/issues/create\", issues::create);
    route.get(\"/form\", create);
    route.get(\"/full\", crate::http::handlers::issues::create);
}
pub async fn store(ws: CurrentWorkspace, input: NewIssue) -> laravel::Result<()> {
    ws.create(input).await?;
    Ok(())
}";
    assert_quiet(source);
}

#[test]
fn a_tricky_char_literal_does_not_hide_what_follows() {
    let source = "let quote = matches!(c, '\\''|'\"');
let all = Issue::query().get().await?;";
    assert_flags(source, &[("query-entry", "let all = Issue::query()")]);
}

#[test]
fn only_the_related_method_call_is_sanctioned() {
    let source = "fn related<T>(relation: T) -> T { relation }
let issues = ws.query::<Issue>().with(related(Issue::team)).get().await?;";
    assert_flags(source, &[("relation", "with(related(Issue::team))")]);
}

#[test]
fn raw_sql_is_driven_by_the_schema() {
    assert_flags(
        "let rows = db::query!(\"SELECT * FROM telegram_batches WHERE id = {id}\").get().await?;",
        &[("raw-sql", "telegram_batches")],
    );
    assert_flags(
        "let rows = db::table(Issue::META.table).count().await?;",
        &[("raw-sql", "db::table(Issue::META.table)")],
    );
    assert_flags(
        "let rows = connection.table(name).count().await?;",
        &[("raw-sql", "connection.table(name)")],
    );
    assert_flags(
        "let sql = \"select issues.id from issues\";",
        &[("raw-sql", "select issues.id")],
    );
    assert_quiet(
        "let page = inertia::render(\"issues/Index\", props! { url => \"/issues\", list => \"projects-list\" });",
    );
}

#[test]
fn workspace_id_writes_are_flagged_in_code_and_macro_bodies() {
    assert_flags(
        "let fill = NewIssue { workspace_id: other, title };",
        &[("workspace-id-write", "workspace_id: other")],
    );
    assert_flags(
        "q.update_values(values! { workspace_id: other });",
        &[("workspace-id-write", "values!")],
    );
    assert_flags(
        "q.update_values(values! { \"workspace_id\": other });",
        &[("workspace-id-write", "values!")],
    );
    assert_flags(
        "let create = draft.workspace_id(other);",
        &[("workspace-id-write", "draft.workspace_id")],
    );
}

#[test]
fn an_allow_list_entry_exempts_exactly_one_construct() {
    let violations = [
        violation("src/a.rs", "builder-create", "configure().create()"),
        violation("src/a.rs", "builder-create", "states.create().name(x)"),
    ];
    let entry = |substring: &str| AllowEntry {
        path: "src/a.rs".into(),
        rule: "builder-create".into(),
        substring: substring.into(),
    };

    let (unexplained, stale) = judge(&violations, &[entry("configure().create()")], SCAN_RULES);
    assert_eq!(unexplained.len(), 1);
    assert!(unexplained[0].contains("states.create()"));
    assert!(stale.is_empty());

    let (_, stale) = judge(&violations, &[entry("gone()")], SCAN_RULES);
    assert_eq!(stale.len(), 1, "an entry that matches nothing fails");

    let (_, ambiguous) = judge(&violations, &[entry("create()")], SCAN_RULES);
    assert_eq!(ambiguous.len(), 1, "an entry that matches two constructs fails");
}

fn assert_flags(source: &str, expected: &[(&str, &str)]) {
    let hits = rules_hit(source);
    for (rule, substring) in expected {
        assert!(
            hits.iter().any(|(hit, text)| hit == rule && text.contains(substring)),
            "expected `{rule}` on a line containing {substring:?}; got {hits:?}\nin:\n{source}"
        );
    }
}

fn assert_quiet(source: &str) {
    assert_eq!(rules_hit(source), Vec::<(&str, String)>::new(), "in:\n{source}");
}

/// The rules a synthetic handler body trips, as `(rule, flagged line)`, sorted.
fn rules_hit(body: &str) -> Vec<(&'static str, String)> {
    let root = root();
    let world = World::new(&sources(root), &schema(root));
    let source = format!("fn synthetic() {{\n{body}\n}}\n");
    let mut hits = scan("src/http/handlers/synthetic.rs", &source, &world)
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
// What the scan needs to know about the whole crate.

struct World {
    /// Owned model name -> table.
    owned: BTreeMap<String, String>,
    /// `(Owner, relation)` for relationship fields whose target is owned, and each target.
    relations: BTreeMap<(String, String), String>,
    /// Tables with `workspace_id`, and every table with a foreign key into one, transitively.
    workspace_tables: BTreeSet<String>,
}

impl World {
    fn new(sources: &BTreeMap<String, String>, schema: &serde_json::Value) -> Self {
        let owned = owned_models(sources);
        let relations = relations_to(&owned, sources);
        Self {
            owned,
            relations,
            workspace_tables: workspace_tables(schema),
        }
    }

    fn relation_names(&self) -> BTreeSet<&str> {
        self.relations.keys().map(|(_, relation)| relation.as_str()).collect()
    }
}

struct ModelStruct {
    name: String,
    table: String,
    path: String,
    line: usize,
}

fn parse(path: &str, source: &str) -> syn::File {
    syn::parse_file(source).unwrap_or_else(|error| {
        panic!(
            "{path}:{}: syn cannot parse this file ({error}); the architecture test must see every file",
            error.span().start().line
        )
    })
}

/// `Type -> table` for every `impl [path::]WorkspaceOwned for [path::]Type[<..>]`.
fn owned_models(sources: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    struct Impls(Vec<String>);
    impl Visit<'_> for Impls {
        fn visit_item_impl(&mut self, item: &syn::ItemImpl) {
            if let Some((_, trait_path, _)) = &item.trait_
                && last_ident(trait_path).as_deref() == Some("WorkspaceOwned")
                && let syn::Type::Path(self_ty) = &*item.self_ty
                && let Some(name) = last_ident(&self_ty.path)
            {
                self.0.push(name);
            }
            visit::visit_item_impl(self, item);
        }
    }
    let models = models(sources);
    let mut impls = Impls(Vec::new());
    for (path, source) in sources {
        impls.visit_file(&parse(path, source));
    }
    impls
        .0
        .into_iter()
        .map(|name| {
            let table = models
                .iter()
                .find(|model| model.name == name)
                .map_or_else(|| framework_table(&name), |model| model.table.clone());
            (name, table)
        })
        .collect()
}

/// Every struct carrying `#[model]` (any path ending in `model`, any visibility), with its table.
fn models(sources: &BTreeMap<String, String>) -> Vec<ModelStruct> {
    struct Models<'a> {
        path: &'a str,
        found: Vec<ModelStruct>,
    }
    impl Visit<'_> for Models<'_> {
        fn visit_item_struct(&mut self, item: &syn::ItemStruct) {
            for attr in &item.attrs {
                if last_ident(attr.path()).as_deref() != Some("model") {
                    continue;
                }
                let name = item.ident.to_string();
                let declared = match &attr.meta {
                    syn::Meta::List(list) => declared_table(list.tokens.clone()),
                    _ => None,
                };
                self.found.push(ModelStruct {
                    table: declared.unwrap_or_else(|| framework_table(&name)),
                    name,
                    path: self.path.to_owned(),
                    line: item.ident.span().start().line,
                });
            }
            visit::visit_item_struct(self, item);
        }
    }
    let mut found = Vec::new();
    for (path, source) in sources {
        let mut models = Models {
            path,
            found: Vec::new(),
        };
        models.visit_file(&parse(path, source));
        found.extend(models.found);
    }
    found
}

/// `table = ".."` among `#[model(..)]`'s options.
fn declared_table(tokens: TokenStream) -> Option<String> {
    let tokens = tokens.into_iter().collect::<Vec<_>>();
    tokens.windows(3).find_map(|window| match window {
        [TokenTree::Ident(key), TokenTree::Punct(eq), TokenTree::Literal(value)]
            if key == "table" && eq.as_char() == '=' =>
        {
            string_literal(value)
        }
        _ => None,
    })
}

/// The table `#[model]` gives a struct: `laravel-rust-model-macros` 0.3.0's `snake_case` then
/// `plural`, which pluralizes the last word with `pluralizer` 0.6.
fn framework_table(name: &str) -> String {
    let mut snake = String::new();
    for (index, character) in name.chars().enumerate() {
        if character.is_uppercase() && index > 0 {
            snake.push('_');
        }
        snake.extend(character.to_lowercase());
    }
    let (stem, word) = snake
        .rsplit_once('_')
        .map_or(("", snake.as_str()), |(stem, word)| (stem, word));
    let word = pluralizer::pluralize(word, 2, false);
    if stem.is_empty() {
        word
    } else {
        format!("{stem}_{word}")
    }
}

/// `(Owner, relation) -> Target` for every relationship field (any visibility) whose target is owned.
fn relations_to(
    owned: &BTreeMap<String, String>,
    sources: &BTreeMap<String, String>,
) -> BTreeMap<(String, String), String> {
    struct Relations<'a> {
        owned: &'a BTreeMap<String, String>,
        found: BTreeMap<(String, String), String>,
    }
    impl Visit<'_> for Relations<'_> {
        fn visit_item_struct(&mut self, item: &syn::ItemStruct) {
            for field in &item.fields {
                let is_relation = field
                    .attrs
                    .iter()
                    .any(|attr| last_ident(attr.path()).is_some_and(|name| RELATION_KINDS.contains(&name.as_str())));
                if let (true, Some(ident), Some(target)) = (is_relation, &field.ident, innermost_type(&field.ty))
                    && self.owned.contains_key(&target)
                {
                    self.found.insert((item.ident.to_string(), ident.to_string()), target);
                }
            }
        }
    }
    let mut relations = Relations {
        owned,
        found: BTreeMap::new(),
    };
    for (path, source) in sources {
        relations.visit_file(&parse(path, source));
    }
    relations.found
}

/// `Team` for `BelongsTo<Team>`, `HasMany<Team>` or `BelongsTo<Option<Team>>`.
fn innermost_type(ty: &syn::Type) -> Option<String> {
    let syn::Type::Path(path) = ty else { return None };
    let last = path.path.segments.last()?;
    if let syn::PathArguments::AngleBracketed(args) = &last.arguments
        && let Some(syn::GenericArgument::Type(inner)) = args.args.first()
    {
        return innermost_type(inner);
    }
    Some(last.ident.to_string())
}

fn workspace_tables(schema: &serde_json::Value) -> BTreeSet<String> {
    let tables = schema.as_object().unwrap();
    let mut found = tables
        .iter()
        .filter(|(_, table)| has_column(table, "workspace_id"))
        .map(|(name, _)| name.clone())
        .collect::<BTreeSet<_>>();
    loop {
        let more = tables
            .iter()
            .filter(|(name, table)| !found.contains(*name) && references_any(table, &found))
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>();
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

fn has_column(table: &serde_json::Value, column: &str) -> bool {
    table["columns"].as_array().unwrap().iter().any(|c| c["name"] == column)
}

fn references_any(table: &serde_json::Value, targets: &BTreeSet<String>) -> bool {
    table["foreign_keys"]
        .as_array()
        .unwrap()
        .iter()
        .any(|fk| targets.contains(fk["references_table"].as_str().unwrap()))
}

// ---------------------------------------------------------------------------------------------
// The scan of one file.

struct Scanner<'a> {
    path: &'a str,
    lines: Vec<&'a str>,
    world: &'a World,
    is_models_file: bool,
    is_binding_layer: bool,
    /// Imported name -> full path, from every `use` in the file.
    imports: BTreeMap<String, Vec<String>>,
    /// Functions this file defines, by name.
    local_fns: BTreeSet<String>,
    /// The self types of the `impl` blocks being walked.
    impls: Vec<String>,
    /// Inside the `definition` of a factory in a model file, which may use `create!` and
    /// `Parent::factory()`: it only runs through `Type::factory()`, which is rejected in `src/`.
    in_factory_definition: usize,
    /// Inside the arguments of a `<receiver>.related(..)` call.
    in_related: usize,
    violations: Vec<Violation>,
}

fn scan(path: &str, source: &str, world: &World) -> Vec<Violation> {
    let file = parse(path, source);
    let mut collector = Collector::default();
    collector.visit_file(&file);
    let mut scanner = Scanner {
        path,
        lines: source.lines().collect(),
        world,
        is_models_file: path.ends_with("/models.rs") || path.starts_with("src/models/"),
        is_binding_layer: path.starts_with("src/http/") || path.starts_with("src/routes/"),
        imports: collector.imports,
        local_fns: collector.local_fns,
        impls: Vec::new(),
        in_factory_definition: 0,
        in_related: 0,
        violations: Vec::new(),
    };
    scanner.visit_file(&file);
    let mut violations = scanner.violations;
    violations.sort();
    violations.dedup();
    violations
}

/// The `use` imports and function names of a file.
#[derive(Default)]
struct Collector {
    imports: BTreeMap<String, Vec<String>>,
    local_fns: BTreeSet<String>,
}

impl Visit<'_> for Collector {
    fn visit_item_use(&mut self, item: &syn::ItemUse) {
        fn walk(tree: &syn::UseTree, prefix: &mut Vec<String>, imports: &mut BTreeMap<String, Vec<String>>) {
            match tree {
                syn::UseTree::Path(path) => {
                    prefix.push(path.ident.to_string());
                    walk(&path.tree, prefix, imports);
                    prefix.pop();
                }
                syn::UseTree::Name(name) => {
                    let mut full = prefix.clone();
                    full.push(name.ident.to_string());
                    imports.insert(name.ident.to_string(), full);
                }
                syn::UseTree::Rename(rename) => {
                    let mut full = prefix.clone();
                    full.push(rename.ident.to_string());
                    imports.insert(rename.rename.to_string(), full);
                }
                syn::UseTree::Group(group) => group.items.iter().for_each(|tree| walk(tree, prefix, imports)),
                syn::UseTree::Glob(_) => {}
            }
        }
        walk(&item.tree, &mut Vec::new(), &mut self.imports);
    }

    fn visit_item_fn(&mut self, item: &syn::ItemFn) {
        self.local_fns.insert(item.sig.ident.to_string());
        visit::visit_item_fn(self, item);
    }
}

impl Scanner<'_> {
    fn flag(&mut self, line: usize, rule: &'static str, subject: &str) {
        self.violations.push(Violation {
            path: self.path.to_owned(),
            line,
            rule,
            subject: subject.to_owned(),
            text: self
                .lines
                .get(line.saturating_sub(1))
                .map_or("", |text| text.trim())
                .to_owned(),
        });
    }

    fn is_owned(&self, name: &str) -> bool {
        self.world.owned.contains_key(name)
    }

    fn may_create_here(&self) -> bool {
        self.is_models_file && self.in_factory_definition > 0
    }

    /// A path ending in `create`/`create_many` is a CRUD handler of this crate (route registration)
    /// when it is rooted at `crate`/`self`/`super`, directly or through a `use`, or is a function
    /// this file defines. Anything else, such as `Builder::create`, is the framework's create.
    fn is_crate_function(&self, segments: &[String]) -> bool {
        let Some(root) = segments.first() else { return false };
        if segments.len() == 1 {
            return self.local_fns.contains(root) || self.imports.get(root).is_some_and(|full| is_crate_rooted(full));
        }
        is_crate_rooted(segments) || self.imports.get(root).is_some_and(|full| is_crate_rooted(full))
    }

    /// The rules on a path expression: `segments` are its identifiers, `qself` the `<T>` of `<T>::f`.
    fn check_path(&mut self, line: usize, segments: &[String], qself: Option<&str>) {
        let Some(last) = segments.last() else { return };

        let typed = qself
            .map(str::to_owned)
            .into_iter()
            .chain(segments.iter().cloned())
            .collect::<Vec<_>>();
        let mut entry_hit = false;
        for pair in typed.windows(2) {
            if self.is_owned(&pair[0]) && ENTRY_POINTS.contains(&pair[1].as_str()) {
                entry_hit = true;
                if !(self.may_create_here() && pair[1] == "factory") {
                    let subject = pair[0].clone();
                    self.flag(line, "query-entry", &subject);
                }
            }
        }
        if segments.len() >= 2
            && segments[0] == "Self"
            && ENTRY_POINTS.contains(&segments[1].as_str())
            && let Some(current) = self.impls.last().cloned()
            && self.is_owned(&current)
        {
            self.flag(line, "self-entry", &current);
        }

        if (last == "create" || last == "create_many")
            && !entry_hit
            && (qself.is_some() || !self.is_crate_function(segments))
        {
            self.flag(line, "builder-create", "*");
        }

        if segments.len() >= 2 {
            let key = (segments[segments.len() - 2].clone(), last.clone());
            if let Some(target) = self.world.relations.get(&key).cloned()
                && self.in_related == 0
            {
                self.flag(line, "relation", &target);
            }
        }
    }

    fn check_string(&mut self, line: usize, value: &str) {
        if let Some(table) = self
            .world
            .workspace_tables
            .iter()
            .find(|table| mentions(value, table))
            .cloned()
        {
            self.flag(line, "raw-sql", &table);
        }
        if !self.is_models_file && mentions(value, "workspace_id") {
            self.flag(line, "workspace-id-write", "workspace_id");
        }
    }

    fn check_method(&mut self, line: usize, method: &str, arguments: usize, first_is_literal: bool) {
        if (method == "create" && arguments == 0) || method == "create_many" {
            self.flag(line, "builder-create", "*");
        }
        if PLUMBING.contains(&method) {
            self.flag(line, "plumbing", "*");
        }
        if self.world.relation_names().contains(method) {
            let targets = self
                .world
                .relations
                .iter()
                .filter(|((_, relation), _)| relation == method)
                .map(|(_, target)| target.clone())
                .collect::<Vec<_>>();
            for target in targets {
                self.flag(line, "relation", &target);
            }
        }
        if method == "workspace_id" && !self.is_models_file {
            self.flag(line, "workspace-id-write", "workspace_id");
        }
        if method == "table" && arguments > 0 && !first_is_literal {
            self.flag(line, "raw-sql", "*");
        }
    }

    /// The token-level rules for a macro body, which `syn` does not parse.
    fn walk_tokens(&mut self, stream: TokenStream, in_related: bool) {
        let tokens = stream.into_iter().collect::<Vec<_>>();
        for (index, token) in tokens.iter().enumerate() {
            let line = token.span().start().line;
            let next = tokens.get(index + 1);
            let after_dot = index >= 1 && is_punct(&tokens[index - 1], '.');
            let after_path_sep = index >= 2 && is_path_separator(&tokens[index - 2], &tokens[index - 1]);
            match token {
                TokenTree::Ident(ident) => {
                    let name = ident.to_string();
                    let next_is_bang = next.is_some_and(|next| is_punct(next, '!'));
                    let call = match next {
                        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis => Some(group),
                        _ => None,
                    };
                    if (name == "create" || name == "row") && next_is_bang && !self.may_create_here() {
                        self.flag(line, "create-literal", "*");
                    }
                    if after_dot && let Some(call) = call {
                        let arguments = usize::from(!call.stream().is_empty());
                        let first_is_literal = matches!(call.stream().into_iter().next(), Some(TokenTree::Literal(ref literal)) if string_literal(literal).is_some());
                        self.check_method(line, &name, arguments, first_is_literal);
                    } else if after_path_sep {
                        let (segments, qself) = path_before(&tokens, index);
                        let saved = self.in_related;
                        if in_related {
                            self.in_related += 1;
                        }
                        self.check_path(line, &segments, qself.as_deref());
                        self.in_related = saved;
                        if name == "table"
                            && segments.iter().any(|segment| segment == "db")
                            && let Some(call) = call
                            && !matches!(call.stream().into_iter().next(), Some(TokenTree::Literal(ref literal)) if string_literal(literal).is_some())
                        {
                            self.flag(line, "raw-sql", "*");
                        }
                    }
                    if PLUMBING.contains(&name.as_str()) && !(after_dot && call.is_some()) {
                        self.flag(line, "plumbing", "*");
                    }
                    if name == "workspace_id"
                        && !self.is_models_file
                        && next.is_some_and(|next| is_punct(next, ':'))
                        && !tokens.get(index + 2).is_some_and(|after| is_punct(after, ':'))
                        && !after_path_sep
                    {
                        self.flag(line, "workspace-id-write", "workspace_id");
                    }
                }
                TokenTree::Literal(literal) => {
                    if let Some(value) = string_literal(literal) {
                        self.check_string(line, &value);
                    }
                }
                TokenTree::Group(group) => {
                    let related_call = index >= 2
                        && is_punct(&tokens[index - 2], '.')
                        && matches!(&tokens[index - 1], TokenTree::Ident(ident) if ident == "related");
                    self.walk_tokens(group.stream(), in_related || related_call);
                }
                TokenTree::Punct(_) => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Scanner<'_> {
    /// Attributes (doc comments, `#[serde(..)]`, `#[model(..)]`) are configuration, not code.
    fn visit_attribute(&mut self, _attribute: &'ast syn::Attribute) {}

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let self_type = match &*item.self_ty {
            syn::Type::Path(path) => last_ident(&path.path).unwrap_or_default(),
            _ => String::new(),
        };
        let is_factory = self_type.ends_with("Factory");
        self.impls.push(self_type);
        for impl_item in &item.items {
            let is_definition =
                is_factory && matches!(impl_item, syn::ImplItem::Fn(function) if function.sig.ident == "definition");
            self.in_factory_definition += usize::from(is_definition);
            self.visit_impl_item(impl_item);
            self.in_factory_definition -= usize::from(is_definition);
        }
        self.impls.pop();
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let first_is_literal = matches!(
            call.args.first(),
            Some(syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(_),
                ..
            }))
        );
        let line = call.method.span().start().line;
        self.check_method(line, &call.method.to_string(), call.args.len(), first_is_literal);

        self.visit_expr(&call.receiver);
        if let Some(turbofish) = &call.turbofish {
            self.visit_angle_bracketed_generic_arguments(turbofish);
        }
        let is_related = call.method == "related";
        self.in_related += usize::from(is_related);
        for argument in &call.args {
            self.visit_expr(argument);
        }
        self.in_related -= usize::from(is_related);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(function) = &*call.func
            && last_ident(&function.path).as_deref() == Some("table")
            && !matches!(
                call.args.first(),
                Some(syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(_),
                    ..
                }))
            )
        {
            self.flag(call.span().start().line, "raw-sql", "*");
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_path(&mut self, expression: &'ast syn::ExprPath) {
        let segments = idents(&expression.path);
        let qself = expression.qself.as_ref().map(|qself| match &*qself.ty {
            syn::Type::Path(path) => last_ident(&path.path).unwrap_or_default(),
            _ => String::new(),
        });
        self.check_path(expression.span().start().line, &segments, qself.as_deref());
        visit::visit_expr_path(self, expression);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        for segment in &path.segments {
            if PLUMBING.contains(&segment.ident.to_string().as_str()) {
                self.flag(segment.ident.span().start().line, "plumbing", "*");
            }
        }
        visit::visit_path(self, path);
    }

    fn visit_use_name(&mut self, name: &'ast syn::UseName) {
        if PLUMBING.contains(&name.ident.to_string().as_str()) {
            self.flag(name.ident.span().start().line, "plumbing", "*");
        }
    }

    fn visit_use_rename(&mut self, rename: &'ast syn::UseRename) {
        let original = rename.ident.to_string();
        if self.is_owned(&original) {
            self.flag(rename.span().start().line, "alias", &original);
        }
        if PLUMBING.contains(&original.as_str()) {
            self.flag(rename.span().start().line, "plumbing", "*");
        }
    }

    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        if let Some(target) = innermost_type(&item.ty)
            && self.is_owned(&target)
        {
            self.flag(item.span().start().line, "alias", &target);
        }
        visit::visit_item_type(self, item);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let name = last_ident(&mac.path).unwrap_or_default();
        if (name == "create" || name == "row") && !self.may_create_here() {
            self.flag(mac.path.span().start().line, "create-literal", "*");
        }
        visit::visit_macro(self, mac);
        self.walk_tokens(mac.tokens.clone(), self.in_related > 0);
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.check_string(literal.span().start().line, &literal.value());
    }

    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        if !self.is_models_file
            && let syn::Member::Named(name) = &field.member
            && name == "workspace_id"
        {
            self.flag(name.span().start().line, "workspace-id-write", "workspace_id");
        }
        visit::visit_field_value(self, field);
    }

    fn visit_field(&mut self, field: &'ast syn::Field) {
        if !self.is_models_file && field.ident.as_ref().is_some_and(|ident| ident == "workspace_id") {
            self.flag(field.span().start().line, "workspace-id-write", "workspace_id");
        }
        visit::visit_field(self, field);
    }

    fn visit_fn_arg(&mut self, argument: &'ast syn::FnArg) {
        if let syn::FnArg::Typed(typed) = argument {
            self.check_binding(&typed.ty);
        }
        visit::visit_fn_arg(self, argument);
    }

    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        for input in &closure.inputs {
            if let syn::Pat::Type(typed) = input {
                self.check_binding(&typed.ty);
            }
        }
        visit::visit_expr_closure(self, closure);
    }
}

impl Scanner<'_> {
    /// A handler argument of an owned model type is route model binding: an unscoped lookup by key.
    fn check_binding(&mut self, ty: &syn::Type) {
        if !self.is_binding_layer {
            return;
        }
        let syn::Type::Path(path) = ty else { return };
        let Some(last) = path.path.segments.last() else { return };
        let name = if last.ident == "Option" {
            innermost_type(ty)
        } else {
            Some(last.ident.to_string())
        };
        if let Some(name) = name
            && self.is_owned(&name)
        {
            self.flag(ty.span().start().line, "binding", &name);
        }
    }
}

fn idents(path: &syn::Path) -> Vec<String> {
    path.segments.iter().map(|segment| segment.ident.to_string()).collect()
}

fn last_ident(path: &syn::Path) -> Option<String> {
    path.segments.last().map(|segment| segment.ident.to_string())
}

fn is_crate_rooted(segments: &[String]) -> bool {
    segments
        .first()
        .is_some_and(|root| matches!(root.as_str(), "crate" | "self" | "super"))
}

fn is_punct(token: &TokenTree, character: char) -> bool {
    matches!(token, TokenTree::Punct(punct) if punct.as_char() == character)
}

fn is_path_separator(first: &TokenTree, second: &TokenTree) -> bool {
    matches!(first, TokenTree::Punct(punct) if punct.as_char() == ':' && punct.spacing() == Spacing::Joint)
        && is_punct(second, ':')
}

/// The identifiers of `a::b::` before `tokens[index]`, plus that identifier, and the `T` when the
/// path starts with `<T>` or `<T<..>>`.
fn path_before(tokens: &[TokenTree], index: usize) -> (Vec<String>, Option<String>) {
    let mut segments = vec![tokens[index].to_string()];
    let mut cursor = index;
    let mut qself = None;
    while cursor >= 2 && is_path_separator(&tokens[cursor - 2], &tokens[cursor - 1]) {
        match cursor.checked_sub(3).map(|at| &tokens[at]) {
            Some(TokenTree::Ident(ident)) => {
                segments.insert(0, ident.to_string());
                cursor -= 3;
            }
            Some(TokenTree::Punct(punct)) if punct.as_char() == '>' => {
                qself = (0..cursor - 3)
                    .rev()
                    .find_map(|at| match (&tokens[at], tokens.get(at.wrapping_sub(1))) {
                        (TokenTree::Ident(ident), Some(before)) if is_punct(before, '<') => Some(ident.to_string()),
                        _ => None,
                    })
                    .or_else(|| Some(String::new()));
                break;
            }
            _ => break,
        }
    }
    (segments, qself)
}

/// The value of a string literal token (`"..."`, `r#"..."#`), or `None` for other literals.
fn string_literal(literal: &proc_macro2::Literal) -> Option<String> {
    match syn::parse_str::<syn::Lit>(&literal.to_string()) {
        Ok(syn::Lit::Str(string)) => Some(string.value()),
        _ => None,
    }
}

/// Whether `text` names `word` as a whole word: not inside an identifier, a URL path (`/issues`),
/// an Inertia page (`issues/Index`) or a slug (`projects-list`).
fn mentions(text: &str, word: &str) -> bool {
    let is_word_byte = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'/' | b'-');
    text.match_indices(word).any(|(start, _)| {
        let before = text.as_bytes().get(start.wrapping_sub(1)).copied();
        let after = text.as_bytes().get(start + word.len()).copied();
        !before.is_some_and(is_word_byte) && !after.is_some_and(is_word_byte)
    })
}

// ---------------------------------------------------------------------------------------------
// The schema checks.

/// `#[model]` structs whose table belongs to a workspace (a `workspace_id` column, or a foreign key
/// to an owned model's table) but that do not implement `WorkspaceOwned`, and `#[model]` structs
/// whose table is not in the schema at all.
fn unowned_models(sources: &BTreeMap<String, String>, schema: &serde_json::Value) -> Vec<Violation> {
    let owned = owned_models(sources);
    let owned_tables = owned.values().cloned().collect::<BTreeSet<_>>();
    let mut violations = Vec::new();
    for model in models(sources) {
        if owned.contains_key(&model.name) {
            continue;
        }
        let rule = match schema.get(&model.table) {
            None => "unknown-table",
            Some(table) if has_column(table, "workspace_id") || references_any(table, &owned_tables) => "unowned-model",
            Some(_) => continue,
        };
        violations.push(Violation {
            path: model.path,
            line: model.line,
            rule,
            subject: model.name.clone(),
            text: format!("struct {} (table {})", model.name, model.table),
        });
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
        .filter(|(_, table)| has_column(table, "workspace_id"))
        .map(|(name, _)| name.clone())
        .chain(owned.values().cloned())
        .collect::<BTreeSet<_>>();
    let declared = declared_parents(sources);

    let mut missing = Vec::new();
    for (model, table) in &owned {
        let declared = declared
            .get(model)
            .into_iter()
            .flatten()
            .map(|(column, parent)| (column.clone(), owned.get(parent).cloned().unwrap_or_default()))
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

/// Model -> `(column, Parent)` for each `Reference::parent::<Parent, _>(Model::column)` in its
/// `impl WorkspaceOwned`.
fn declared_parents(sources: &BTreeMap<String, String>) -> BTreeMap<String, Vec<(String, String)>> {
    #[derive(Default)]
    struct Parents {
        model: Option<String>,
        found: BTreeMap<String, Vec<(String, String)>>,
    }
    impl Visit<'_> for Parents {
        fn visit_item_impl(&mut self, item: &syn::ItemImpl) {
            let is_owned_impl = item
                .trait_
                .as_ref()
                .is_some_and(|(_, path, _)| last_ident(path).as_deref() == Some("WorkspaceOwned"));
            let saved = self.model.take();
            if is_owned_impl && let syn::Type::Path(path) = &*item.self_ty {
                self.model = last_ident(&path.path);
            }
            visit::visit_item_impl(self, item);
            self.model = saved;
        }

        fn visit_expr_call(&mut self, call: &syn::ExprCall) {
            if let (Some(model), syn::Expr::Path(function)) = (&self.model, &*call.func)
                && let Some(last) = function.path.segments.last()
                && last.ident == "parent"
                && let syn::PathArguments::AngleBracketed(args) = &last.arguments
                && let Some(syn::GenericArgument::Type(syn::Type::Path(parent))) = args.args.first()
                && let Some(syn::Expr::Path(column)) = call.args.first()
            {
                let segments = idents(&column.path);
                if let [.., owner, column] = segments.as_slice()
                    && (owner == model || owner == "Self")
                {
                    self.found
                        .entry(model.clone())
                        .or_default()
                        .push((column.clone(), last_ident(&parent.path).unwrap_or_default()));
                }
            }
            visit::visit_expr_call(self, call);
        }
    }
    let mut parents = Parents::default();
    for (path, source) in sources {
        parents.visit_file(&parse(path, source));
    }
    parents.found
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
        "allow-list entries must match exactly one construct:\n{}",
        stale.join("\n")
    );
}

/// `(violations no entry explains, entries of these rules that match zero or several violations)`.
fn judge(violations: &[Violation], entries: &[AllowEntry], rules: &[&str]) -> (Vec<String>, Vec<String>) {
    let explains = |entry: &AllowEntry, v: &Violation| {
        entry.path == v.path && entry.rule == v.rule && v.text.contains(&entry.substring)
    };
    let unexplained = violations
        .iter()
        .filter(|v| !entries.iter().any(|entry| explains(entry, v)))
        .map(|v| format!("{}:{} :: {} :: {} :: {}", v.path, v.line, v.rule, v.subject, v.text))
        .collect();
    let wrong = entries
        .iter()
        .filter(|entry| rules.contains(&entry.rule.as_str()))
        .filter_map(|entry| {
            let matches = violations.iter().filter(|v| explains(entry, v)).count();
            (matches != 1).then(|| {
                format!(
                    "{} :: {} :: {} (matches {matches})",
                    entry.path, entry.rule, entry.substring
                )
            })
        })
        .collect();
    (unexplained, wrong)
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
                SCAN_RULES.contains(&parts[1]) || MODEL_RULES.contains(&parts[1]),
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
