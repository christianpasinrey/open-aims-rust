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
use app::modules::agents::models::AgentProfile;
use app::modules::changes::models::PullRequestFile;
use app::modules::clients::models::{Client, ClientInvitation, ClientTeam};
use app::modules::cycles::models::{Cycle, CycleResource};
use app::modules::favourites::models::UserFavourite;
use app::modules::github::models::{
    GithubBranch, GithubInstallation, GithubLink, GithubLinkedPullRequest, GithubPullRequest, GithubRepo,
    GithubWebhookEvent,
};
use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference};
use app::modules::initiatives::models::{Initiative, InitiativeMember, InitiativeProject};
use app::modules::issues::models::{
    Attachment, Comment, InboxRead, Issue, IssueActivity, IssueRelation, IssueResource, IssueSubscription, Reaction,
};
use app::modules::media::models::Media;
use app::modules::offers::models::{
    Offer, OfferDeck, OfferImage, OfferPackage, OfferPackageDependency, OfferPackageIssue,
};
use app::modules::plans::models::Plan;
use app::modules::projects::models::{
    Project, ProjectActivity, ProjectLabel, ProjectMember, ProjectMilestone, ProjectResource, ProjectTeam,
};
use app::modules::review::models::{Decision, Delivery, IssueCriterion, IssueQuestion};
use app::modules::support::models::{SupportTicket, SupportTicketFile, SupportWidget};
use app::modules::teams::models::{IssueLabel, Label, Team, TeamMember, WorkflowState};
use app::modules::telegram::models::{TelegramBatch, TelegramPendingEvent};
use app::modules::views::models::IssueView;
use app::modules::workspaces::models::{Workspace, WorkspaceInvitation, WorkspaceJoinRequest, WorkspaceMember};
use app::oauth::models::{AccessToken, AuthCode, OAuthClient, PersonalToken, RefreshToken};
use laravel::model::Model;
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

const DOOR: &str = "src/core/workspace.rs";
const ALLOWLIST: &str = "tests/arch/unscoped-allowlist.txt";

const RELATION_KINDS: &[&str] = &[
    "belongs_to",
    "has_many",
    "has_one",
    "belongs_to_many",
    "has_many_through",
    "has_one_through",
    "morph_many",
    "morph_one",
    "morph_to",
    "morph_to_many",
    "morphed_by_many",
];

/// Relation kinds that write join rows (`attach`, `sync`, ..) into a join table.
const PIVOT_KINDS: &[&str] = &["belongs_to_many", "morph_to_many", "morphed_by_many"];

/// Polymorphic relation kinds, whose rows are found by a key and a type column.
const MORPH_KINDS: &[&str] = &["morph_to", "morph_one", "morph_many"];

/// The framework's many-to-many writes (`laravel-rust-database` 0.5.0 `model/many_to_many.rs`:
/// `attach`, `attach_missing`, `detach`, `sync`, `toggle`, `update_join_row`), plus Laravel's
/// `sync_without_detaching` in case a later version adds it.
/// The join-row writes of the door's `Pivot`, sanctioned only on `ws.pivot(owner, id, related)`
/// written in the same expression.
const DOOR_PIVOT_WRITES: &[&str] = &["attach", "attach_new", "attach_locked", "detach", "sync", "sync_locked"];

const PIVOT_WRITES: &[&str] = &[
    "attach",
    "attach_new",
    "attach_locked",
    "detach",
    "sync",
    "sync_locked",
    "toggle",
    "update_join_row",
    "sync_without_detaching",
    "attach_missing",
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
    "hidden-source",
    "pivot-write",
    "owned-update",
    "owned-reload",
    "owned-literal",
    "tenant-root",
    "operator-only",
    "console-module",
    "testing-facade",
    "command-runner",
    "event-scope",
    "system-door",
];

/// What the framework's `laravel::testing` exports that runs a command in-process or hands out a
/// console (`laravel-rust` 0.3.0 `src/testing.rs`, `src/testing/console.rs`): flagged anywhere in
/// `src/`, as identifiers, in code and in macro bodies.
const TESTING_COMMAND_RUNNERS: &[&str] = &[
    "MakesConsoleRequests",
    "TestCommand",
    "TestCommandResult",
    "command_args",
];

/// The crate-root files, where the console module is declared.
const CRATE_ROOTS: &[&str] = &["src/lib.rs", "src/main.rs"];

/// The door's console-only functions: a cross-tenant read and a membership write with no
/// `CurrentWorkspace` behind them. Only `src/console/**` may name them.
const OPERATOR_FUNCTIONS: &[&str] = &["list_workspaces_for_operator", "add_member_as_operator"];

/// The door's read-only scope for after-commit listeners (D105) and its query type: only listener
/// modules may name them.
const EVENT_SCOPE_NAMES: &[&str] = &["EventScope", "ReadQuery"];

/// What an `EventScope` may do: open from an event's row, name its workspace, read.
const EVENT_SCOPE_METHODS: &[&str] = &["for_key", "for_row", "for_unique", "workspace", "query", "reads"];

/// The door with no member behind it (D106): `CurrentWorkspace::for_system`. Only the modules that
/// do the app's own work after a commit or on the queue may name it.
const SYSTEM_DOOR_FUNCTIONS: &[&str] = &["for_system"];
const SYSTEM_DOOR_MODULES: &[&str] = &[
    "src/modules/telegram/notify.rs",
    "src/modules/github/ingest.rs",
    "src/modules/support/intake.rs",
    "src/modules/agents/notify.rs",
    "src/modules/changes/sync.rs",
];

/// Modules that open an `EventScope` without being a listener (D108): GitHub's webhook has no
/// member behind it and takes its workspace from the installation row its payload names.
/// The portal opens it for a client's contact, who is no member (D143), and the support form for
/// whoever sends a ticket (D150). The change map reads a pull request on the queue (D159).
const SCOPE_MODULES: &[&str] = &[
    "src/core/portal.rs",
    "src/modules/github/ingest.rs",
    "src/modules/support/intake.rs",
    "src/modules/changes/sync.rs",
];
const READ_QUERY_METHODS: &[&str] = &[
    "filter", "order_by", "limit", "get", "first", "exists", "count", "pluck", "value",
];

/// Whether `path` is a listener module, the only files that may hold an `EventScope`:
/// `src/modules/<module>/notify.rs`.
fn is_listener_module(path: &str) -> bool {
    if SCOPE_MODULES.contains(&path) {
        return true;
    }
    path.strip_prefix("src/modules/")
        .and_then(|rest| rest.strip_suffix("/notify.rs"))
        .is_some_and(|module| !module.is_empty() && !module.contains('/'))
}

/// The rules of `unowned_models`.
const MODEL_RULES: &[&str] = &["unowned-model", "unknown-table", "unowned-relation", "unowned-pivot"];

/// Rules no allow-list entry may waive.
const UNWAIVABLE_RULES: &[&str] = &["unowned-pivot"];

/// Tables outside `schema.json` (the schema tooling excludes them) that `#[model]` structs may use:
/// user-scoped data with no workspace. A model on any other excluded table is an unknown table.
const KNOWN_NON_WORKSPACE_TABLES: &[&str] = &[
    "oauth_clients",
    "oauth_auth_codes",
    "oauth_access_tokens",
    "oauth_refresh_tokens",
    "oauth_personal_tokens",
];

/// The builder methods that take a table (`impl Into<Source>`) or SQL, besides `table` and `query`.
const SOURCE_METHODS: &[&str] = &["join", "left_join", "right_join", "cross_join"];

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

    let mut violations = sources
        .iter()
        .filter(|(path, _)| path.as_str() != DOOR)
        .flat_map(|(path, source)| scan(path, source, &world))
        .collect::<Vec<_>>();
    violations.extend(route_bindings(&sources, &world));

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
/// to one of the two lists of `classification`.
#[test]
fn every_model_is_classified_and_named_like_the_compiler_names_it() {
    let (owned_list, unowned_list, tenant_list) = classification();
    let sources = sources(root());

    assert_eq!(owned_models(&sources), owned_list, "the WorkspaceOwned impls");
    let discovered = models(&sources)
        .into_iter()
        .map(|model| (model.name, model.table))
        .collect::<BTreeMap<_, _>>();
    let mut classified = owned_list.clone();
    for (name, table) in unowned_list.iter().chain(&tenant_list) {
        assert!(
            classified.insert(name.clone(), table.clone()).is_none(),
            "{name} is in both lists"
        );
    }
    assert_eq!(discovered, classified, "discovered #[model] structs and their tables");
}

/// `(owned, unowned, tenant roots)`: model name -> the table the compiler gave it.
///
/// - Owned models belong to one workspace and are reached only through the door.
/// - Unowned models hold no workspace data; they are the only `create!`/`row!`/`update!` targets
///   allowed outside the door.
/// - Tenant roots are not owned by a workspace but each row is one tenant (`Workspace` itself):
///   outside the door they may be neither read nor written.
type Classified = BTreeMap<String, String>;

fn classification() -> (Classified, Classified, Classified) {
    /// Also asserts the model's declarations: a counter is a plain number, never the key,
    /// `workspace_id` or a declared reference.
    fn owned<M: WorkspaceOwned>() -> (String, String) {
        for counter in M::COUNTERS {
            let name = counter.name();
            assert_ne!(name, M::META.key.name(), "{}", M::META.name);
            assert_ne!(name, "workspace_id", "{}", M::META.name);
            assert!(
                M::REFERENCES.iter().all(|reference| reference.column() != name),
                "{}.{name} is a counter and a reference",
                M::META.name
            );
        }
        (M::META.name.to_owned(), M::META.table.to_owned())
    }
    fn unowned<M: Model>(_reason: &str) -> (String, String) {
        (M::META.name.to_owned(), M::META.table.to_owned())
    }
    let oauth = "user-scoped OAuth data, no workspace";
    (
        BTreeMap::from([
            owned::<WorkspaceMember>(),
            owned::<WorkspaceInvitation>(),
            owned::<WorkspaceJoinRequest>(),
            owned::<Team>(),
            owned::<WorkflowState>(),
            owned::<Issue>(),
            owned::<Project>(),
            owned::<ProjectMilestone>(),
            owned::<ProjectLabel>(),
            owned::<ProjectTeam>(),
            owned::<Label>(),
            owned::<IssueLabel>(),
            owned::<TeamMember>(),
            owned::<Cycle>(),
            owned::<UserFavourite>(),
            owned::<IssueActivity>(),
            owned::<Comment>(),
            owned::<IssueRelation>(),
            owned::<IssueResource>(),
            owned::<Media>(),
            owned::<IssueSubscription>(),
            // Phase 2 of the fork: by `workspace_id`.
            owned::<InboxRead>(),
            // Phase 5 of the fork: by `workspace_id`, and through their client.
            owned::<Client>(),
            owned::<ClientTeam>(),
            owned::<ClientInvitation>(),
            // An offer has the workspace column; the rest, through it.
            owned::<Offer>(),
            owned::<OfferPackage>(),
            owned::<OfferPackageIssue>(),
            owned::<OfferPackageDependency>(),
            owned::<OfferDeck>(),
            owned::<OfferImage>(),
            // Phase 7 of the fork: a profile by `workspace_id`, the rest through their issue.
            owned::<AgentProfile>(),
            owned::<IssueCriterion>(),
            owned::<IssueQuestion>(),
            owned::<Delivery>(),
            owned::<Decision>(),
            // Phase 8 of the fork: through its pull request.
            owned::<PullRequestFile>(),
            // The widget and its tickets have the workspace column; a file, through its ticket.
            owned::<SupportWidget>(),
            owned::<SupportTicket>(),
            owned::<SupportTicketFile>(),
            owned::<Attachment>(),
            owned::<Reaction>(),
            owned::<Plan>(),
            // Phase 3: owned through their project, cycle or initiative, or by `workspace_id`.
            owned::<ProjectMember>(),
            owned::<ProjectActivity>(),
            owned::<ProjectResource>(),
            owned::<CycleResource>(),
            owned::<Initiative>(),
            owned::<InitiativeMember>(),
            owned::<InitiativeProject>(),
            owned::<IssueView>(),
            // Phase 4: a graph by `workspace_id` and its polymorphic owner, a node by `workspace_id`,
            // a graph's references and edges through the graph.
            owned::<Graph>(),
            owned::<GraphNode>(),
            owned::<GraphReference>(),
            owned::<GraphEdge>(),
            // Phase 5: an installation and a Telegram batch by `workspace_id`; a repository through its
            // installation, its branches and pull requests through it, a pending event through its
            // batch; a delivery through its NULLABLE installation; a legacy pull request link through
            // its issue AND its installation; a link through its polymorphic linkable AND source.
            owned::<GithubInstallation>(),
            owned::<GithubRepo>(),
            owned::<GithubBranch>(),
            owned::<GithubPullRequest>(),
            owned::<GithubLinkedPullRequest>(),
            owned::<GithubLink>(),
            owned::<GithubWebhookEvent>(),
            owned::<TelegramBatch>(),
            owned::<TelegramPendingEvent>(),
        ]),
        BTreeMap::from([
            unowned::<User>("an account, which belongs to workspaces through workspace_members"),
            unowned::<OAuthClient>(oauth),
            unowned::<AuthCode>(oauth),
            unowned::<AccessToken>(oauth),
            unowned::<RefreshToken>(oauth),
            unowned::<PersonalToken>(oauth),
        ]),
        BTreeMap::from([unowned::<Workspace>("the workspace itself: every row is a tenant")]),
    )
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
    let team = ws.lock(&team).await?;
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
    assert_quiet(
        "let page = inertia::render(\"issues/Index\", props! { url => \"/issues\", list => \"projects-list\" });",
    );
}

/// An owned model's table is a workspace table for the raw-SQL rule even when the schema cannot
/// tell: polymorphic tables with no foreign key to their owner (`github_links`, `media`, `plans`).
#[test]
fn raw_sql_on_an_owned_table_the_schema_cannot_tie_to_a_workspace_is_flagged() {
    for table in ["github_links", "media", "plans"] {
        assert_flags(
            &format!("let rows = db::query!(\"DELETE FROM {table} WHERE id = {{id}}\").statement().await?;"),
            &[("raw-sql", table)],
        );
    }
}

// --- Integration round: unowned inserts, database entry points, hardening. ---

#[test]
fn creating_unowned_models_is_allowed() {
    assert_quiet(
        "let client = create!(OAuthClient { name: input.name, redirect_uris: uris }).await?;
let code = create!(crate::oauth::models::AuthCode {
    client_id: client.id,
})
.await?;
let users = create!([User { name: \"a\" }, app::models::User { name: \"b\" }]).await?;
let inserted = User::insert(row!([User { name: \"a\" }])).await?;",
    );
}

#[test]
fn creating_owned_unknown_or_expression_targets_is_denied() {
    for (source, line) in [
        ("let issue = create!(Issue { title: \"x\" }).await?;", "create!(Issue"),
        (
            "let issue = create!(crate::modules::issues::models::Issue { title: \"x\" }).await?;",
            "create!(crate::modules",
        ),
        ("let widget = create!(Widget { name: \"x\" }).await?;", "create!(Widget"),
        ("let row = create!(draft { name: \"x\" }).await?;", "create!(draft"),
        (
            "let row = create!(OAuthClient::factory() { name: \"x\" }).await?;",
            "create!(OAuthClient::factory()",
        ),
        (
            "let row = create!(OAuthClient::<Hidden> { name: \"x\" }).await?;",
            "create!(OAuthClient::<Hidden>",
        ),
        (
            "let rows = create!([OAuthClient { name: \"a\" }, Issue { title: \"b\" }]).await?;",
            "create!([OAuthClient",
        ),
        (
            "let rows = User::insert(row!([Team { name: \"a\" }])).await?;",
            "row!([Team",
        ),
    ] {
        assert_flags(source, &[("create-literal", line)]);
    }
}

#[test]
fn raw_sql_counts_only_as_an_argument_of_a_database_entry_point() {
    for (source, line) in [
        (
            "let rows = db::query!(\"SELECT * FROM issues WHERE id = {id}\").get().await?;",
            "SELECT * FROM issues",
        ),
        (
            "let rows = db::query!(tx, \"DELETE FROM teams WHERE id = {id}\").update().await?;",
            "DELETE FROM teams",
        ),
        ("let rows = db::raw!(sql);", "db::raw!(sql)"),
        (
            "let rows = connection.query(\"UPDATE projects SET name = ''\");",
            "UPDATE projects",
        ),
        ("let rows = connection.query(sql);", "connection.query(sql)"),
        (
            "let rows = db::table(\"issues\").count().await?;",
            "db::table(\"issues\")",
        ),
        ("let rows = db::table(name).count().await?;", "db::table(name)"),
        ("let sql = AssertSqlSafe(text);", "AssertSqlSafe(text)"),
        ("let rows = sqlx::query(text);", "sqlx::query(text)"),
    ] {
        assert_flags(source, &[("raw-sql", line)]);
    }
    assert_quiet(
        "let description = \"List issues and projects of a team, with their labels and cycles.\";
let rows = db::query!(\"SELECT id FROM users WHERE email = {email}\").get().await?;
let users = db::table(\"users\").count().await?;
let eager = ws.query::<Issue>().with(ws.related(Issue::team)).get().await?;",
    );
}

#[test]
fn a_crate_rooted_type_path_to_create_is_flagged() {
    assert_flags(
        "let s = crate::support::Builder::create(&q).await?;",
        &[("builder-create", "crate::support::Builder::create")],
    );
    assert_flags(
        "let u = crate::models::User::create().name(\"x\").await?;",
        &[("builder-create", "crate::models::User::create")],
    );
    assert_quiet("route.get(\"/issues/create\", crate::http::handlers::issues::create);");
}

#[test]
fn renaming_the_create_macros_or_model_attributes_is_flagged() {
    for (source, line) in [
        ("use laravel::model::create as make;", "create as make"),
        ("use laravel::model::{row as r, model as m, factory as f};", "row as r"),
    ] {
        assert_flags(source, &[("alias", line)]);
    }
    assert_quiet("use crate::http::handlers::issues as issue_handlers;");
}

#[test]
fn any_double_underscore_name_is_plumbing() {
    for (source, line) in [
        ("let q = laravel::model::__query::<Team>();", "__query::<Team>"),
        ("let q = laravel::model::__whatever::<Team>();", "__whatever"),
        ("let q = builder.__secret();", "builder.__secret()"),
        ("let q = format!(\"{:?}\", __hidden_helper());", "__hidden_helper"),
    ] {
        assert_flags(source, &[("plumbing", line)]);
    }
    assert_quiet("let q = query_builder(); let underscored = snake_case_name;");
}

#[test]
fn owned_associated_paths_other_than_columns_are_denied() {
    for (source, line) in [
        ("let found = Issue::search(\"x\").get().await?;", "Issue::search"),
        ("let table = Issue::META.table;", "Issue::META"),
        ("let f = Issue::anything_new;", "Issue::anything_new"),
    ] {
        assert_flags(source, &[("query-entry", line)]);
    }
    assert_quiet(
        "let issues = ws.query::<Issue>().filter(Issue::title.eq(\"x\")).order_by(Issue::id.desc()).get().await?;",
    );
}

#[test]
fn include_macros_and_path_attributes_are_flagged() {
    for (source, line) in [
        ("let code = include!(\"generated.rs\");", "include!(\"generated.rs\")"),
        ("let sql = include_str!(\"query.sql\");", "include_str!(\"query.sql\")"),
        (
            "#[path = \"elsewhere.rs\"]\nmod elsewhere;",
            "#[path = \"elsewhere.rs\"]",
        ),
    ] {
        assert_flags(source, &[("hidden-source", line)]);
    }
}

#[test]
fn workspace_id_in_attributes_is_flagged() {
    assert_flags(
        "struct EditIssue {\n    #[fill(column = \"workspace_id\")]\n    pub target: u64,\n}",
        &[("workspace-id-write", "#[fill(column = \"workspace_id\")]")],
    );
    assert_flags(
        "struct EditIssue {\n    #[serde(rename = \"workspace_id\")]\n    pub target: u64,\n}",
        &[("workspace-id-write", "#[serde(rename = \"workspace_id\")]")],
    );
}

#[test]
fn workspace_id_is_allowed_only_in_model_declarations_factories_and_ownership_impls() {
    assert_flags(
        "let mine = ws.query::<Issue>().filter(Issue::workspace_id.eq(other)).get().await?;",
        &[("workspace-id-write", "Issue::workspace_id")],
    );
    let models_file = "#[model]
pub struct Widget {
    pub id: u64,
    pub workspace_id: u64,
}
impl WorkspaceOwned for Issue {
    fn in_workspace(workspace_id: u64) -> Condition {
        Issue::workspace_id.eq(workspace_id)
    }
}
impl IssueFactory {
    pub fn placed(self, id: u64) -> Self {
        self.state(move |issue, _| issue.workspace_id(id))
    }
}
pub fn sneaky(other: u64) -> Condition {
    Issue::workspace_id.eq(other)
}";
    let hits = rules_hit_in("src/modules/widgets/models.rs", models_file);
    assert_eq!(
        hits,
        vec![("workspace-id-write", "Issue::workspace_id.eq(other)".to_owned())],
        "only the free function in the model file is flagged"
    );
}

#[test]
fn binding_flags_owned_models_inside_any_generic() {
    let handlers = "use crate::core::workspace::CurrentWorkspace;
pub async fn show(issue: Issue) -> String { issue.title }
pub async fn maybe(issue: Option<Issue>) {}
pub async fn result(issue: Result<Issue, Rejection>) {}
pub async fn door(ws: CurrentWorkspace, Valid(input): Valid<NewIssue>) {}
";
    let routes = "use crate::modules::widgets::handlers;
pub fn routes(route: &mut Router) {
    route.get(\"/widgets/{issue}\", handlers::show);
    route.get(\"/maybe/{issue}\", handlers::maybe);
    route.post(\"/result/{issue}\", handlers::result);
    route.get(\"/door\", handlers::door);
    route.get(\"/closure/{issue}\", async |issue: crate::modules::issues::models::Issue| issue.title);
}
";
    let found = bindings_with(&[
        ("src/modules/widgets/handlers.rs", handlers),
        ("src/modules/widgets/routes.rs", routes),
    ]);

    assert_eq!(
        found,
        vec![
            (
                "src/modules/widgets/handlers.rs".to_owned(),
                "pub async fn show(issue: Issue) -> String { issue.title }".to_owned()
            ),
            (
                "src/modules/widgets/handlers.rs".to_owned(),
                "pub async fn maybe(issue: Option<Issue>) {}".to_owned()
            ),
            (
                "src/modules/widgets/handlers.rs".to_owned(),
                "pub async fn result(issue: Result<Issue, Rejection>) {}".to_owned()
            ),
            (
                "src/modules/widgets/routes.rs".to_owned(),
                "route.get(\"/closure/{issue}\", async |issue: crate::modules::issues::models::Issue| issue.title);"
                    .to_owned()
            ),
        ]
    );
}

#[test]
fn a_registered_module_handler_is_checked_wherever_it_lives_and_helpers_are_not() {
    let handlers = "pub async fn show(issue: Issue) -> String { issue.title }
pub async fn helper(issue: Issue) -> String { issue.title }
pub fn render(issue: &Issue) -> String { issue.title.clone() }
";
    let routes = "use crate::modules::widgets::handlers;
pub fn routes(route: &mut Router) {
    route.get(\"/widgets/{issue}\", handlers::show);
}
";
    let found = bindings_with(&[
        ("src/modules/widgets/handlers.rs", handlers),
        ("src/modules/widgets/routes.rs", routes),
    ]);

    assert_eq!(
        found,
        vec![(
            "src/modules/widgets/handlers.rs".to_owned(),
            "pub async fn show(issue: Issue) -> String { issue.title }".to_owned()
        )]
    );
}

#[test]
fn registrations_are_collected_whatever_the_uri_expression() {
    let handlers = "pub async fn show_a(issue: Issue) -> String { issue.title }
pub async fn show_b(issue: Issue) -> String { issue.title }
pub async fn show_c(issue: Issue) -> String { issue.title }
";
    let routes = "use crate::modules::widgets::handlers;
const SHOW: &str = \"/issues/{issue}\";
pub fn routes(route: &mut Router) {
    route.get(SHOW, handlers::show_a);
    route.post(&format!(\"{BASE}/{{issue}}\"), handlers::show_b);
    route.put(uri(), async |issue: Issue| issue.title);
    register!(route.get(\"/m/{issue}\", handlers::show_c));
}
";
    let found = bindings_with(&[
        ("src/modules/widgets/handlers.rs", handlers),
        ("src/modules/widgets/routes.rs", routes),
    ]);

    assert_eq!(
        found,
        vec![
            (
                "src/modules/widgets/handlers.rs".to_owned(),
                "pub async fn show_a(issue: Issue) -> String { issue.title }".to_owned()
            ),
            (
                "src/modules/widgets/handlers.rs".to_owned(),
                "pub async fn show_b(issue: Issue) -> String { issue.title }".to_owned()
            ),
            (
                "src/modules/widgets/routes.rs".to_owned(),
                "route.put(uri(), async |issue: Issue| issue.title);".to_owned()
            ),
            (
                "src/modules/widgets/routes.rs".to_owned(),
                "register!(route.get(\"/m/{issue}\", handlers::show_c));".to_owned()
            ),
        ]
    );
}

#[test]
fn every_router_closure_is_a_router_whatever_its_uri_expression() {
    let handlers = "pub async fn show_a(issue: Issue) -> String { issue.title }
pub async fn show_b(issue: Issue) -> String { issue.title }
pub async fn show_c(issue: Issue) -> String { issue.title }
pub async fn show_d(issue: Issue) -> String { issue.title }
pub async fn show_e(issue: Issue) -> String { issue.title }
";
    let routes = "use crate::modules::widgets::handlers;
pub fn configure(app: Builder) {
    app.with_routing(|routing, _| {
        routing.web(|w| { w.get(SHOW, handlers::show_a); });
        routing.api(|a: &mut Router| { a.get(SHOW, handlers::show_b); });
        routing.routes(|m| { m.get(SHOW, handlers::show_c); });
    });
    Router::web(|r| { r.get(SHOW, handlers::show_d); });
    app.middleware(Authenticate).group(|g: &mut laravel::Router| { g.get(SHOW, handlers::show_e); });
}
";
    let found = bindings_with(&[
        ("src/modules/widgets/handlers.rs", handlers),
        ("src/modules/widgets/routes.rs", routes),
    ]);

    let reported = found.iter().map(|(_, line)| line.as_str()).collect::<Vec<_>>();
    assert_eq!(reported, handlers.lines().collect::<Vec<_>>());
}

#[test]
fn a_macro_body_registration_fails_closed_whatever_the_receiver() {
    let routes = "pub fn routes(r: Builder) {
    register!(r.get(PATH, handlers::show));
    register!(r.on(METHODS, PATH, async |a, b| a));
    register!(r.fallback(handlers::missing));
    json!({ \"value\": map.get(key, default) });
    vec![cache.get(KEY, 1)];
}
";
    let found = bindings_with(&[("src/modules/widgets/routes.rs", routes)]);

    let reported = found.iter().map(|(_, line)| line.as_str()).collect::<Vec<_>>();
    assert_eq!(
        reported,
        [
            "register!(r.get(PATH, handlers::show));",
            "register!(r.on(METHODS, PATH, async |a, b| a));",
            "register!(r.fallback(handlers::missing));",
        ]
    );
}

/// The binding rule must never go quiet by losing sight of registrations: every route-registering
/// call written in a routes file is one the scanner collects.
#[test]
fn the_binding_rule_sees_every_registration_in_the_routes_files() {
    let sources = sources(root());
    let mut checked = 0;
    for (path, source) in sources.iter().filter(|(path, _)| path.starts_with("src/routes/")) {
        let written = ROUTE_METHODS
            .iter()
            .chain(&["on", "fallback"])
            .map(|method| source.matches(&format!(".{method}(")).count())
            .sum::<usize>();
        let collected = registrations(path, source).len();
        assert!(
            collected >= written,
            "{path}: {written} route registrations written, {collected} collected"
        );
        if source.contains("Router") {
            assert!(collected > 0, "{path}: no route registration collected");
            checked += 1;
        }
    }
    assert!(checked >= 3, "only {checked} routes files with registrations");
}

#[test]
fn self_literals_compound_key_writes_and_trait_defaults_are_forgeries() {
    for (source, line) in [
        (
            "impl Issue {\n    fn forged(id: u64) -> Self { Self { id, ..Default::default() } }\n}",
            "Self { id",
        ),
        ("issue.id += 1;", "issue.id += 1;"),
        (
            "trait Retarget {\n    fn retarget(&mut self, id: u64) { self.id = id; }\n}",
            "self.id = id;",
        ),
    ] {
        assert_flags(source, &[("owned-literal", line)]);
    }
    assert_flags("use laravel::model::save as persist;", &[("alias", "save as persist")]);
    assert_flags(
        "use laravel::model::update_values as write;",
        &[("alias", "update_values as write")],
    );
}

#[test]
fn an_unresolvable_handler_fails_closed() {
    let routes = "pub fn routes(route: &mut Router) {
    route.get(\"/a\", nowhere::show);
    route.get(\"/b\", make_handler());
    route.get(\"/c\", local);
    resource!(photos);
}
async fn local(ws: CurrentWorkspace) {}
";
    let found = bindings_with(&[("src/modules/widgets/routes.rs", routes)]);

    assert_eq!(
        found,
        vec![
            (
                "src/modules/widgets/routes.rs".to_owned(),
                "route.get(\"/a\", nowhere::show);".to_owned()
            ),
            (
                "src/modules/widgets/routes.rs".to_owned(),
                "route.get(\"/b\", make_handler());".to_owned()
            ),
            (
                "src/modules/widgets/routes.rs".to_owned(),
                "resource!(photos);".to_owned()
            ),
        ]
    );
}

/// `(file, line)` of every `binding` violation in the real sources plus `extra`, outside the real ones.
fn bindings_with(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let root = root();
    let mut sources = sources(root);
    for (path, source) in extra {
        sources.insert((*path).to_owned(), (*source).to_owned());
    }
    let world = World::new(&sources, &schema(root));
    let extra_paths = extra.iter().map(|(path, _)| *path).collect::<BTreeSet<_>>();
    route_bindings(&sources, &world)
        .into_iter()
        .filter(|v| extra_paths.contains(v.path.as_str()))
        .map(|v| (v.path, v.text))
        .collect()
}

#[test]
fn alias_flags_renamed_owned_models_only() {
    assert_flags(
        "use crate::modules::issues::models::Issue as Ticket;",
        &[("alias", "Issue as Ticket")],
    );
    assert_flags(
        "type Ticket = crate::modules::issues::models::Issue;",
        &[("alias", "type Ticket")],
    );
    assert_quiet("use crate::modules::issues::models::Issue;\ntype Name = String;");
}

#[test]
fn self_entry_flags_owned_impls_only() {
    assert_flags(
        "impl Issue {\n    fn every() { let rows = Self::query(); }\n}",
        &[("self-entry", "Self::query()")],
    );
    assert_quiet("impl Workspace {\n    fn every() { let rows = Self::query(); }\n}");
}

// --- Fix round 3. ---

#[test]
fn an_unowned_create_must_not_create_owned_rows_through_its_body() {
    for (source, line) in [
        (
            "let user = create!(User { name: \"a\", memberships: [WorkspaceMember { role: \"owner\" }] }).await?;",
            "memberships: [WorkspaceMember",
        ),
        (
            "let token = create!(AccessToken { client: Issue { title: \"x\" } }).await?;",
            "client: Issue",
        ),
        (
            "let token = create!(AccessToken { client: Widget { name: \"x\" } }).await?;",
            "client: Widget",
        ),
        (
            "let user = create!(User { name: Issue::title_for(x) }).await?;",
            "Issue::title_for",
        ),
    ] {
        assert_flags(source, &[("create-literal", line)]);
    }
    assert_quiet(
        "let token = create!(AccessToken { client: OAuthClient { name: \"x\" }, scopes: (Scopes { all: true }) }).await?;
let codes = create!(OAuthClient { codes: [AuthCode { code: \"a\" }, AuthCode { code: \"b\" }] }).await?;",
    );
}

#[test]
fn an_unowned_model_must_not_relate_to_owned_models() {
    let root = root();
    let mut sources = sources(root);
    sources.insert(
        "src/oauth/extra.rs".into(),
        "#[model(table = \"oauth_clients\")]\npub struct OAuthClient {\n    pub id: u64,\n    #[has_many]\n    pub issues: HasMany<Issue>,\n    #[has_many]\n    pub tokens: HasMany<AccessToken>,\n}\n"
            .into(),
    );

    let flagged = unowned_models(&sources, &schema(root))
        .into_iter()
        .filter(|v| v.rule == "unowned-relation")
        .map(|v| v.subject)
        .collect::<Vec<_>>();

    assert_eq!(flagged, vec!["OAuthClient::issues".to_owned()]);
    assert!(
        unowned_models(&self::sources(root), &schema(root))
            .iter()
            .all(|v| v.rule != "unowned-relation"),
        "no unowned model relates to an owned one today"
    );
}

#[test]
fn joins_are_database_entry_points() {
    for (source, line) in [
        (
            "let rows = db::table(\"users\").join(\"issues\", col(\"issues.creator_user_id\").eq(col(\"users.id\"))).get::<Row>().await?;",
            ".join(\"issues\"",
        ),
        (
            "let rows = ws.query::<Issue>().left_join(\"teams\", on).get().await?;",
            "left_join(\"teams\"",
        ),
        (
            "let rows = ws.query::<Issue>().right_join(other, on).get().await?;",
            "right_join(other",
        ),
        (
            "let rows = db::table(\"users\").cross_join(\"projects\").get::<Row>().await?;",
            "cross_join(\"projects\")",
        ),
        ("let rows = q.where_raw(\"1 = 1\");", "where_raw"),
        ("let q = Builder::new(on, source);", "Builder::new"),
    ] {
        assert_flags(source, &[("raw-sql", line)]);
    }
    assert_quiet(
        "let rows = ws.query::<Issue>().join(\"users\", col(\"users.id\").eq(col(\"issues.creator_user_id\"))).get().await?;",
    );
}

#[test]
fn excluded_tables_are_accepted_only_for_known_non_workspace_models() {
    let root = root();
    let mut sources = sources(root);
    sources.insert(
        "src/oauth/more.rs".into(),
        "#[model(table = \"oauth_device_codes\")]\npub struct DeviceCode {\n    pub id: u64,\n}\n\n\
         #[model(table = \"oauth_clients\")]\npub struct ScopedClient {\n    pub id: u64,\n    pub workspace_id: u64,\n}\n\n\
         #[model(table = \"oauth_auth_codes\")]\npub struct IssueCode {\n    pub id: u64,\n    pub issue_id: u64,\n}\n"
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
            ("unknown-table", "DeviceCode".to_owned()),
            ("unowned-model", "IssueCode".to_owned()),
            ("unowned-model", "ScopedClient".to_owned()),
        ]
    );
}

#[test]
fn renaming_or_referencing_sql_entry_points_is_flagged() {
    assert_flags("use laravel::db::table as t;", &[("alias", "table as t")]);
    assert_flags("use laravel::db::{query as q, raw as r};", &[("alias", "query as q")]);
    assert_flags("let f = db::table;", &[("raw-sql", "let f = db::table;")]);
    assert_flags(
        "let f = laravel::db::query;",
        &[("raw-sql", "let f = laravel::db::query;")],
    );
    assert_quiet("let table = \"issues\"; let shown = format!(\"{table}\"); let query = table;");
}

#[test]
fn the_factory_exemption_holds_only_in_model_files() {
    let handler = "impl SneakyFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Issue> {
        create!(Issue { title: \"x\", .. })
    }
}";
    assert_eq!(
        rules_hit_in("src/http/handlers/sneaky.rs", handler),
        vec![
            ("create-literal", "create!(Issue { title: \"x\", .. })".to_owned()),
            ("owned-literal", "create!(Issue { title: \"x\", .. })".to_owned()),
        ]
    );
    let model_file = format!("#[model]\npub struct Sneaky {{\n    pub id: u64,\n}}\n{handler}");
    assert_eq!(
        rules_hit_in("src/modules/sneaky/models.rs", &model_file),
        Vec::<(&str, String)>::new()
    );
}

#[test]
fn cfg_attr_path_is_a_hidden_source() {
    assert_flags(
        "#[cfg_attr(test, path = \"elsewhere.rs\")]\nmod elsewhere;",
        &[("hidden-source", "cfg_attr(test, path")],
    );
}

// --- Fix round 4. ---

/// `RELATION_KINDS` is the framework's own list, read from the installed `laravel-rust-model-macros`
/// (the version in `Cargo.lock`): an upgrade that adds a relation kind fails here.
#[test]
fn relation_kinds_match_the_framework() {
    let source = fs::read_to_string(model_macros_dir().join("src/relation.rs")).unwrap();
    let file = parse("laravel-rust-model-macros/src/relation.rs", &source);
    #[derive(Default)]
    struct Kinds {
        inside: bool,
        found: BTreeSet<String>,
    }
    impl Visit<'_> for Kinds {
        fn visit_impl_item_fn(&mut self, item: &syn::ImplItemFn) {
            self.inside = item.sig.ident == "attribute";
            visit::visit_impl_item_fn(self, item);
            self.inside = false;
        }
        fn visit_lit_str(&mut self, literal: &syn::LitStr) {
            if self.inside {
                self.found.insert(literal.value());
            }
        }
    }
    let mut kinds = Kinds::default();
    kinds.visit_file(&file);

    assert_eq!(kinds.found.len(), 11, "{:?}", kinds.found);
    assert_eq!(
        kinds.found,
        RELATION_KINDS.iter().map(ToString::to_string).collect::<BTreeSet<_>>()
    );
}

#[test]
fn an_unowned_many_to_many_over_a_workspace_join_table_cannot_be_waived() {
    for user in [
        "#[model(table = \"users\")]\npub struct User {\n    pub id: u64,\n    #[belongs_to_many(table = \"workspace_members\")]\n    pub workspaces: BelongsToMany<Workspace>,\n}\n",
        "#[model(table = \"users\")]\npub struct User {\n    pub id: u64,\n    #[belongs_to_many]\n    pub workspaces: BelongsToMany<Workspace, WorkspaceMember>,\n}\n",
        "#[model(table = \"users\")]\npub struct User {\n    pub id: u64,\n    #[belongs_to_many]\n    pub labels: BelongsToMany<Workspace, IssueLabel>,\n}\n\n#[join_row(table = \"issue_labels\")]\npub struct IssueLabel {\n    pub issue_id: u64,\n}\n",
    ] {
        let rules = model_rules_with(user);
        assert!(rules.contains(&("unowned-pivot", "User")), "{rules:?}\n{user}");
    }

    let refused = std::panic::catch_unwind(|| allow_entry("src/models/user.rs :: unowned-pivot :: User :: please"));
    assert!(refused.is_err(), "the allow-list refuses to waive an owned join table");
}

#[test]
fn an_unowned_many_to_many_or_morph_needs_an_allow_list_entry() {
    let user = "#[model(table = \"users\")]\npub struct User {\n    pub id: u64,\n    #[belongs_to_many]\n    pub friends: BelongsToMany<Workspace>,\n    #[morph_to]\n    pub subject: MorphTo<Subject>,\n}\n";
    let violations = model_violations_with(user)
        .into_iter()
        .filter(|v| v.path == "src/models/extra.rs")
        .collect::<Vec<_>>();
    let found = violations
        .iter()
        .map(|v| (v.rule, v.subject.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        found,
        vec![
            ("unowned-relation", "User::friends"),
            ("unowned-relation", "User::subject")
        ]
    );

    let entries = [
        allow_entry("src/models/extra.rs :: unowned-relation :: friends :: a friendship table with no workspace"),
        allow_entry("src/models/extra.rs :: unowned-relation :: subject :: audited, loads only unowned variants"),
    ];
    let (unexplained, wrong) = judge(&violations, &entries, MODEL_RULES);
    assert!(unexplained.is_empty() && wrong.is_empty(), "{unexplained:?} {wrong:?}");
}

#[test]
fn the_doors_own_writes_are_not_flagged_and_its_operator_functions_stay_in_the_console() {
    assert_quiet(
        "let ws = CurrentWorkspace::create_workspace(user.id, &name, \"request\").await?;
let workspace = ws.update_workspace(input).await?;
let synced = ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id).sync(&ids).await?;
ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id).attach(&ids).await?;
ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id).attach_new(&ids).await?;
(ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)).detach(&ids).await?;
let issue = ws.restore(&issue).await?;
ws.force_delete(&issue).await?;",
    );
    for (source, line) in [
        (
            "let labels = ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id);\nlabels.sync(&ids).await?;",
            "labels.sync",
        ),
        ("relation.pivot(a, b).attach(&ids).await?;", "attach"),
        ("relation.attach_new(&ids).await?;", "attach_new"),
        ("ws.pivot(a, b, c).toggle(&ids).await?;", "toggle"),
        ("my_macro!(ws.pivot(a, b, c).sync(&ids));", "my_macro!"),
    ] {
        assert_flags(source, &[("pivot-write", line)]);
    }

    let console = "use crate::core::workspace::{add_member_as_operator, list_workspaces_for_operator};
async fn run() -> laravel::Result<()> {
    let all = list_workspaces_for_operator().await?;
    crate::core::workspace::add_member_as_operator(1, 2, OperatorRole::Member).await?;
    Ok(())
}
";
    assert_eq!(rules_hit_in("src/console/tools.rs", console), []);
    let elsewhere = rules_hit_in("src/http/handlers/tools.rs", console)
        .into_iter()
        .filter(|(rule, _)| *rule == "operator-only")
        .count();
    assert_eq!(elsewhere, 3, "the use and both calls");
    for source in [
        "use crate::core::workspace::add_member_as_operator as add;",
        "let f = crate::core::workspace::list_workspaces_for_operator;",
        "my_macro!(add_member_as_operator(1, 2, role));",
    ] {
        assert_flags(source, &[("operator-only", "operator")]);
    }
}

/// D105: only listener modules name the door's `EventScope` (or its `ReadQuery`), and nothing else
/// reaches into a listener module.
#[test]
fn only_listener_modules_open_an_event_scope() {
    let listener = "use crate::core::workspace::{EventScope, ReadQuery};
use crate::modules::issues::models::IssueActivity;
async fn mail(activity: &IssueActivity) -> laravel::Result<()> {
    let Some(scope) = EventScope::for_row(activity).await? else { return Ok(()) };
    let _ = scope.query::<IssueActivity>().count().await?;
    Ok(())
}
";
    assert_eq!(rules_hit_in("src/modules/issues/notify.rs", listener), []);
    for path in [
        "src/modules/issues/handlers.rs",
        "src/modules/issues/notify/mod.rs",
        "src/modules/notify.rs",
        "src/http/handlers/notify.rs",
        "src/modules/issues/mcp/notify.rs",
    ] {
        let hits = rules_hit_in(path, listener)
            .into_iter()
            .filter(|(rule, _)| *rule == "event-scope")
            .count();
        assert!(hits >= 2, "{path}: the use and the call, got {hits}");
    }
    for source in [
        "let scope = crate::core::workspace::EventScope::for_row(&row).await?;",
        "use crate::core::workspace::EventScope as Scope;",
        "fn take(query: ReadQuery<Issue>) {}",
        "my_macro!(EventScope::for_row(&row));",
        "crate::modules::issues::notify::scope_of(&row).await?;",
        "use crate::modules::issues::notify::{self};",
        "use crate::modules::issues::notify as n;",
        "use super::notify::*;",
    ] {
        assert_flags(source, &[("event-scope", "")]);
    }
    // `notify` as a plain name is not a module path.
    assert_quiet("for admin in notify { let _ = admin; }");
}

/// D106: only the listed modules open the door with no member behind it.
#[test]
fn only_the_listed_modules_open_the_system_door() {
    let source = "use crate::core::workspace::{CurrentWorkspace, EventScope};
async fn enqueue(scope: EventScope) -> laravel::Result<()> {
    let ws = CurrentWorkspace::for_system(scope);
    let _ = ws.workspace();
    Ok(())
}
";
    let system = |path: &str| {
        rules_hit_in(path, source)
            .into_iter()
            .filter(|(rule, _)| *rule == "system-door")
            .count()
    };
    assert_eq!(system("src/modules/telegram/notify.rs"), 0);
    for path in [
        "src/modules/issues/notify.rs",
        "src/modules/telegram/jobs.rs",
        "src/modules/issues/handlers.rs",
        "src/http/handlers/dashboard.rs",
        "src/console/workspaces.rs",
    ] {
        assert!(system(path) >= 1, "{path}");
    }
    for source in [
        "let ws = crate::core::workspace::CurrentWorkspace::for_system(scope);",
        "let open = CurrentWorkspace::for_system;",
        "my_macro!(CurrentWorkspace::for_system(scope));",
    ] {
        assert_flags(source, &[("system-door", "for_system")]);
    }
    for path in SYSTEM_DOOR_MODULES {
        assert!(is_listener_module(path), "{path} is not a listener module");
    }
    assert_eq!(
        SCOPE_MODULES,
        [
            "src/core/portal.rs",
            "src/modules/github/ingest.rs",
            "src/modules/support/intake.rs",
            "src/modules/changes/sync.rs"
        ],
        "a new entry is a ruling"
    );
    assert_eq!(SYSTEM_DOOR_MODULES.len(), 5, "a new entry is a ruling");
}

/// D105: the scope and its query expose reads only and keep their insides private: nothing turns
/// a scope into a door, or a query into a builder that writes or locks.
#[test]
fn an_event_scope_can_only_read() {
    let source = std::fs::read_to_string(root().join(DOOR)).expect("the door");
    let file = syn::parse_file(&source).expect("the door parses");
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for item in &file.items {
        match item {
            syn::Item::Struct(item) if EVENT_SCOPE_NAMES.contains(&item.ident.to_string().as_str()) => {
                assert!(
                    item.fields
                        .iter()
                        .all(|field| matches!(field.vis, syn::Visibility::Inherited)),
                    "`{}` has a public field",
                    item.ident
                );
            }
            syn::Item::Impl(item) => {
                let syn::Type::Path(self_type) = &*item.self_ty else {
                    continue;
                };
                let Some(name) = last_ident(&self_type.path) else {
                    continue;
                };
                if !EVENT_SCOPE_NAMES.contains(&name.as_str()) {
                    continue;
                }
                assert!(item.trait_.is_none(), "`{name}` implements a trait");
                for member in &item.items {
                    if let syn::ImplItem::Fn(function) = member {
                        found
                            .entry(name.clone())
                            .or_default()
                            .push(function.sig.ident.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    let sorted = |list: &[&str]| {
        let mut list = list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        list.sort();
        list
    };
    for list in found.values_mut() {
        list.sort();
    }
    assert_eq!(found.get("EventScope"), Some(&sorted(EVENT_SCOPE_METHODS)));
    assert_eq!(found.get("ReadQuery"), Some(&sorted(READ_QUERY_METHODS)));
}

#[test]
fn whatever_the_console_module_reexports_or_wraps_stays_in_the_console() {
    let reexport = "pub(crate) use crate::core::workspace::add_member_as_operator as add_member;
pub(crate) async fn add(workspace: u64, user: u64) -> laravel::Result<()> {
    Ok(())
}
";
    assert_eq!(rules_hit_in("src/console/mod.rs", reexport), []);
    for source in [
        "use crate::console::add_member;",
        "use crate::console::{self, add};",
        "use super::super::console::add;",
        "use crate::console;",
        "use crate::console as c;",
        "use crate::{console, models};",
        "crate::console::add(workspace, user).await?;",
        "let f = super::console::add_member;",
        "tokio::try_join!(crate::console::add(workspace, user));",
    ] {
        assert_flags(source, &[("console-module", "console")]);
    }
    assert_eq!(rules_hit_in("src/lib.rs", "mod console;\npub mod core;\n"), []);
    for (root, source) in [
        ("src/lib.rs", "mod console;\npub(crate) use console::add;\n"),
        ("src/lib.rs", "pub mod console;\n"),
        ("src/lib.rs", "pub(crate) mod console;\n"),
        ("src/main.rs", "mod console;\nfn main() { console::add(); }\n"),
        ("src/http/handlers/x.rs", "mod console;\n"),
    ] {
        let hits = rules_hit_in(root, source);
        assert!(
            hits.iter().any(|(rule, _)| *rule == "console-module"),
            "{root}: {source}: {hits:?}"
        );
    }
}

/// The operator functions take an `Operator`, whose only constructor takes the `Console` the
/// framework hands a command. The application cannot build a `Console` unless it depends on the
/// framework's console crate directly, which would expose the internal constructors.
#[test]
fn the_application_cannot_construct_a_console() {
    let manifest = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    assert_eq!(
        framework_crates_beyond_the_facade(&manifest),
        Vec::<String>::new(),
        "src/ may depend on the framework only through `laravel-rust`, whose `laravel::console` keeps \
         the `Console` constructors internal"
    );

    for (manifest, expected) in [
        ("[dependencies]\nlaravel-rust = \"0.3\"\nserde = \"1\"\n", vec![]),
        (
            "[dependencies]\nlaravel-rust-console = \"0.3\"\n",
            vec!["laravel-rust-console"],
        ),
        (
            "[dependencies]\nconsole = { package = \"laravel-rust-console\", version = \"0.3\" }\n",
            vec!["laravel-rust-console"],
        ),
        (
            "[dependencies.console]\npackage = \"laravel-rust-console\"\nversion = \"0.3\"\n",
            vec!["laravel-rust-console"],
        ),
        (
            "[target.'cfg(unix)'.dependencies]\nlaravel-rust-console = \"0.3\"\n",
            vec!["laravel-rust-console"],
        ),
        (
            "[target.'cfg(unix)'.dependencies.console]\npackage = \"laravel-rust-console\"\n",
            vec!["laravel-rust-console"],
        ),
        (
            "[dev-dependencies]\nlaravel_console = { package = \"laravel-rust-console\" }\n",
            vec![],
        ),
    ] {
        assert_eq!(framework_crates_beyond_the_facade(manifest), expected, "{manifest}");
    }
}

/// The framework crates a manifest's normal dependencies (`[dependencies]`, `[dependencies.<name>]`,
/// and their `[target.*.]` forms) name besides `laravel-rust`, by package (`package = ..` wins
/// over the key). Dev- and build-dependencies are not the application's.
fn framework_crates_beyond_the_facade(manifest: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut section: Option<(bool, Option<String>)> = None;
    let mut keyed_package: Option<String> = None;
    let flush = |section: &Option<(bool, Option<String>)>, package: &mut Option<String>, found: &mut Vec<String>| {
        if let Some((true, Some(key))) = section {
            found.push(package.take().unwrap_or_else(|| key.clone()));
        }
        *package = None;
    };
    for line in manifest.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            flush(&section, &mut keyed_package, &mut found);
            let header = header.trim();
            let tail = header
                .strip_prefix("target.")
                .and_then(|rest| rest.find(".dependencies").map(|at| &rest[at + 1..]))
                .unwrap_or(header);
            section = if tail == "dependencies" {
                Some((true, None))
            } else {
                tail.strip_prefix("dependencies.")
                    .map(|name| (true, Some(name.trim_matches('"').to_owned())))
                    .or(Some((false, None)))
            };
            continue;
        }
        let Some((in_dependencies, keyed)) = &section else {
            continue;
        };
        if !in_dependencies || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let package = value
            .split("package")
            .nth(1)
            .and_then(|rest| rest.split('"').nth(1))
            .map(str::to_owned);
        match keyed {
            Some(_) if key.trim() == "package" => keyed_package = value.split('"').nth(1).map(str::to_owned),
            Some(_) => {}
            None => found.push(package.unwrap_or_else(|| key.trim().trim_matches('"').to_owned())),
        }
    }
    flush(&section, &mut keyed_package, &mut found);
    found.retain(|name| (name.starts_with("laravel-rust-") || name.starts_with("laravel_")) && name != "laravel-rust");
    found
}

#[test]
fn the_frameworks_command_runners_stay_out_of_src() {
    for (source, line) in [
        ("use laravel::testing::prelude::*;", "use laravel::testing"),
        ("use laravel::{prelude::*, testing};", "use laravel::{"),
        ("use laravel::*;", "use laravel::*"),
        ("use laravel as framework;", "use laravel as"),
        ("extern crate laravel as framework;", "extern crate"),
        ("let result = laravel::testing::TestCommand::new;", "laravel::testing"),
        ("app.command_args([\"user:create\"]).await;", "command_args"),
        ("fn run(app: &impl MakesConsoleRequests) {}", "MakesConsoleRequests"),
        ("tokio::join!(laravel::testing::prelude::json!({}));", "tokio::join!"),
        ("my_macro!(app.command_args(args));", "my_macro!"),
    ] {
        assert_flags(source, &[("testing-facade", line)]);
    }
    for (source, line) in [
        ("use laravel::schedule::Schedule;", "use laravel::schedule"),
        (
            "fn tasks(schedule: &mut Schedule) { schedule.command(\"user:create\"); }",
            "Schedule",
        ),
    ] {
        assert_flags(source, &[("command-runner", line)]);
    }
    assert_eq!(
        rules_hit_in(
            "src/console/mod.rs",
            "use laravel::schedule::{self, Schedule};\n#[schedule::tasks]\nfn schedule(schedule: &mut Schedule) { schedule.command(\"inspire\").hourly(); }\n"
        ),
        []
    );
    assert_quiet("let configured = crate::testing::configure();");
}

#[test]
fn join_rows_are_pure_join_tables() {
    let root = root();
    let schema = schema(root);
    assert_eq!(join_row_violations(&sources(root), &schema), Vec::<String>::new());

    let mut sources = sources(root);
    sources.insert(
        "src/models/extra.rs".into(),
        "#[model(table = \"team_members\")]\npub struct TeamMemberRow { pub id: u64, pub team_id: u64, pub user_id: u64 }\n\
         impl JoinRow for TeamMemberRow { const JOINED: [&'static str; 2] = [TeamMemberRow::team_id.name(), TeamMemberRow::user_id.name()]; }\n\
         #[model(table = \"project_teams\")]\npub struct ProjectTeamRow { pub id: u64, pub project_id: u64, pub team_id: u64 }\n\
         impl JoinRow for ProjectTeamRow { const JOINED: [&'static str; 2] = [ProjectTeamRow::project_id.name(), ProjectTeamRow::id.name()]; }\n\
         impl JoinRow for Issue {}\nimpl JoinRow for Nowhere {}\n".into(),
    );
    assert_eq!(
        join_row_violations(&sources, &schema),
        [
            "Issue (issues): no unique key over exactly two foreign-key columns".to_owned(),
            "Nowhere: not a `#[model]` with a table in the schema".to_owned(),
            "ProjectTeamRow (project_teams): `JOINED` is {\"id\", \"project_id\"}, the unique pair is [\"project_id\", \"team_id\"]".to_owned(),
        ]
    );
}

/// The door's cross-workspace functions (invitation by token, inbox, discovery, joining) read and
/// write owned rows and the tenant root without a door; written by hand anywhere else, each step
/// is flagged.
#[test]
fn the_cross_workspace_invitation_reads_cannot_be_imitated() {
    for (source, rule, line) in [
        (
            "let invitation = WorkspaceInvitation::first_where(WorkspaceInvitation::token.eq(token)).await?;",
            "query-entry",
            "WorkspaceInvitation::first_where",
        ),
        (
            "let pending = WorkspaceInvitation::query().filter(WorkspaceInvitation::email.eq(email)).get().await?;",
            "query-entry",
            "WorkspaceInvitation::query",
        ),
        (
            "let requests = WorkspaceJoinRequest::query().get().await?;",
            "query-entry",
            "WorkspaceJoinRequest::query",
        ),
        (
            "create!(WorkspaceMember { workspace_id: id, user_id: me, role: \"admin\" }).await?;",
            "create-literal",
            "create!(WorkspaceMember",
        ),
        (
            "let found = Workspace::query().filter(Workspace::join_policy.eq(\"open\")).get().await?;",
            "tenant-root",
            "Workspace::query",
        ),
        (
            "update!(invitation { accepted_at: laravel::now() }).await?;",
            "owned-update",
            "update!(invitation",
        ),
    ] {
        assert_flags(source, &[(rule, line)]);
    }
}

#[test]
fn pivot_writes_are_flagged_on_any_receiver() {
    for (source, line) in [
        ("issue.labels().attach(&ids).await?;", "attach"),
        ("issue.labels().attach_missing(&ids).await?;", "attach_missing"),
        ("user.workspaces().detach(&ids).await?;", "detach"),
        ("relation.sync(&ids).await?;", "sync"),
        ("relation.toggle(&ids).await?;", "toggle"),
        ("relation.update_join_row(&id, values).await?;", "update_join_row"),
        (
            "relation.sync_without_detaching(&ids).await?;",
            "sync_without_detaching",
        ),
    ] {
        assert_flags(source, &[("pivot-write", line)]);
    }
}

#[test]
fn an_unowned_create_must_not_write_a_join_row() {
    let user = "#[model(table = \"users\")]\npub struct User {\n    pub id: u64,\n    #[belongs_to_many]\n    pub workspaces: BelongsToMany<Workspace>,\n}\n";
    let hits = rules_hit_with(
        user,
        "let user = create!(User { name: \"a\", workspaces: [Workspace { name: \"x\" }] }).await?;",
    );
    assert!(hits.iter().any(|(rule, _)| *rule == "create-literal"), "{hits:?}");
}

#[test]
fn excluded_table_models_with_many_to_many_or_morph_are_refused() {
    let client = "#[model(table = \"oauth_clients\")]\npub struct Odd {\n    pub id: u64,\n    #[morph_to]\n    pub subject: MorphTo<Subject>,\n}\n";
    assert!(model_rules_with(client).contains(&("unowned-model", "Odd")));
}

#[test]
fn an_uncalled_imported_sql_entry_point_is_flagged() {
    assert_flags(
        "use laravel::db::table;\nlet t = table;\nlet rows = t(\"issues\");",
        &[("raw-sql", "let t = table;")],
    );
    assert_quiet("let table = \"users\";\nlet shown = table;");
}

#[test]
fn a_call_whose_callee_is_a_call_is_handled() {
    assert_flags("let rows = make()(db::table);", &[("raw-sql", "make()(db::table)")]);
    assert_quiet("let value = make()(x);");
}

#[test]
fn renaming_the_builder_is_flagged() {
    assert_flags(
        "use laravel::db::Builder as B;\nlet q = B::new(on, source);",
        &[("alias", "Builder as B")],
    );
}

#[test]
fn joins_are_told_from_string_and_path_joins_by_arity() {
    assert_quiet(
        "let line = parts.join(separator);\nlet file = path.join(name);\nlet words = words.join(\" \");\nlet q = ws.query::<Issue>().join(\"users\", on);",
    );
    assert_flags(
        "let q = db::table(\"users\").join(source, on);",
        &[("raw-sql", "join(source, on)")],
    );
    assert_flags(
        "let q = db::table(\"users\").cross_join(source);",
        &[("raw-sql", "cross_join(source)")],
    );
}

// --- The door's update path: every other write to an existing owned row is flagged. ---

#[test]
fn writes_to_existing_owned_rows_outside_the_door_are_flagged() {
    for (source, line) in [
        (
            "async fn f(mut issue: Issue) { update!(issue { title: \"x\" }).await; }",
            "update!(issue",
        ),
        (
            "let n = update!(\n    ws.query::<Issue>().filter(Issue::id.eq(id)) {\n        title: \"x\",\n    }\n)\n.await?;",
            "let n = update!(",
        ),
        (
            "let n = update!(Issue::query() { title: \"x\" }).await?;",
            "update!(Issue::query()",
        ),
        ("let n = update!(row { title: \"x\" }).await?;", "update!(row"),
        (
            "async fn f(mut issue: Issue) { issue.update().title(\"x\").await; }",
            "issue.update()",
        ),
        (
            "let n = ws\n    .query::<Issue>()\n    .update()\n    .title(\"x\")\n    .await?;",
            ".update()",
        ),
        (
            "let n = issue.update_values(values! { title: \"x\" }).await?;",
            "update_values",
        ),
        (
            "let n = issue.increment(Issue::priority, 1).await?;",
            "issue.increment(",
        ),
        (
            "let n = ws.query::<Team>().decrement(Team::issue_counter, 1).await?;",
            "decrement(",
        ),
        (
            "let n = ws.query::<Issue>().filter(Issue::id.eq(id)).delete().await?;",
            ".delete()",
        ),
        ("issue.delete_quietly().await?;", "delete_quietly"),
        ("dbg!(issue.update().title(\"x\"));", "dbg!(issue.update()"),
        ("dbg!(update!(issue { title: \"x\" }));", "dbg!(update!(issue"),
    ] {
        assert_flags(source, &[("owned-update", line)]);
    }
}

#[test]
fn writes_to_unowned_rows_and_the_door_paths_are_not_flagged() {
    assert_quiet(
        "let claimed = update!(
    AuthCode::query().filter(AuthCode::id.eq(code.id) & AuthCode::used_at.is_null()) {
        used_at: laravel::now(),
    }
)
.await?;
let mut user = User::find_or_fail(id).await?;
update!(user { name: \"x\" }).await?;
let n = crate::oauth::models::AccessToken::query().update().revoked_at(now).await?;
let issue = ws.update(&issue, |changes| changes.title(\"x\")).await?;
let number = ws.increment(&team, Team::issue_counter).await?;
let soft = ws.update(&issue, |changes| changes.deleted_at(laravel::now())).await?;",
    );
    assert_quiet(
        "async fn show(Authenticated(mut user): Authenticated<User>) { update!(user { name: \"x\" }).await; }",
    );
    assert_quiet(
        "async fn revoke(mut token: AccessToken) { token.update().revoked_at(now).await; token.delete().await; }",
    );
}

#[test]
fn shorthand_pivot_fields_in_create_bodies_are_refused() {
    let user = "#[model(table = \"users\")]\npub struct User {\n    pub id: u64,\n    #[belongs_to_many]\n    pub workspaces: BelongsToMany<Workspace>,\n}\n";
    let hits = rules_hit_with(user, "let user = create!(User { name, workspaces }).await?;");
    assert!(hits.iter().any(|(rule, _)| *rule == "create-literal"), "{hits:?}");
}

#[test]
fn the_callee_exemption_holds_only_for_a_path_callee() {
    assert_flags(
        "let rows = (if c { db::table } else { db::table })(name);",
        &[("raw-sql", "if c { db::table }")],
    );
    assert_flags("let rows = (|| db::table)()(x);", &[("raw-sql", "(|| db::table)")]);
    assert_quiet("let rows = (db::table)(\"users\");");
}

#[test]
fn an_unowned_many_to_many_to_an_owned_target_cannot_be_waived() {
    let user = "#[model(table = \"users\")]\npub struct User {\n    pub id: u64,\n    #[belongs_to_many]\n    pub issues: BelongsToMany<Issue>,\n}\n";
    assert!(model_rules_with(user).contains(&("unowned-pivot", "User")));
}

// --- Door update, fix round 1. ---

#[test]
fn path_form_row_writes_and_update_plumbing_are_flagged() {
    for (source, rule, line) in [
        (
            "let n = Builder::update(&ws.query::<Issue>()).team_id(b_team).await?;",
            "owned-update",
            "Builder::update(",
        ),
        (
            "let n = <Builder<_>>::increment(&q, Issue::priority, 1).await?;",
            "owned-update",
            "<Builder<_>>::increment(",
        ),
        ("let f = Builder::delete;", "owned-update", "let f = Builder::delete;"),
        (
            "let n = laravel::model::save(&issue).await?;",
            "owned-update",
            "laravel::model::save(",
        ),
        (
            "let b = UpdateBuilder::new(&mut issue);",
            "plumbing",
            "UpdateBuilder::new",
        ),
        (
            "let b: MassUpdateBuilder<Issue> = todo!();",
            "plumbing",
            "MassUpdateBuilder",
        ),
        ("let u: Updates<Issue> = todo!();", "plumbing", "Updates<Issue>"),
        (
            "let n = json!(Builder::update(&q));",
            "owned-update",
            "Builder::update(&q)",
        ),
    ] {
        assert_flags(source, &[(rule, line)]);
    }
    assert_quiet(
        "use crate::http::handlers::issues;
route.put(\"/issues/{id}\", issues::update);
route.delete(\"/issues/{id}\", crate::http::handlers::issues::destroy);
let issue = ws.update(&issue, input).await?;
let n = AuthCode::query().filter(AuthCode::id.eq(id)).update().used_at(now).await?;",
    );
}

#[test]
fn reloading_or_forging_owned_rows_is_flagged() {
    for (source, rule, line) in [
        ("issue.refresh().await?;", "owned-reload", "issue.refresh()"),
        ("let other = issue.fresh().await?;", "owned-reload", "issue.fresh()"),
        (
            "let b = Issue { id: b_id, ..own.clone() }.fresh().await?;",
            "owned-literal",
            "Issue { id: b_id",
        ),
        (
            "let b = crate::modules::issues::models::Issue { id: b_id, ..own };",
            "owned-literal",
            "models::Issue { id",
        ),
        ("issue.id = input.id;", "owned-literal", "issue.id = input.id;"),
        (
            "let rows = vec![Issue { id: 1, ..own }];",
            "owned-literal",
            "vec![Issue { id: 1",
        ),
    ] {
        assert_flags(source, &[(rule, line)]);
    }
    assert_quiet(
        "async fn f(mut user: User, token: AccessToken) {
    user.refresh().await;
    let again = token.fresh().await;
    let Issue { id, .. } = issue;
    let point = Point { id: 1 };
}",
    );
}

#[test]
fn pattern_bindings_are_unknown_unless_resolved_precisely() {
    for source in [
        "let row = AccessToken::first_where(c).await?;\nfor row in ws.query::<Issue>().get().await? {\n    update!(row { team_id: other }).await?;\n}",
        "let row = AccessToken::first_where(c).await?;\nif let Some(row) = maybe {\n    update!(row { team_id: other }).await?;\n}",
        "let row = AccessToken::first_where(c).await?;\nwhile let Some(row) = next() {\n    update!(row { team_id: other }).await?;\n}",
        "let row = AccessToken::first_where(c).await?;\nmatch maybe {\n    Some(row) => { update!(row { team_id: other }).await?; }\n    None => {}\n}",
        "let row = AccessToken::first_where(c).await?;\nlet (row, _) = pair;\nupdate!(row { team_id: other }).await?;",
        "let row = AccessToken::first_where(c).await?;\nlet Pair { row, .. } = pair;\nupdate!(row { team_id: other }).await?;",
        "let row = AccessToken::first_where(c).await?;\nlet apply = |row| update!(row { team_id: other });",
        "let row = AccessToken::first_where(c).await?;\n{\n    let row = other_thing();\n    update!(row { team_id: other }).await?;\n}",
    ] {
        assert_flags(source, &[("owned-update", "update!(row")]);
    }
    assert_quiet(
        "let row = AccessToken::first_where(c).await?;\n{\n    let unrelated = 1;\n}\nupdate!(row { revoked_at: now }).await?;",
    );
}

#[test]
fn an_update_target_is_followed_through_evident_types_and_fails_closed_otherwise() {
    let extra = "pub struct ResetCheck { pub user: crate::models::User, hash: String }
pub struct IssueCarrier { pub issue: crate::modules::issues::models::Issue }
pub async fn find_user(id: u64) -> laravel::Result<Option<crate::models::User>> { todo!() }
pub async fn find_issue(id: u64) -> laravel::Result<Option<crate::modules::issues::models::Issue>> { todo!() }
";
    let updates = |body: &str| {
        rules_hit_with(extra, body)
            .into_iter()
            .filter(|(rule, _)| *rule == "owned-update")
            .count()
    };
    let forms = [
        "let mut {x}: {M} = checked.{x}.clone();\nupdate!({x} { name: n }).await?;",
        "let check: {C} = load();\nlet mut {x} = check.{x}.clone();\nupdate!({x} { name: n }).await?;",
        "let mut {x} = crate::models::extra::{f}(id).await?.unwrap();\nupdate!({x} { name: n }).await?;",
        "let mut {x} = request.user::<{M}>().await?.unwrap();\nupdate!({x} { name: n }).await?;",
        "async fn h(mut {x}: {M}) {\n    update!({x} { name: n }).await;\n}",
        "async fn h(auth: Auth<{M}>) {\n    let Some(mut {x}) = auth.user().await.unwrap() else { return };\n    update!({x} { name: n }).await;\n}",
    ];
    for form in forms {
        let unowned = form
            .replace("{x}", "user")
            .replace("{M}", "User")
            .replace("{C}", "ResetCheck")
            .replace("{f}", "find_user");
        let owned = form
            .replace("{x}", "issue")
            .replace("{M}", "Issue")
            .replace("{C}", "IssueCarrier")
            .replace("{f}", "find_issue");
        assert_eq!(updates(&unowned), 0, "in:\n{unowned}");
        assert_eq!(updates(&owned), 1, "in:\n{owned}");
    }

    // Not evident: an unknown origin, or the carrier itself, is never trusted.
    assert_eq!(
        updates("let mut user = checked.user.clone();\nupdate!(user { name: n }).await?;"),
        1
    );
    assert_eq!(
        updates("let check: ResetCheck = load();\nupdate!(check { hash: h }).await?;"),
        1
    );
}

#[test]
fn a_raw_statement_write_is_judged_by_its_tables() {
    assert_quiet("let n = db::query!(\"DELETE FROM password_reset_tokens WHERE email = {email}\").delete().await?;");
    let hits = rules_hit("let n = db::query!(\"DELETE FROM issues WHERE id = {id}\").delete().await?;");
    assert_eq!(
        hits.iter().map(|(rule, _)| *rule).collect::<Vec<_>>(),
        ["raw-sql"],
        "{hits:?}"
    );
}

#[test]
fn the_tenant_root_is_reached_only_through_the_door() {
    for (source, line) in [
        ("let w = Workspace::find(id).await?;", "Workspace::find"),
        (
            "let w = Workspace::query().filter(Workspace::slug.eq(slug)).first().await?;",
            "Workspace::query",
        ),
        (
            "let w = Workspace::first_where(Workspace::id.eq(input)).await?;",
            "Workspace::first_where",
        ),
        (
            "let w = crate::modules::workspaces::models::Workspace::all().await?;",
            "Workspace::all",
        ),
    ] {
        assert_flags(source, &[("tenant-root", line)]);
    }
    assert_flags(
        "let n = update!(Workspace::query().filter(Workspace::id.eq(input)) { owner_user_id: me }).await?;",
        &[("owned-update", "update!(Workspace::query()")],
    );
    assert_flags(
        "let w = create!(Workspace { name: \"x\", slug: \"x\" }).await?;",
        &[("create-literal", "create!(Workspace")],
    );
    assert_quiet(
        "let door = CurrentWorkspace::for_member_by_slug(&slug, user.id).await?;\nlet slug = &door.workspace().slug;",
    );
}

/// The rule of each model-level violation for the real sources plus `extra` in `src/models/extra.rs`,
/// as `(rule, model)`.
fn model_rules_with(extra: &str) -> Vec<(&'static str, &'static str)> {
    model_violations_with(extra)
        .into_iter()
        .filter(|v| v.path == "src/models/extra.rs")
        .map(|v| (v.rule, &*v.subject.split("::").next().unwrap().to_owned().leak()))
        .collect()
}

fn model_violations_with(extra: &str) -> Vec<Violation> {
    let root = root();
    let mut sources = sources(root);
    sources.insert("src/models/extra.rs".into(), extra.into());
    unowned_models(&sources, &schema(root))
}

/// `rules_hit` with `extra` added to the crate as `src/models/extra.rs`.
fn rules_hit_with(extra: &str, body: &str) -> Vec<(&'static str, String)> {
    let root = root();
    let mut sources = sources(root);
    sources.insert("src/models/extra.rs".into(), extra.into());
    let world = World::new(&sources, &schema(root));
    let source = format!("fn synthetic() {{\n{body}\n}}\n");
    scan("src/http/handlers/synthetic.rs", &source, &world)
        .into_iter()
        .map(|v| (v.rule, v.text))
        .collect()
}

/// The installed `laravel-rust-model-macros`, at the version `Cargo.lock` resolves.
fn model_macros_dir() -> PathBuf {
    let lock = fs::read_to_string(root().join("Cargo.lock")).unwrap();
    let version = lock
        .split("[[package]]")
        .find(|package| package.contains("name = \"laravel-rust-model-macros\""))
        .and_then(|package| package.lines().find_map(|line| line.strip_prefix("version = \"")))
        .map(|version| version.trim_end_matches('"').to_owned())
        .expect("Cargo.lock names laravel-rust-model-macros");
    let cargo_home = std::env::var_os("CARGO_HOME").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .unwrap(),
        )
        .join(".cargo")
    });
    let registry = cargo_home.join("registry/src");
    fs::read_dir(&registry)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", registry.display()))
        .map(|entry| {
            entry
                .unwrap()
                .path()
                .join(format!("laravel-rust-model-macros-{version}"))
        })
        .find(|dir| dir.is_dir())
        .unwrap_or_else(|| panic!("laravel-rust-model-macros {version} is not in {}", registry.display()))
}

/// The rules a synthetic file at `path` trips, as `(rule, flagged line)`, sorted.
fn rules_hit_in(path: &str, source: &str) -> Vec<(&'static str, String)> {
    let root = root();
    let world = World::new(&sources(root), &schema(root));
    let mut hits = scan(path, source, &world)
        .into_iter()
        .map(|v| (v.rule, v.text))
        .collect::<Vec<_>>();
    hits.sort();
    hits.dedup();
    hits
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
    /// The models `classification` lists as not owned by a workspace: the only `create!` targets.
    unowned: BTreeSet<String>,
    /// Models whose every row is one tenant (`Workspace`): no access outside the door.
    tenant_roots: BTreeSet<String>,
    /// Model -> its many-to-many and morph fields, which a `create!` body may not set.
    pivot_fields: BTreeMap<String, BTreeSet<String>>,
    /// Owned model name -> its column fields, whose constants (`Issue::title`) may appear anywhere.
    columns: BTreeMap<String, BTreeSet<String>>,
    /// `(Owner, relation)` for relationship fields whose target is owned, and each target.
    relations: BTreeMap<(String, String), String>,
    /// Tables with `workspace_id`, and every table with a foreign key into one, transitively.
    workspace_tables: BTreeSet<String>,
    /// `(struct, field)` -> the model the field holds (`CheckedToken.user` -> `User`).
    fields: BTreeMap<(String, String), String>,
    /// The structs in `fields`, which a binding may hold on the way to a model.
    carriers: BTreeSet<String>,
    /// A free function of the crate -> the model or carrier its return type names.
    returns: BTreeMap<String, String>,
}

impl World {
    fn new(sources: &BTreeMap<String, String>, schema: &serde_json::Value) -> Self {
        let owned = owned_models(sources);
        let relations = relations_to(&owned, sources);
        let columns = models(sources)
            .into_iter()
            .filter(|model| owned.contains_key(&model.name) || classification().2.contains_key(&model.name))
            .map(|model| (model.name, model.columns))
            .collect();
        let model_names = owned
            .keys()
            .cloned()
            .chain(classification().1.into_keys())
            .chain(classification().2.into_keys())
            .collect::<BTreeSet<_>>();
        let (fields, returns) = type_facts(sources, &model_names);
        Self {
            carriers: fields.keys().map(|(owner, _)| owner.clone()).collect(),
            fields,
            returns,
            unowned: classification().1.into_keys().collect(),
            tenant_roots: classification().2.into_keys().collect(),
            // Merged by name: two models with one name share their refusals (the stricter side)...
            pivot_fields: models(sources).into_iter().fold(BTreeMap::new(), |mut fields, model| {
                let entry: &mut BTreeSet<String> = fields.entry(model.name).or_default();
                entry.extend(
                    model
                        .relations
                        .iter()
                        .filter(|relation| relation.writes_join_rows() || relation.is_morph())
                        .map(|relation| relation.field.clone()),
                );
                fields
            }),
            columns,
            relations,
            // An owned model's table is a workspace table even when the schema cannot tell (a
            // polymorphic owner with no foreign key: `media`, `plans`, `github_links`).
            workspace_tables: workspace_tables(schema)
                .into_iter()
                .chain(owned.values().cloned())
                .collect(),
            owned,
        }
    }

    fn relation_names(&self) -> BTreeSet<&str> {
        self.relations.keys().map(|(_, relation)| relation.as_str()).collect()
    }

    fn is_column(&self, model: &str, name: &str) -> bool {
        self.columns.get(model).is_some_and(|columns| columns.contains(name))
    }
}

/// What the declarations say about where models travel: each struct field whose type names a model,
/// and each free function's return type when it names a model or one of those structs. A name
/// declared twice with different answers resolves to nothing.
#[allow(clippy::type_complexity)]
fn type_facts(
    sources: &BTreeMap<String, String>,
    models: &BTreeSet<String>,
) -> (BTreeMap<(String, String), String>, BTreeMap<String, String>) {
    fn merge<K: Ord>(map: &mut BTreeMap<K, Option<String>>, key: K, value: Option<String>) {
        let entry = map.entry(key).or_insert_with(|| value.clone());
        if *entry != value {
            *entry = None;
        }
    }
    struct Structs<'a> {
        models: &'a BTreeSet<String>,
        fields: BTreeMap<(String, String), Option<String>>,
    }
    impl Visit<'_> for Structs<'_> {
        fn visit_item_struct(&mut self, item: &syn::ItemStruct) {
            for field in &item.fields {
                if let Some(name) = &field.ident {
                    let model = named_type(&field.ty, &|name| self.models.contains(name));
                    merge(&mut self.fields, (item.ident.to_string(), name.to_string()), model);
                }
            }
            visit::visit_item_struct(self, item);
        }
    }
    struct Returns<'a> {
        known: &'a dyn Fn(&str) -> bool,
        returns: BTreeMap<String, Option<String>>,
    }
    impl Visit<'_> for Returns<'_> {
        fn visit_item_fn(&mut self, item: &syn::ItemFn) {
            let model = match &item.sig.output {
                syn::ReturnType::Type(_, ty) => named_type(ty, self.known),
                syn::ReturnType::Default => None,
            };
            merge(&mut self.returns, item.sig.ident.to_string(), model);
            visit::visit_item_fn(self, item);
        }
    }

    let files = sources
        .iter()
        .map(|(path, source)| parse(path, source))
        .collect::<Vec<_>>();
    let mut structs = Structs {
        models,
        fields: BTreeMap::new(),
    };
    for file in &files {
        structs.visit_file(file);
    }
    let fields = structs
        .fields
        .into_iter()
        .filter_map(|(key, model)| Some((key, model?)))
        .collect::<BTreeMap<_, _>>();
    let carriers = fields.keys().map(|(owner, _)| owner.as_str()).collect::<BTreeSet<_>>();
    let known = |name: &str| models.contains(name) || carriers.contains(name);
    let mut returns = Returns {
        known: &known,
        returns: BTreeMap::new(),
    };
    for file in &files {
        returns.visit_file(file);
    }
    let returns = returns
        .returns
        .into_iter()
        .filter_map(|(name, model)| Some((name, model?)))
        .collect();
    (fields, returns)
}

/// The first name `known` accepts in a type: the type itself or, failing that, one of its generic
/// arguments at any depth (`Authenticated<User>`, `Result<Option<User>, E>`).
fn named_type(ty: &syn::Type, known: &dyn Fn(&str) -> bool) -> Option<String> {
    match ty {
        syn::Type::Path(path) => {
            let last = path.path.segments.last()?;
            let name = last.ident.to_string();
            if known(&name) {
                return Some(name);
            }
            match &last.arguments {
                syn::PathArguments::AngleBracketed(args) => args.args.iter().find_map(|arg| match arg {
                    syn::GenericArgument::Type(inner) => named_type(inner, known),
                    _ => None,
                }),
                _ => None,
            }
        }
        syn::Type::Reference(reference) => named_type(&reference.elem, known),
        syn::Type::Paren(inner) => named_type(&inner.elem, known),
        syn::Type::Group(inner) => named_type(&inner.elem, known),
        _ => None,
    }
}

/// `x.pivot(owner, id, related)`: the door's join rows, whose writes check both ends.
fn is_door_pivot(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::MethodCall(call) => call.method == "pivot" && call.args.len() == 3,
        syn::Expr::Paren(inner) => is_door_pivot(&inner.expr),
        syn::Expr::Group(inner) => is_door_pivot(&inner.expr),
        _ => false,
    }
}

/// Whether a method chain starts at a `query!`/`raw!` statement, whose tables the SQL rule checks.
fn rooted_at_sql_macro(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::MethodCall(call) => rooted_at_sql_macro(&call.receiver),
        syn::Expr::Await(inner) => rooted_at_sql_macro(&inner.base),
        syn::Expr::Try(inner) => rooted_at_sql_macro(&inner.expr),
        syn::Expr::Paren(inner) => rooted_at_sql_macro(&inner.expr),
        syn::Expr::Group(inner) => rooted_at_sql_macro(&inner.expr),
        syn::Expr::Macro(mac) => matches!(last_ident(&mac.mac.path).as_deref(), Some("query" | "raw")),
        _ => false,
    }
}

struct ModelStruct {
    name: String,
    table: String,
    path: String,
    line: usize,
    /// The fields that are columns (not relationships).
    columns: BTreeSet<String>,
    /// `(field, target model)` for each relationship field.
    relations: Vec<RelationField>,
}

/// A relationship field of a `#[model]`.
struct RelationField {
    field: String,
    kind: String,
    /// The related model (`Team` in `BelongsTo<Team>`), or the morph enum.
    target: String,
    /// The join-row type, the second generic argument of a many-to-many field.
    join_row: Option<String>,
    /// The attribute's `table = ".."` option.
    table: Option<String>,
}

impl RelationField {
    fn of(field: &syn::Field) -> Option<Self> {
        let (kind, attr) = field.attrs.iter().find_map(|attr| {
            let kind = last_ident(attr.path())?;
            RELATION_KINDS.contains(&kind.as_str()).then_some((kind, attr))
        })?;
        let table = match &attr.meta {
            syn::Meta::List(list) => declared_table(list.tokens.clone()),
            _ => None,
        };
        Some(Self {
            field: field.ident.as_ref()?.to_string(),
            kind,
            target: innermost_type(&field.ty)?,
            join_row: generic_argument(&field.ty, 1),
            table,
        })
    }

    fn writes_join_rows(&self) -> bool {
        PIVOT_KINDS.contains(&self.kind.as_str())
    }

    fn is_morph(&self) -> bool {
        MORPH_KINDS.contains(&self.kind.as_str())
    }
}

/// The last segment of the `index`th generic argument of a type's last segment.
fn generic_argument(ty: &syn::Type, index: usize) -> Option<String> {
    let syn::Type::Path(path) = ty else { return None };
    let syn::PathArguments::AngleBracketed(args) = &path.path.segments.last()?.arguments else {
        return None;
    };
    match args.args.iter().nth(index)? {
        syn::GenericArgument::Type(syn::Type::Path(inner)) => last_ident(&inner.path),
        _ => None,
    }
}

/// `#[join_row]` struct name -> its table (`#[join_row(table = "..")]`, or the snake-case name).
fn join_rows(sources: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    #[derive(Default)]
    struct JoinRows(BTreeMap<String, String>);
    impl Visit<'_> for JoinRows {
        fn visit_item_struct(&mut self, item: &syn::ItemStruct) {
            for attr in &item.attrs {
                if last_ident(attr.path()).as_deref() == Some("join_row") {
                    let declared = match &attr.meta {
                        syn::Meta::List(list) => declared_table(list.tokens.clone()),
                        _ => None,
                    };
                    let name = item.ident.to_string();
                    self.0
                        .insert(name.clone(), declared.unwrap_or_else(|| snake_case(&name)));
                }
            }
            visit::visit_item_struct(self, item);
        }
    }
    let mut rows = JoinRows::default();
    for (path, source) in sources {
        rows.visit_file(&parse(path, source));
    }
    rows.0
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
/// The `impl JoinRow for X` blocks whose `X` is not a pure join table in the schema: a unique key
/// over exactly two columns, both foreign keys (one at least to a workspace table), and every
/// other column the auto-increment key, `created_at`/`updated_at`, nullable or defaulted (so a
/// row needs only its two ids; `team_members.role` defaults to `member`).
fn join_row_violations(sources: &BTreeMap<String, String>, schema: &serde_json::Value) -> Vec<String> {
    /// Each `impl JoinRow for X` with the columns its `JOINED` names (`X::issue_id.name()`).
    #[derive(Default)]
    struct Impls(Vec<(String, BTreeSet<String>)>);
    impl Visit<'_> for Impls {
        fn visit_item_impl(&mut self, item: &syn::ItemImpl) {
            if let Some((_, trait_path, _)) = &item.trait_
                && last_ident(trait_path).as_deref() == Some("JoinRow")
                && let syn::Type::Path(ty) = &*item.self_ty
                && let Some(name) = last_ident(&ty.path)
            {
                #[derive(Default)]
                struct Columns(BTreeSet<String>);
                impl Visit<'_> for Columns {
                    fn visit_expr_path(&mut self, path: &syn::ExprPath) {
                        if let Some(column) = last_ident(&path.path) {
                            self.0.insert(column);
                        }
                    }
                }
                let mut columns = Columns::default();
                for member in &item.items {
                    if let syn::ImplItem::Const(constant) = member
                        && constant.ident == "JOINED"
                    {
                        columns.visit_expr(&constant.expr);
                    }
                }
                self.0.push((name, columns.0));
            }
            visit::visit_item_impl(self, item);
        }
    }
    let mut impls = Impls::default();
    for (path, source) in sources {
        impls.visit_file(&parse(path, source));
    }
    let tables = models(sources)
        .into_iter()
        .map(|model| (model.name, model.table))
        .collect::<BTreeMap<_, _>>();
    let workspace = workspace_tables(schema);
    let mut violations = Vec::new();
    for (name, joined) in impls.0 {
        let Some(table) = tables.get(&name).filter(|table| schema[table.as_str()].is_object()) else {
            violations.push(format!("{name}: not a `#[model]` with a table in the schema"));
            continue;
        };
        let definition = &schema[table.as_str()];
        let foreign = definition["foreign_keys"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|fk| fk["columns"].as_array().unwrap().len() == 1)
            .map(|fk| {
                (
                    fk["columns"][0].as_str().unwrap().to_owned(),
                    fk["references_table"].as_str().unwrap().to_owned(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let pair = definition["indexes"].as_array().unwrap().iter().find_map(|index| {
            let columns = index["columns"]
                .as_array()
                .unwrap()
                .iter()
                .map(|column| column.as_str().unwrap().to_owned())
                .collect::<Vec<_>>();
            (index["unique"] == true && columns.len() == 2 && columns.iter().all(|column| foreign.contains_key(column)))
                .then_some(columns)
        });
        let Some(pair) = pair else {
            violations.push(format!(
                "{name} ({table}): no unique key over exactly two foreign-key columns"
            ));
            continue;
        };
        if joined != pair.iter().cloned().collect::<BTreeSet<_>>() {
            violations.push(format!(
                "{name} ({table}): `JOINED` is {joined:?}, the unique pair is {pair:?}"
            ));
        }
        if !pair.iter().any(|column| workspace.contains(&foreign[column])) {
            violations.push(format!(
                "{name} ({table}): neither join column points at a workspace table"
            ));
        }
        for column in definition["columns"].as_array().unwrap() {
            let column_name = column["name"].as_str().unwrap();
            let free = pair.iter().any(|joined| joined == column_name)
                || column["extra"] == "auto_increment"
                || matches!(column_name, "created_at" | "updated_at")
                || column["nullable"] == true
                || !column["default"].is_null();
            if !free {
                violations.push(format!(
                    "{name} ({table}): `{column_name}` is payload without a default"
                ));
            }
        }
    }
    violations.sort();
    violations
}

/// The tables `force_delete` checks (the door's registry) are exactly the owned models' tables.
#[test]
fn the_doors_owned_tables_are_the_classified_owned_models() {
    let (owned, _, _) = classification();
    let mut registry = app::core::workspace::__owned_tables();
    registry.sort_unstable();
    let mut classified = owned.into_values().collect::<Vec<_>>();
    classified.sort();
    assert_eq!(registry, classified);
}

/// The force-delete walk answers `Unjudged` for a row of a table outside the door's registry that
/// points at the row being deleted. That branch is fail-closed code no real table reaches since Task
/// 5.0; this keeps it so (review m6): every table of the schema with a foreign key into a table of the
/// registry is itself in the registry. Stricter than "classified": an unowned model's table would
/// still be unjudged by the walk, so it is refused too. A new table with such a key fails here first.
#[test]
fn every_table_pointing_at_an_owned_table_is_classified() {
    let registry = app::core::workspace::__owned_tables()
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    let schema = schema(root());
    let mut unjudged = Vec::new();
    for (table, definition) in schema.as_object().unwrap() {
        for foreign_key in definition["foreign_keys"].as_array().unwrap() {
            let target = foreign_key["references_table"].as_str().unwrap();
            if registry.contains(target) && !registry.contains(table) {
                unjudged.push(format!(
                    "{table}.{} -> {target}",
                    foreign_key["columns"][0].as_str().unwrap_or("?")
                ));
            }
        }
    }
    assert!(
        unjudged.is_empty(),
        "tables the force-delete walk would answer `Unjudged` for (declare their models owned): {unjudged:#?}"
    );
}

/// The nine Phase 5 tables are owned models in the door's registry, including the two the schema
/// alone cannot tie to a workspace: `github_links` (no foreign key to its owners) and
/// `github_webhook_events` (a nullable one). Their names pass the door's `quotable` check, so its
/// key-alone statements may name them.
#[test]
fn the_github_and_telegram_tables_are_owned() {
    let registry = app::core::workspace::__owned_tables();
    let schema = schema(root());
    for table in [
        "github_installations",
        "github_repos",
        "github_branches",
        "github_pull_requests",
        "github_linked_pull_requests",
        "github_links",
        "github_webhook_events",
        "telegram_batches",
        "telegram_pending_events",
    ] {
        assert!(registry.contains(&table), "{table} is not in the door's registry");
        assert!(schema.get(table).is_some(), "{table} is not in the schema");
        assert!(
            table.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
            "{table}"
        );
    }
}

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
                let columns = item
                    .fields
                    .iter()
                    .filter(|field| !is_relation(field))
                    .filter_map(|field| field.ident.as_ref().map(ToString::to_string))
                    .collect();
                let relations = item.fields.iter().filter_map(RelationField::of).collect();
                self.found.push(ModelStruct {
                    table: declared.unwrap_or_else(|| framework_table(&name)),
                    name,
                    path: self.path.to_owned(),
                    line: item.ident.span().start().line,
                    columns,
                    relations,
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

fn is_relation(field: &syn::Field) -> bool {
    field
        .attrs
        .iter()
        .any(|attr| last_ident(attr.path()).is_some_and(|name| RELATION_KINDS.contains(&name.as_str())))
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

/// `BlogPost` as `blog_post`, as `#[model]` does.
fn snake_case(name: &str) -> String {
    let mut snake = String::new();
    for (index, character) in name.chars().enumerate() {
        if character.is_uppercase() && index > 0 {
            snake.push('_');
        }
        snake.extend(character.to_lowercase());
    }
    snake
}

/// The table `#[model]` gives a struct: `laravel-rust-model-macros` 0.3.0's `snake_case` then
/// `plural`, which pluralizes the last word with `pluralizer` 0.6.
fn framework_table(name: &str) -> String {
    let snake = snake_case(name);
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
                if let Some(relation) = RelationField::of(field)
                    && (self.owned.contains_key(&relation.target) || relation.is_morph() || relation.writes_join_rows())
                {
                    self.found
                        .insert((item.ident.to_string(), relation.field), relation.target);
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

/// The tables the schema tooling leaves out of `schema.json` (framework plumbing, `oauth_*`), read
/// from `is_excluded` in `tests/schema.rs` so there is one list.
fn excluded_by_schema_tooling(table: &str) -> bool {
    #[derive(Default)]
    struct Exclusions {
        inside: bool,
        exact: Vec<String>,
        prefixes: Vec<String>,
    }
    impl Visit<'_> for Exclusions {
        fn visit_item_fn(&mut self, item: &syn::ItemFn) {
            self.inside = item.sig.ident == "is_excluded";
            visit::visit_item_fn(self, item);
            self.inside = false;
        }
        fn visit_expr_array(&mut self, array: &syn::ExprArray) {
            if self.inside {
                self.exact.extend(array.elems.iter().filter_map(string_value));
            }
            visit::visit_expr_array(self, array);
        }
        fn visit_expr_method_call(&mut self, call: &syn::ExprMethodCall) {
            if self.inside && call.method == "starts_with" {
                self.prefixes.extend(call.args.iter().filter_map(string_value));
            }
            visit::visit_expr_method_call(self, call);
        }
    }
    let path = root().join("tests/schema.rs");
    let mut exclusions = Exclusions::default();
    exclusions.visit_file(&parse("tests/schema.rs", &fs::read_to_string(path).unwrap()));
    assert!(
        !exclusions.exact.is_empty() && !exclusions.prefixes.is_empty(),
        "tests/schema.rs has no readable `is_excluded` list"
    );
    exclusions.exact.iter().any(|exact| exact == table)
        || exclusions
            .prefixes
            .iter()
            .any(|prefix| table.starts_with(prefix.as_str()))
}

fn string_value(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(string),
            ..
        }) => Some(string.value()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// The scan of one file.

/// What the first argument of a call is, for the database entry points.
enum Argument {
    None,
    Text(String),
    Closure,
    /// `&expr`: the door's `increment(&row, column)`; a model's `increment(column, amount)`
    /// takes its column by value and cannot be called this way.
    Reference,
    Other,
}

impl Argument {
    fn of_expr(expr: Option<&syn::Expr>) -> Self {
        match expr {
            None => Self::None,
            Some(syn::Expr::Closure(_)) => Self::Closure,
            Some(syn::Expr::Reference(_)) => Self::Reference,
            Some(expr) => string_value(expr).map_or(Self::Other, Self::Text),
        }
    }

    fn of_tokens(group: &proc_macro2::Group) -> Self {
        match group.stream().into_iter().next() {
            None => Self::None,
            Some(TokenTree::Literal(literal)) => string_literal(&literal).map_or(Self::Other, Self::Text),
            Some(TokenTree::Punct(punct)) if punct.as_char() == '|' => Self::Closure,
            Some(TokenTree::Ident(ident)) if ident == "move" || ident == "async" => Self::Closure,
            Some(TokenTree::Punct(punct)) if punct.as_char() == '&' => Self::Reference,
            Some(_) => Self::Other,
        }
    }
}

struct Scanner<'a> {
    path: &'a str,
    lines: Vec<&'a str>,
    world: &'a World,
    /// Imported name -> full path, from every `use` in the file.
    imports: BTreeMap<String, Vec<String>>,
    /// Functions this file defines, by name.
    local_fns: BTreeSet<String>,
    /// The self types of the `impl` blocks being walked.
    impls: Vec<String>,
    /// Inside `impl WorkspaceOwned for ..`, where ownership is declared.
    in_owned_impl: usize,
    /// Inside `impl XFactory`, test-data builders that only run through `Type::factory()`.
    in_factory_impl: usize,
    /// Inside a factory's `definition`, which may use `create!` and `Parent::factory()`.
    in_factory_definition: usize,
    /// Inside a `#[model]` struct, whose fields are the table's columns.
    in_model_struct: usize,
    /// Inside the arguments of a `<receiver>.related(..)` call.
    in_related: usize,
    /// Visiting the function of a call expression (`db::table` in `db::table(..)`).
    in_callee: usize,
    /// Per function: binding name -> the model it holds, when the code says so (a typed parameter
    /// or `let`, or a `let` initialised from a model's own query or lookup).
    bindings: Vec<BTreeMap<String, Option<String>>>,
    /// Whether the file declares a `#[model]`: only there are factory impls exempt.
    is_model_file: bool,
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
        imports: collector.imports,
        local_fns: collector.local_fns,
        impls: Vec::new(),
        in_owned_impl: 0,
        in_factory_impl: 0,
        in_factory_definition: 0,
        in_model_struct: 0,
        in_related: 0,
        in_callee: 0,
        bindings: vec![BTreeMap::new()],
        is_model_file: collector.has_model,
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
    has_model: bool,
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
                // `use a::b::{self, ..}` imports the module `b` itself...
                syn::UseTree::Name(name) if name.ident == "self" => {
                    if let Some(module) = prefix.last() {
                        imports.insert(module.clone(), prefix.clone());
                    }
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

    fn visit_item_struct(&mut self, item: &syn::ItemStruct) {
        self.has_model |= item
            .attrs
            .iter()
            .any(|attr| last_ident(attr.path()).as_deref() == Some("model"));
        visit::visit_item_struct(self, item);
    }
}

impl Scanner<'_> {
    /// A path into the console module (`crate::console::..`, `super::console::..`,
    /// `self::console::..` from the crate root) outside `src/console/`: whatever a command module
    /// re-exports or wraps stays reachable from commands only.
    fn check_console_path(&mut self, line: usize, segments: &[String]) {
        if self.path.starts_with("src/console/") {
            return;
        }
        let rest = segments
            .iter()
            .skip_while(|segment| matches!(segment.as_str(), "crate" | "super" | "self"))
            .collect::<Vec<_>>();
        let rooted = segments.len() > rest.len();
        // In a crate root, `console::x` names the module itself, without `crate::`.
        let unrooted_in_root = !rooted && CRATE_ROOTS.contains(&self.path);
        if (rooted || unrooted_in_root) && rest.first().is_some_and(|first| first.as_str() == "console") {
            self.flag(line, "console-module", "console");
        }
    }

    /// `laravel::testing` in any form, and the identifiers that run a command in-process.
    fn check_testing_facade(&mut self, line: usize, segments: &[String]) {
        let mut segments = segments
            .iter()
            .map(String::as_str)
            .skip_while(|segment| segment.is_empty());
        if segments.next() == Some("laravel") && matches!(segments.next(), Some("testing" | "*")) {
            self.flag(line, "testing-facade", "laravel::testing");
        }
    }

    /// `laravel::schedule` outside `src/console/`: the scheduler runs commands by name.
    fn check_schedule_path(&mut self, line: usize, segments: &[String]) {
        if !self.path.starts_with("src/console/")
            && segments.first().is_some_and(|first| first == "laravel")
            && segments.get(1).is_some_and(|second| second == "schedule")
        {
            self.flag(line, "command-runner", "laravel::schedule");
        }
    }

    /// An identifier of [`TESTING_COMMAND_RUNNERS`], anywhere; and outside `src/console/`, the
    /// scheduler (`laravel::schedule`, `Schedule`), which runs commands by name.
    fn check_command_runner_name(&mut self, line: usize, name: &str) {
        if TESTING_COMMAND_RUNNERS.contains(&name) {
            self.flag(line, "testing-facade", name);
        }
        if name == "Schedule" && !self.path.starts_with("src/console/") {
            self.flag(line, "command-runner", name);
        }
    }

    /// A name of [`OPERATOR_FUNCTIONS`] outside `src/console/`, in any form: a call, a path, a
    /// `use`, a rename or a macro body.
    fn check_operator_name(&mut self, line: usize, name: &str) {
        if OPERATOR_FUNCTIONS.contains(&name) && !self.path.starts_with("src/console/") {
            self.flag(line, "operator-only", name);
        }
        if EVENT_SCOPE_NAMES.contains(&name) && !is_listener_module(self.path) {
            self.flag(line, "event-scope", name);
        }
        if SYSTEM_DOOR_FUNCTIONS.contains(&name) && !SYSTEM_DOOR_MODULES.contains(&self.path) {
            self.flag(line, "system-door", name);
        }
    }

    /// A path through a listener module (`notify::x`, `use ..::notify::{..}`, `use ..::notify as n`)
    /// outside one: whatever a listener module exposes stays in listener modules. `in_use` counts
    /// the last segment of a `use` too (a rename or a re-export of the module itself).
    fn check_listener_module_path(&mut self, line: usize, segments: &[String], in_use: bool) {
        if is_listener_module(self.path) {
            return;
        }
        let modules = if in_use {
            segments.len()
        } else {
            segments.len().saturating_sub(1)
        };
        if segments[..modules].iter().any(|segment| segment == "notify") {
            self.flag(line, "event-scope", "notify");
        }
    }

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
        self.in_factory_definition > 0
    }

    /// Where `workspace_id` may be written: ownership declarations and factories.
    fn may_name_workspace_id(&self) -> bool {
        self.in_owned_impl > 0 || self.in_factory_impl > 0
    }

    fn flag_workspace_id(&mut self, line: usize) {
        if !self.may_name_workspace_id() {
            self.flag(line, "workspace-id-write", "workspace_id");
        }
    }

    /// A path ending in `create`/`create_many` is a CRUD handler of this crate (a route
    /// registration) when it is rooted at `crate`/`self`/`super`, directly or through a `use` of
    /// this file, or is a function this file defines, and no segment before `create` is a type.
    fn is_crate_function(&self, segments: &[String]) -> bool {
        let Some(root) = segments.first() else { return false };
        let names_a_type = segments[..segments.len() - 1]
            .iter()
            .any(|segment| segment.starts_with(|c: char| c.is_ascii_uppercase()));
        if names_a_type {
            return false;
        }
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
            let (owner, item) = (&pair[0], &pair[1]);
            if !self.is_owned(owner) {
                continue;
            }
            if item == "workspace_id" {
                self.flag_workspace_id(line);
            } else if self.world.is_column(owner, item)
                || self.world.relations.contains_key(&(owner.clone(), item.clone()))
            {
            } else {
                entry_hit = true;
                if !(self.may_create_here() && item == "factory") {
                    let subject = owner.clone();
                    self.flag(line, "query-entry", &subject);
                }
            }
        }
        if segments.len() >= 2
            && segments[0] == "Self"
            && self.in_owned_impl == 0
            && let Some(current) = self.impls.last().cloned()
            && self.is_owned(&current)
            && !self.world.is_column(&current, &segments[1])
            && !self
                .world
                .relations
                .contains_key(&(current.clone(), segments[1].clone()))
        {
            self.flag(line, "self-entry", &current);
        }

        if (last == "create" || last == "create_many")
            && !entry_hit
            && (qself.is_some() || !self.is_crate_function(segments))
        {
            self.flag(line, "builder-create", "*");
        }

        for pair in typed.windows(2) {
            let (root, item) = (&pair[0], &pair[1]);
            if self.world.tenant_roots.contains(root)
                && !self.world.is_column(root, item)
                && !(self.may_create_here() && item == "factory")
            {
                let subject = root.clone();
                self.flag(line, "tenant-root", &subject);
            }
        }

        // Path forms of the row writes (`Builder::update(&q)`, `<Builder<_>>::increment(..)`,
        // `laravel::model::save`), unless rooted at an unowned model or a function of this crate...
        let rooted_unowned = typed.iter().any(|segment| self.world.unowned.contains(segment));
        if !entry_hit && !rooted_unowned && (qself.is_some() || !self.is_crate_function(segments)) {
            match last.as_str() {
                "update" | "update_values" | "delete" | "delete_quietly" | "increment" | "decrement" | "save" => {
                    self.flag(line, "owned-update", "*");
                }
                "fresh" | "refresh" => self.flag(line, "owned-reload", "*"),
                _ => {}
            }
        }

        if typed.windows(2).any(|pair| pair[0] == "Builder" && pair[1] == "new") {
            self.flag(line, "raw-sql", "*");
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

    /// A database entry point that takes SQL or a table: a literal naming a workspace table, or
    /// anything that is not a literal (SQL assembled elsewhere), is a violation.
    fn check_sql_argument(&mut self, line: usize, argument: &Argument) {
        match argument {
            Argument::Text(sql) => {
                if let Some(table) = self
                    .world
                    .workspace_tables
                    .iter()
                    .find(|table| mentions(sql, table))
                    .cloned()
                {
                    self.flag(line, "raw-sql", &table);
                }
            }
            Argument::Other | Argument::Reference => self.flag(line, "raw-sql", "*"),
            Argument::None | Argument::Closure => {}
        }
    }

    /// `query!`/`raw!` take SQL: every literal in them is checked, and none at all means the SQL
    /// comes from elsewhere.
    fn check_sql_macro(&mut self, line: usize, tokens: TokenStream) {
        let literals = tokens
            .into_iter()
            .filter_map(|token| match token {
                TokenTree::Literal(literal) => string_literal(&literal),
                _ => None,
            })
            .collect::<Vec<_>>();
        if literals.is_empty() {
            self.flag(line, "raw-sql", "*");
        }
        for sql in literals {
            self.check_sql_argument(line, &Argument::Text(sql));
        }
    }

    fn check_string(&mut self, line: usize, value: &str) {
        if self.in_model_struct == 0 && mentions(value, "workspace_id") {
            self.flag_workspace_id(line);
        }
    }

    /// The framework's writes to existing rows (`laravel-rust-model-macros` 0.3.0 instance methods,
    /// `laravel-rust-database` 0.3.0 `model/update.rs` query methods): flagged unless the receiver
    /// is provably an unowned model. The door's `update(&row, ..)`/`increment(&row, ..)` take a
    /// row reference first, which the framework's methods never do.
    fn check_row_write(
        &mut self,
        line: usize,
        method: &str,
        arguments: usize,
        first: &Argument,
        receiver_unowned: bool,
    ) {
        if matches!(method, "fresh" | "refresh") && arguments == 0 && !receiver_unowned {
            self.flag(line, "owned-reload", "*");
        }
        let writes = match method {
            "update" | "delete" | "delete_quietly" => arguments == 0,
            "update_values" => true,
            "increment" | "decrement" => !matches!(first, Argument::Reference),
            _ => false,
        };
        if writes && !receiver_unowned {
            self.flag(line, "owned-update", "*");
        }
    }

    fn check_method(&mut self, line: usize, method: &str, arguments: usize, first: &Argument, on_door_pivot: bool) {
        if (method == "create" && arguments == 0) || method == "create_many" {
            self.flag(line, "builder-create", "*");
        }
        if is_plumbing(method) {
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
        if method == "workspace_id" {
            self.flag_workspace_id(line);
        }
        // The framework's `join`/`left_join`/`right_join` take a table AND a condition, and its
        // `cross_join` is the only one-argument join; `Vec::join`/`Path::join` take one argument...
        let is_source = match method {
            "query" | "table" | "cross_join" => arguments > 0,
            _ if SOURCE_METHODS.contains(&method) => arguments >= 2,
            _ => false,
        };
        if is_source {
            self.check_sql_argument(line, first);
        }
        if PIVOT_WRITES.contains(&method) && !(on_door_pivot && DOOR_PIVOT_WRITES.contains(&method)) {
            self.flag(line, "pivot-write", "*");
        }
        if method.ends_with("_raw") {
            self.flag(line, "raw-sql", "*");
        }
    }

    /// A macro invocation found by name, in code or inside another macro's tokens.
    fn check_macro(&mut self, line: usize, name: &str, tokens: TokenStream) {
        match name {
            "create" | "row" if !self.may_create_here() && !self.creates_unowned_models(tokens.clone()) => {
                self.flag(line, "create-literal", "*");
            }
            "query" | "raw" => self.check_sql_macro(line, tokens),
            "update" if !self.updates_unowned_model(tokens) => self.flag(line, "owned-update", "*"),
            "include" | "include_str" | "include_bytes" => self.flag(line, "hidden-source", "*"),
            _ => {}
        }
    }

    /// Whether an `update!(target { .. })` target is provably an unowned model: a binding of one, or
    /// an expression rooted at one (`AuthCode::query().filter(..)`).
    fn updates_unowned_model(&self, tokens: TokenStream) -> bool {
        let tokens = tokens.into_iter().collect::<Vec<_>>();
        let Some((TokenTree::Group(body), target)) = tokens.split_last() else {
            return false;
        };
        if body.delimiter() != Delimiter::Brace {
            return false;
        }
        syn::parse2::<syn::Expr>(target.iter().cloned().collect())
            .ok()
            .and_then(|target| self.model_of_expr(&target))
            .is_some_and(|model| self.world.unowned.contains(&model))
    }

    /// The model an expression holds or queries, when the code says so syntactically: through
    /// bindings, method chains (the receiver's model, else a turbofish's: `request.user::<User>()`),
    /// fields of a struct that holds a model, and a crate function's return type. It may also be a
    /// carrier struct on the way to a model, which is never trusted as an unowned model itself.
    fn model_of_expr(&self, expr: &syn::Expr) -> Option<String> {
        match expr {
            syn::Expr::MethodCall(call) => self.model_of_expr(&call.receiver).or_else(|| {
                call.turbofish
                    .as_ref()?
                    .args
                    .iter()
                    .find_map(|argument| match argument {
                        syn::GenericArgument::Type(ty) => self.model_of_type(ty),
                        _ => None,
                    })
            }),
            syn::Expr::Field(field) => {
                let owner = self.model_of_expr(&field.base)?;
                let syn::Member::Named(name) = &field.member else {
                    return None;
                };
                self.world.fields.get(&(owner, name.to_string())).cloned()
            }
            syn::Expr::Await(inner) => self.model_of_expr(&inner.base),
            syn::Expr::Try(inner) => self.model_of_expr(&inner.expr),
            syn::Expr::Paren(inner) => self.model_of_expr(&inner.expr),
            syn::Expr::Group(inner) => self.model_of_expr(&inner.expr),
            syn::Expr::Reference(inner) => self.model_of_expr(&inner.expr),
            syn::Expr::Call(call) => match &*call.func {
                syn::Expr::Path(function) => {
                    let segments = idents(&function.path);
                    self.model_in_path(&segments).or_else(|| {
                        let crate_function = function.qself.is_none() && self.is_crate_function(&segments);
                        crate_function
                            .then(|| self.world.returns.get(segments.last()?).cloned())
                            .flatten()
                    })
                }
                _ => None,
            },
            syn::Expr::Path(path) if path.path.segments.len() == 1 => {
                let name = path.path.segments[0].ident.to_string();
                self.bindings
                    .iter()
                    .rev()
                    .find_map(|scope| scope.get(&name))
                    .cloned()
                    .flatten()
            }
            syn::Expr::Path(path) => self.model_in_path(&idents(&path.path)),
            _ => None,
        }
    }

    fn model_in_path(&self, segments: &[String]) -> Option<String> {
        segments.iter().find(|segment| self.is_model(segment)).cloned()
    }

    fn is_model(&self, name: &str) -> bool {
        self.is_owned(name) || self.world.unowned.contains(name)
    }

    /// The model (or carrier struct) a type names: itself, or inside a generic
    /// (`Authenticated<User>`, `Option<User>`).
    fn model_of_type(&self, ty: &syn::Type) -> Option<String> {
        named_type(ty, &|name| self.is_model(name) || self.world.carriers.contains(name))
    }

    fn bind(&mut self, pat: &syn::Pat, model: Option<String>) {
        match pat {
            syn::Pat::Ident(ident) => {
                if let Some(scope) = self.bindings.last_mut() {
                    scope.insert(ident.ident.to_string(), model);
                }
            }
            syn::Pat::TupleStruct(tuple) if tuple.elems.len() == 1 => self.bind(&tuple.elems[0], model),
            syn::Pat::Reference(reference) => self.bind(&reference.pat, model),
            syn::Pat::Type(typed) => {
                let model = self.model_of_type(&typed.ty);
                self.bind(&typed.pat, model);
            }
            other => self.bind_unknown(other),
        }
    }

    /// Binds every identifier of `pat` to "unknown": the scanner does not resolve what a
    /// destructuring, a loop or a match arm holds, so none of them is trusted as unowned.
    fn bind_unknown(&mut self, pat: &syn::Pat) {
        struct Names(Vec<String>);
        impl Visit<'_> for Names {
            fn visit_pat_ident(&mut self, ident: &syn::PatIdent) {
                self.0.push(ident.ident.to_string());
                visit::visit_pat_ident(self, ident);
            }
        }
        let mut names = Names(Vec::new());
        names.visit_pat(pat);
        if let Some(scope) = self.bindings.last_mut() {
            for name in names.0 {
                scope.insert(name, None);
            }
        }
    }

    /// Whether a `create!`/`row!` body is `Model { .. }` or `[Model { .. }, ..]` where every `Model`
    /// is a plain type path (no generics, no expression) to a model listed as unowned.
    fn creates_unowned_models(&self, tokens: TokenStream) -> bool {
        let tokens = tokens.into_iter().collect::<Vec<_>>();
        let items = match tokens.as_slice() {
            [TokenTree::Group(list)] if list.delimiter() == Delimiter::Bracket => {
                let inner = list.stream().into_iter().collect::<Vec<_>>();
                inner
                    .split(|token| is_punct(token, ','))
                    .filter(|item| !item.is_empty())
                    .map(<[TokenTree]>::to_vec)
                    .collect::<Vec<_>>()
            }
            _ => vec![tokens],
        };
        !items.is_empty() && items.iter().all(|item| self.is_unowned_literal(item))
    }

    fn is_unowned_literal(&self, item: &[TokenTree]) -> bool {
        let Some((TokenTree::Group(body), path)) = item.split_last() else {
            return false;
        };
        if body.delimiter() != Delimiter::Brace {
            return false;
        }
        let mut last = None;
        let mut expect_ident = true;
        let mut index = 0;
        while index < path.len() {
            match &path[index] {
                TokenTree::Ident(ident) if expect_ident => {
                    last = Some(ident.to_string());
                    expect_ident = false;
                    index += 1;
                }
                TokenTree::Punct(_)
                    if !expect_ident && index + 1 < path.len() && is_path_separator(&path[index], &path[index + 1]) =>
                {
                    expect_ident = true;
                    index += 2;
                }
                _ => return false,
            }
        }
        !expect_ident
            && last.is_some_and(|name| {
                self.world.unowned.contains(&name) && self.body_creates_only_unowned(&name, body.stream())
            })
    }

    /// A `create!` body creates related rows for each field whose value is `Path { .. }` or
    /// `[Path { .. }, ..]`: each of those must itself be an unowned literal. To stay on the safe
    /// side, a body that names an owned model anywhere is refused too.
    /// A many-to-many or morph field is refused whatever its value: it writes a join row.
    fn body_creates_only_unowned(&self, model: &str, body: TokenStream) -> bool {
        if self.names_owned_model(body.clone()) {
            return false;
        }
        let pivots = self.world.pivot_fields.get(model);
        let tokens = body.into_iter().collect::<Vec<_>>();
        tokens.split(|token| is_punct(token, ',')).all(|field| {
            if let Some(TokenTree::Ident(name)) = field.first()
                && pivots.is_some_and(|pivots| pivots.contains(&name.to_string()))
            {
                return false;
            }
            let Some(colon) = field_colon(field) else { return true };
            let value = &field[colon + 1..];
            match value {
                [TokenTree::Group(list)] if list.delimiter() == Delimiter::Bracket => {
                    let elements = list.stream().into_iter().collect::<Vec<_>>();
                    elements
                        .split(|token| is_punct(token, ','))
                        .filter(|element| is_struct_literal(element))
                        .all(|element| self.is_unowned_literal(element))
                }
                value if is_struct_literal(value) => self.is_unowned_literal(value),
                _ => true,
            }
        })
    }

    fn names_owned_model(&self, tokens: TokenStream) -> bool {
        tokens.into_iter().any(|token| match token {
            TokenTree::Ident(ident) => self.is_owned(&ident.to_string()),
            TokenTree::Group(group) => self.names_owned_model(group.stream()),
            _ => false,
        })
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
                    self.check_operator_name(line, &name);
                    self.check_command_runner_name(line, &name);
                    if after_path_sep {
                        let (segments, _) = path_before(&tokens, index);
                        self.check_console_path(line, &segments);
                        self.check_testing_facade(line, &segments);
                        self.check_schedule_path(line, &segments);
                    }
                    let call = match next {
                        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis => Some(group),
                        _ => None,
                    };
                    if next.is_some_and(|next| is_punct(next, '!')) {
                        if let Some(TokenTree::Group(body)) = tokens.get(index + 2) {
                            self.check_macro(line, &name, body.stream());
                        }
                        continue;
                    }
                    if after_dot && let Some(call) = call {
                        let arguments = argument_count(call.stream());
                        let first = Argument::of_tokens(call);
                        self.check_method(line, &name, arguments, &first, false);
                        self.check_row_write(line, &name, arguments, &first, false);
                    } else if after_path_sep {
                        let (segments, qself) = path_before(&tokens, index);
                        let saved = self.in_related;
                        if in_related {
                            self.in_related += 1;
                        }
                        self.check_path(line, &segments, qself.as_deref());
                        self.in_related = saved;
                        if (name == "table" || name == "query")
                            && let Some(call) = call
                        {
                            self.check_sql_argument(line, &Argument::of_tokens(call));
                        }
                    } else if !after_dot
                        && (name == "table" || name == "query")
                        && let Some(call) = call
                    {
                        self.check_sql_argument(line, &Argument::of_tokens(call));
                    }
                    if (self.is_owned(&name) || self.world.tenant_roots.contains(&name))
                        && self.in_factory_impl == 0
                        && matches!(next, Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace)
                    {
                        self.flag(line, "owned-literal", &name);
                    }
                    if is_plumbing(&name) && !(after_dot && call.is_some()) {
                        self.flag(line, "plumbing", "*");
                    }
                    if name == "sqlx" || name == "AssertSqlSafe" {
                        self.flag(line, "raw-sql", "*");
                    }
                    if name == "workspace_id"
                        && next.is_some_and(|next| is_punct(next, ':'))
                        && !tokens.get(index + 2).is_some_and(|after| is_punct(after, ':'))
                        && !after_path_sep
                    {
                        self.flag_workspace_id(line);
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

    /// Writing the key of a row (`issue.id = ..`, `issue.id += ..`) forges another row for the next
    /// reload or write, unless the target is provably an unowned model or `self` of a type that is
    /// neither owned nor a tenant root.
    fn check_key_write(&mut self, left: &syn::Expr, line: usize) {
        let syn::Expr::Field(field) = left else { return };
        if !matches!(&field.member, syn::Member::Named(name) if name == "id") {
            return;
        }
        let is_self_of_unowned_type = matches!(&*field.base, syn::Expr::Path(path) if path.path.is_ident("self"))
            && self.impls.last().is_some_and(|current| {
                !current.is_empty() && !self.is_owned(current) && !self.world.tenant_roots.contains(current)
            });
        let unowned = self
            .model_of_expr(&field.base)
            .is_some_and(|model| self.world.unowned.contains(&model));
        if !is_self_of_unowned_type && !unowned {
            self.flag(line, "owned-literal", "*");
        }
    }

    fn check_attribute(&mut self, attribute: &syn::Attribute) {
        let name = last_ident(attribute.path()).unwrap_or_default();
        let line = attribute.span().start().line;
        if name == "doc" {
            return;
        }
        let cfg_path = name == "cfg_attr"
            && matches!(&attribute.meta, syn::Meta::List(list) if {
                let tokens = list.tokens.clone().into_iter().collect::<Vec<_>>();
                tokens.windows(2).any(|pair| matches!(&pair[0], TokenTree::Ident(ident) if ident == "path") && is_punct(&pair[1], '='))
            });
        if name == "path" || cfg_path {
            self.flag(line, "hidden-source", "*");
            return;
        }
        let names_workspace_id = match &attribute.meta {
            syn::Meta::List(list) => contains_workspace_id_literal(list.tokens.clone()),
            syn::Meta::NameValue(value) => {
                string_value(&value.value).is_some_and(|text| mentions(&text, "workspace_id"))
            }
            syn::Meta::Path(_) => false,
        };
        if self.in_model_struct == 0 && names_workspace_id {
            self.flag_workspace_id(line);
        }
    }
}

fn contains_workspace_id_literal(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Literal(literal) => string_literal(&literal).is_some_and(|value| mentions(&value, "workspace_id")),
        TokenTree::Group(group) => contains_workspace_id_literal(group.stream()),
        _ => false,
    })
}

/// The first owned model a type mentions, at any depth of generic arguments, references or tuples.
fn owned_in_type(ty: &syn::Type, owned: &BTreeMap<String, String>) -> Option<String> {
    match ty {
        syn::Type::Path(path) => {
            let last = path.path.segments.last()?;
            if owned.contains_key(&last.ident.to_string()) {
                return Some(last.ident.to_string());
            }
            path.path.segments.iter().find_map(|segment| match &segment.arguments {
                syn::PathArguments::AngleBracketed(args) => args.args.iter().find_map(|arg| match arg {
                    syn::GenericArgument::Type(inner) => owned_in_type(inner, owned),
                    _ => None,
                }),
                _ => None,
            })
        }
        syn::Type::Reference(reference) => owned_in_type(&reference.elem, owned),
        syn::Type::Tuple(tuple) => tuple.elems.iter().find_map(|elem| owned_in_type(elem, owned)),
        syn::Type::Paren(paren) => owned_in_type(&paren.elem, owned),
        syn::Type::Group(group) => owned_in_type(&group.elem, owned),
        _ => None,
    }
}

impl<'ast> Visit<'ast> for Scanner<'_> {
    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        self.check_attribute(attribute);
    }

    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        let is_model = item
            .attrs
            .iter()
            .any(|attr| last_ident(attr.path()).as_deref() == Some("model"));
        self.in_model_struct += usize::from(is_model);
        visit::visit_item_struct(self, item);
        self.in_model_struct -= usize::from(is_model);
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let self_type = match &*item.self_ty {
            syn::Type::Path(path) => last_ident(&path.path).unwrap_or_default(),
            _ => String::new(),
        };
        let is_owned_impl = item
            .trait_
            .as_ref()
            .is_some_and(|(_, path, _)| last_ident(path).as_deref() == Some("WorkspaceOwned"));
        let is_factory = self.is_model_file && self_type.ends_with("Factory");
        for attribute in &item.attrs {
            self.check_attribute(attribute);
        }
        self.impls.push(self_type);
        self.in_owned_impl += usize::from(is_owned_impl);
        self.in_factory_impl += usize::from(is_factory);
        if let Some((_, trait_path, _)) = &item.trait_ {
            self.visit_path(trait_path);
        }
        self.visit_type(&item.self_ty);
        for impl_item in &item.items {
            let is_definition =
                is_factory && matches!(impl_item, syn::ImplItem::Fn(function) if function.sig.ident == "definition");
            self.in_factory_definition += usize::from(is_definition);
            self.visit_impl_item(impl_item);
            self.in_factory_definition -= usize::from(is_definition);
        }
        self.in_factory_impl -= usize::from(is_factory);
        self.in_owned_impl -= usize::from(is_owned_impl);
        self.impls.pop();
    }

    fn visit_expr(&mut self, expr: &'ast syn::Expr) {
        if let syn::Expr::Verbatim(tokens) = expr {
            self.walk_tokens(tokens.clone(), self.in_related > 0);
        }
        let saved = self.in_callee;
        if !matches!(expr, syn::Expr::Path(_) | syn::Expr::Paren(_)) {
            self.in_callee = 0;
        }
        visit::visit_expr(self, expr);
        self.in_callee = saved;
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.bindings.push(BTreeMap::new());
        visit::visit_item_fn(self, item);
        self.bindings.pop();
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.bindings.push(BTreeMap::new());
        visit::visit_impl_item_fn(self, item);
        self.bindings.pop();
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        visit::visit_local(self, local);
        let model = match &local.pat {
            syn::Pat::Type(_) => None,
            _ => local.init.as_ref().and_then(|init| self.model_of_expr(&init.expr)),
        };
        self.bind(&local.pat, model);
    }

    fn visit_item(&mut self, item: &'ast syn::Item) {
        if let syn::Item::Verbatim(tokens) = item {
            self.walk_tokens(tokens.clone(), false);
        }
        visit::visit_item(self, item);
    }

    fn visit_impl_item(&mut self, item: &'ast syn::ImplItem) {
        if let syn::ImplItem::Verbatim(tokens) = item {
            self.walk_tokens(tokens.clone(), false);
        }
        visit::visit_impl_item(self, item);
    }

    fn visit_trait_item(&mut self, item: &'ast syn::TraitItem) {
        if let syn::TraitItem::Verbatim(tokens) = item {
            self.walk_tokens(tokens.clone(), false);
        }
        visit::visit_trait_item(self, item);
    }

    fn visit_foreign_item(&mut self, item: &'ast syn::ForeignItem) {
        if let syn::ForeignItem::Verbatim(tokens) = item {
            self.walk_tokens(tokens.clone(), false);
        }
        visit::visit_foreign_item(self, item);
    }

    fn visit_type(&mut self, ty: &'ast syn::Type) {
        if let syn::Type::Verbatim(tokens) = ty {
            self.walk_tokens(tokens.clone(), false);
        }
        visit::visit_type(self, ty);
    }

    fn visit_pat(&mut self, pat: &'ast syn::Pat) {
        if let syn::Pat::Verbatim(tokens) = pat {
            self.walk_tokens(tokens.clone(), false);
        }
        visit::visit_pat(self, pat);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let line = call.method.span().start().line;
        self.check_command_runner_name(line, &call.method.to_string());
        let first = Argument::of_expr(call.args.first());
        let on_door_pivot = is_door_pivot(&call.receiver);
        self.check_method(line, &call.method.to_string(), call.args.len(), &first, on_door_pivot);
        let receiver_unowned = rooted_at_sql_macro(&call.receiver)
            || self
                .model_of_expr(&call.receiver)
                .is_some_and(|model| self.world.unowned.contains(&model));
        self.check_row_write(
            line,
            &call.method.to_string(),
            call.args.len(),
            &first,
            receiver_unowned,
        );

        for attribute in &call.attrs {
            self.check_attribute(attribute);
        }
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
            && matches!(last_ident(&function.path).as_deref(), Some("table" | "query"))
            && !call.args.is_empty()
        {
            self.check_sql_argument(call.span().start().line, &Argument::of_expr(call.args.first()));
        }
        for attribute in &call.attrs {
            self.check_attribute(attribute);
        }
        let saved = self.in_callee;
        self.in_callee = 1;
        self.visit_expr(&call.func);
        self.in_callee = 0;
        for argument in &call.args {
            self.visit_expr(argument);
        }
        self.in_callee = saved;
    }

    fn visit_expr_path(&mut self, expression: &'ast syn::ExprPath) {
        let segments = idents(&expression.path);
        let qself = expression.qself.as_ref().map(|qself| match &*qself.ty {
            syn::Type::Path(path) => last_ident(&path.path).unwrap_or_default(),
            _ => String::new(),
        });
        let line = expression.span().start().line;
        self.check_path(line, &segments, qself.as_deref());
        let saved = self.in_callee;
        let names_entry_point = matches!(segments.last().map(String::as_str), Some("table" | "query" | "raw"));
        let imported_from_outside = segments.len() == 1
            && self
                .imports
                .get(&segments[0])
                .is_some_and(|full| !is_crate_rooted(full));
        if saved == 0
            && names_entry_point
            && ((segments.len() >= 2 && !self.is_crate_function(&segments)) || imported_from_outside)
        {
            self.flag(line, "raw-sql", "*");
        }
        self.in_callee = 0;
        visit::visit_expr_path(self, expression);
        self.in_callee = saved;
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let segments = idents(path);
        let line = path.span().start().line;
        self.check_listener_module_path(line, &segments, false);
        self.check_console_path(line, &segments);
        self.check_testing_facade(line, &segments);
        self.check_schedule_path(line, &segments);
        for segment in &segments {
            self.check_command_runner_name(line, segment);
        }
        for segment in &path.segments {
            let name = segment.ident.to_string();
            let line = segment.ident.span().start().line;
            self.check_operator_name(line, &name);
            if is_plumbing(&name) {
                self.flag(line, "plumbing", "*");
            }
            if name == "sqlx" || name == "AssertSqlSafe" {
                self.flag(line, "raw-sql", "*");
            }
        }
        visit::visit_path(self, path);
    }

    fn visit_use_name(&mut self, name: &'ast syn::UseName) {
        let ident = name.ident.to_string();
        let line = name.ident.span().start().line;
        self.check_operator_name(line, &ident);
        if is_plumbing(&ident) {
            self.flag(line, "plumbing", "*");
        }
        if ident == "sqlx" || ident == "AssertSqlSafe" {
            self.flag(line, "raw-sql", "*");
        }
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        fn walk(tree: &syn::UseTree, prefix: &mut Vec<String>, found: &mut Vec<Vec<String>>) {
            match tree {
                syn::UseTree::Path(path) => {
                    prefix.push(path.ident.to_string());
                    walk(&path.tree, prefix, found);
                    prefix.pop();
                }
                syn::UseTree::Name(name) => found.push([prefix.clone(), vec![name.ident.to_string()]].concat()),
                syn::UseTree::Rename(rename) => found.push([prefix.clone(), vec![rename.ident.to_string()]].concat()),
                syn::UseTree::Glob(_) => found.push([prefix.clone(), vec!["*".to_owned()]].concat()),
                syn::UseTree::Group(group) => {
                    for tree in &group.items {
                        walk(tree, prefix, found);
                    }
                }
            }
        }
        let mut found = Vec::new();
        walk(&item.tree, &mut Vec::new(), &mut found);
        let line = item.span().start().line;
        if let syn::UseTree::Rename(rename) = &item.tree
            && rename.ident == "laravel"
        {
            self.flag(line, "testing-facade", "laravel as");
        }
        for path in found {
            self.check_listener_module_path(line, &path, true);
            self.check_console_path(line, &path);
            self.check_testing_facade(line, &path);
            self.check_schedule_path(line, &path);
            for segment in &path {
                self.check_command_runner_name(line, segment);
            }
        }
        visit::visit_item_use(self, item);
    }

    /// `extern crate laravel as l;` would hide `laravel::testing` behind another name.
    fn visit_item_extern_crate(&mut self, item: &'ast syn::ItemExternCrate) {
        if item.ident == "laravel" && item.rename.is_some() {
            self.flag(item.span().start().line, "testing-facade", "laravel as");
        }
        visit::visit_item_extern_crate(self, item);
    }

    /// The crate roots may only declare the console module privately: `mod console;`.
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if item.ident == "console"
            && !self.path.starts_with("src/console/")
            && (!CRATE_ROOTS.contains(&self.path)
                || !matches!(item.vis, syn::Visibility::Inherited)
                || item.content.is_some())
        {
            self.flag(item.span().start().line, "console-module", "mod console");
        }
        visit::visit_item_mod(self, item);
    }

    fn visit_use_path(&mut self, path: &'ast syn::UsePath) {
        if path.ident == "sqlx" {
            self.flag(path.ident.span().start().line, "raw-sql", "*");
        }
        visit::visit_use_path(self, path);
    }

    fn visit_use_rename(&mut self, rename: &'ast syn::UseRename) {
        let original = rename.ident.to_string();
        let line = rename.span().start().line;
        self.check_operator_name(line, &original);
        if self.is_owned(&original)
            || matches!(
                original.as_str(),
                "create"
                    | "row"
                    | "model"
                    | "factory"
                    | "table"
                    | "query"
                    | "raw"
                    | "Builder"
                    | "save"
                    | "update_values"
            )
        {
            self.flag(line, "alias", &original);
        }
        if is_plumbing(&original) {
            self.flag(line, "plumbing", "*");
        }
    }

    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        if let Some(target) = owned_in_type(&item.ty, &self.world.owned) {
            self.flag(item.span().start().line, "alias", &target);
        }
        visit::visit_item_type(self, item);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let name = last_ident(&mac.path).unwrap_or_default();
        self.check_macro(mac.path.span().start().line, &name, mac.tokens.clone());
        visit::visit_macro(self, mac);
        self.walk_tokens(mac.tokens.clone(), self.in_related > 0);
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.check_string(literal.span().start().line, &literal.value());
    }

    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        if let syn::Member::Named(name) = &field.member
            && name == "workspace_id"
        {
            self.flag_workspace_id(name.span().start().line);
        }
        visit::visit_field_value(self, field);
    }

    fn visit_field(&mut self, field: &'ast syn::Field) {
        if self.in_model_struct == 0 && field.ident.as_ref().is_some_and(|ident| ident == "workspace_id") {
            self.flag_workspace_id(field.span().start().line);
        }
        visit::visit_field(self, field);
    }

    fn visit_fn_arg(&mut self, argument: &'ast syn::FnArg) {
        if let syn::FnArg::Typed(typed) = argument {
            let model = self.model_of_type(&typed.ty);
            self.bind(&typed.pat, model);
        }
        visit::visit_fn_arg(self, argument);
    }

    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        self.bindings.push(BTreeMap::new());
        for input in &closure.inputs {
            self.bind_unknown(input);
        }
        visit::visit_expr_closure(self, closure);
        self.bindings.pop();
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.bindings.push(BTreeMap::new());
        visit::visit_block(self, block);
        self.bindings.pop();
    }

    fn visit_expr_for_loop(&mut self, for_loop: &'ast syn::ExprForLoop) {
        self.visit_expr(&for_loop.expr);
        self.bindings.push(BTreeMap::new());
        self.bind_unknown(&for_loop.pat);
        self.visit_block(&for_loop.body);
        self.bindings.pop();
    }

    fn visit_expr_let(&mut self, expr: &'ast syn::ExprLet) {
        visit::visit_expr_let(self, expr);
        self.bind_unknown(&expr.pat);
    }

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        self.bindings.push(BTreeMap::new());
        self.bind_unknown(&arm.pat);
        visit::visit_arm(self, arm);
        self.bindings.pop();
    }

    /// A struct literal of an owned model or a tenant root forges a row the door never returned;
    /// only factory impls may build one.
    fn visit_expr_struct(&mut self, expr: &'ast syn::ExprStruct) {
        let name = match last_ident(&expr.path) {
            Some(name) if name == "Self" => self.impls.last().cloned(),
            other => other,
        };
        if let Some(name) = name
            && (self.is_owned(&name) || self.world.tenant_roots.contains(&name))
            && self.in_factory_impl == 0
        {
            self.flag(expr.span().start().line, "owned-literal", &name);
        }
        visit::visit_expr_struct(self, expr);
    }

    /// Writing the key of a row (`issue.id = ..`) forges another row for the next reload or write.
    fn visit_expr_assign(&mut self, assign: &'ast syn::ExprAssign) {
        self.check_key_write(&assign.left, assign.span().start().line);
        visit::visit_expr_assign(self, assign);
    }

    /// `issue.id += 1` and the other compound assignments.
    fn visit_expr_binary(&mut self, binary: &'ast syn::ExprBinary) {
        let compound = matches!(
            binary.op,
            syn::BinOp::AddAssign(_)
                | syn::BinOp::SubAssign(_)
                | syn::BinOp::MulAssign(_)
                | syn::BinOp::DivAssign(_)
                | syn::BinOp::RemAssign(_)
                | syn::BinOp::BitXorAssign(_)
                | syn::BinOp::BitAndAssign(_)
                | syn::BinOp::BitOrAssign(_)
                | syn::BinOp::ShlAssign(_)
                | syn::BinOp::ShrAssign(_)
        );
        if compound {
            self.check_key_write(&binary.left, binary.span().start().line);
        }
        visit::visit_expr_binary(self, binary);
    }

    /// A trait's default methods may run on any implementor, owned models included.
    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        self.impls.push(String::new());
        visit::visit_item_trait(self, item);
        self.impls.pop();
    }
}

/// The number of comma-separated arguments in a call's token group.
fn argument_count(stream: TokenStream) -> usize {
    arguments(stream).len()
}

/// The index of the `:` that separates a field's name from its value (not part of a `::`).
fn field_colon(field: &[TokenTree]) -> Option<usize> {
    (0..field.len()).find(|&index| {
        is_punct(&field[index], ':')
            && !matches!(&field[index], TokenTree::Punct(punct) if punct.spacing() == Spacing::Joint)
            && !(index > 0 && matches!(&field[index - 1], TokenTree::Punct(punct) if punct.as_char() == ':' && punct.spacing() == Spacing::Joint))
    })
}

/// `Path { .. }` with at least one path token before the brace group.
fn is_struct_literal(tokens: &[TokenTree]) -> bool {
    tokens.len() > 1 && matches!(tokens.last(), Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Brace)
}

/// Anything named `__..` is the framework's hidden plumbing, and so are the doc-hidden write
/// builders of `laravel-rust-database` 0.3.0 (`CreateBuilder`; `model/update.rs`'s `UpdateBuilder`,
/// `MassUpdateBuilder` and `Updates`).
fn is_plumbing(name: &str) -> bool {
    name.starts_with("__")
        || matches!(
            name,
            "CreateBuilder" | "UpdateBuilder" | "MassUpdateBuilder" | "Updates"
        )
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
    let (_, mut unowned, tenant_roots) = classification();
    unowned.extend(tenant_roots);
    let join_rows = join_rows(sources);
    let workspace_tables = workspace_tables(schema);
    let owned_keys = owned
        .keys()
        .map(|name| format!("{}_id", snake_case(name)))
        .collect::<BTreeSet<_>>();
    let mut violations = Vec::new();
    for model in models(sources) {
        if owned.contains_key(&model.name) {
            continue;
        }
        if unowned.contains_key(&model.name) {
            for relation in &model.relations {
                let rule = if relation.writes_join_rows() {
                    match join_table(&model.name, relation, &join_rows) {
                        Some(table)
                            if !workspace_tables.contains(&table)
                                && !owned.contains_key(relation.join_row.as_deref().unwrap_or(""))
                                && !owned.contains_key(&relation.target) =>
                        {
                            "unowned-relation"
                        }
                        _ => "unowned-pivot",
                    }
                } else if relation.is_morph() || owned.contains_key(&relation.target) {
                    "unowned-relation"
                } else {
                    continue;
                };
                violations.push(Violation {
                    path: model.path.clone(),
                    line: model.line,
                    rule,
                    subject: format!("{}::{}", model.name, relation.field),
                    text: format!("struct {} ({} -> {})", model.name, relation.field, relation.target),
                });
            }
        }
        let points_at_owned = model.columns.iter().any(|column| {
            // In OAuth's own tables `client_id` names an `OAuthClient`.
            let oauth = column == "client_id" && model.table.starts_with("oauth_");
            column == "workspace_id" || (owned_keys.contains(column) && !oauth)
        }) || model
            .relations
            .iter()
            .any(|relation| owned.contains_key(&relation.target) || relation.writes_join_rows() || relation.is_morph());
        let rule = match schema.get(&model.table) {
            None if excluded_by_schema_tooling(&model.table) => {
                if !KNOWN_NON_WORKSPACE_TABLES.contains(&model.table.as_str()) {
                    "unknown-table"
                } else if points_at_owned {
                    "unowned-model"
                } else {
                    continue;
                }
            }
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

/// The join table of a many-to-many field, as `#[belongs_to_many]` names it: the join row's table,
/// or the `table` option, or the two models' snake-case names in alphabetical order. `None` for a
/// morph many-to-many without a join row (its table comes from the morph declaration), which the
/// caller treats as unknown and therefore unsafe.
fn join_table(model: &str, relation: &RelationField, join_rows: &BTreeMap<String, String>) -> Option<String> {
    if let Some(join_row) = &relation.join_row {
        return Some(join_rows.get(join_row).cloned().unwrap_or_else(|| snake_case(join_row)));
    }
    if let Some(table) = &relation.table {
        return Some(table.clone());
    }
    if relation.kind != "belongs_to_many" {
        return None;
    }
    let mut names = [snake_case(model), snake_case(&relation.target)];
    names.sort_unstable();
    Some(names.join("_"))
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
        .map(allow_entry)
        .collect()
}

/// One allow-list line, `path :: rule :: substring :: reason`.
fn allow_entry(line: &str) -> AllowEntry {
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
    assert!(
        !UNWAIVABLE_RULES.contains(&parts[1]),
        "`{}` cannot be waived: a join table in a workspace is written only through the door ({line:?})",
        parts[1]
    );
    AllowEntry {
        path: parts[0].to_owned(),
        rule: parts[1].to_owned(),
        substring: parts[2].to_owned(),
    }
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
    let read = |file: &str| -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(root.join("tests/fixtures").join(file)).unwrap()).unwrap()
    };
    let mut schema = read("php/schema.json");
    let ours = read("schema-additions.json").as_object().unwrap().clone();
    schema.as_object_mut().unwrap().extend(ours);
    // `users.client_id` says whose portal a contact enters; it does not make accounts workspace data
    // (D142). No client is ever deleted (`REMOVABLE`), so no delete reaches an account through it.
    const { assert!(!<Client as WorkspaceOwned>::REMOVABLE) };
    let keys = schema["users"]["foreign_keys"].as_array_mut().unwrap();
    keys.retain(|key| key["references_table"] != "clients");
    schema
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

// ---------------------------------------------------------------------------------------------
// Route model binding: handlers registered anywhere in `src/`.

/// The router's registration methods and the index of their handler argument, by arity:
/// `get(uri, handler)` and its siblings, `on(methods, uri, handler)`, `fallback(handler)`.
const ROUTE_METHODS: &[&str] = &["get", "post", "put", "patch", "delete", "options", "any"];

/// A route registration's handler argument.
enum Handler {
    Path(Vec<String>),
    Closure(Vec<(usize, Option<syn::Type>)>),
    Unresolvable,
}

/// Every route registration of one file, by line. A registration is a `get(uri, handler)`-like,
/// `on(methods, uri, handler)` or `fallback(handler)` call on a router, whatever its URI
/// expression, or on anything else with a literal path (`"/x"`) as its URI. The routers are the
/// names bound to one: parameters typed `Router`, and the parameters of closures passed to
/// `group(..)`, `web(..)`, `api(..)` and `routes(..)`, typed or not. `resource!` and any macro
/// whose body registers a route ([`registers_routes`]) fail closed: macro bodies are not parsed.
fn registrations(path: &str, source: &str) -> Vec<(usize, Handler)> {
    #[derive(Default)]
    struct Registrations {
        found: Vec<(usize, Handler)>,
        routers: BTreeSet<String>,
    }
    impl Registrations {
        fn add_router_closures<'a>(&mut self, function: &str, arguments: impl IntoIterator<Item = &'a syn::Expr>) {
            if !matches!(function, "group" | "web" | "api" | "routes") {
                return;
            }
            for argument in arguments {
                if let syn::Expr::Closure(closure) = argument {
                    for input in &closure.inputs {
                        if let Some(name) = bound_name(input) {
                            self.routers.insert(name);
                        }
                    }
                }
            }
        }
    }
    impl Visit<'_> for Registrations {
        fn visit_fn_arg(&mut self, argument: &syn::FnArg) {
            if let syn::FnArg::Typed(typed) = argument
                && mentions_router(&typed.ty)
                && let Some(name) = bound_name(&typed.pat)
            {
                self.routers.insert(name);
            }
            visit::visit_fn_arg(self, argument);
        }

        fn visit_expr_closure(&mut self, closure: &syn::ExprClosure) {
            for input in &closure.inputs {
                if let syn::Pat::Type(typed) = input
                    && mentions_router(&typed.ty)
                    && let Some(name) = bound_name(&typed.pat)
                {
                    self.routers.insert(name);
                }
            }
            visit::visit_expr_closure(self, closure);
        }

        /// `Router::web(|route| ..)`.
        fn visit_expr_call(&mut self, call: &syn::ExprCall) {
            if let syn::Expr::Path(function) = &*call.func
                && let Some(name) = last_ident(&function.path)
            {
                self.add_router_closures(&name, &call.args);
            }
            visit::visit_expr_call(self, call);
        }

        fn visit_expr_method_call(&mut self, call: &syn::ExprMethodCall) {
            let method = call.method.to_string();
            self.add_router_closures(&method, &call.args);
            let on_router = receiver_root(&call.receiver).is_some_and(|root| self.routers.contains(&root));
            let literal_path = |uri: &syn::Expr| string_value(uri).is_some_and(|uri| uri.starts_with('/'));
            let args = call.args.iter().collect::<Vec<_>>();
            let handler = match (method.as_str(), args.as_slice()) {
                (m, [uri, handler]) if ROUTE_METHODS.contains(&m) && (on_router || literal_path(uri)) => Some(*handler),
                ("on", [_, uri, handler]) if on_router || literal_path(uri) => Some(*handler),
                ("fallback", [handler]) if on_router => Some(*handler),
                _ => None,
            };
            if let Some(handler) = handler {
                let line = call.method.span().start().line;
                let handler = match handler {
                    syn::Expr::Path(path) if path.qself.is_none() => Handler::Path(idents(&path.path)),
                    syn::Expr::Closure(closure) => Handler::Closure(
                        closure
                            .inputs
                            .iter()
                            .map(|input| match input {
                                syn::Pat::Type(typed) => (typed.span().start().line, Some((*typed.ty).clone())),
                                other => (other.span().start().line, None),
                            })
                            .collect(),
                    ),
                    _ => Handler::Unresolvable,
                };
                self.found.push((line, handler));
            }
            visit::visit_expr_method_call(self, call);
        }

        fn visit_macro(&mut self, mac: &syn::Macro) {
            if last_ident(&mac.path).as_deref() == Some("resource") || registers_routes(mac.tokens.clone()) {
                self.found.push((mac.path.span().start().line, Handler::Unresolvable));
            }
            visit::visit_macro(self, mac);
        }
    }

    let mut registrations = Registrations::default();
    registrations.visit_file(&parse(path, source));
    registrations.found
}

/// The variable a pattern binds: `route` in `route` and `route: &mut Router`.
fn bound_name(pattern: &syn::Pat) -> Option<String> {
    match pattern {
        syn::Pat::Ident(ident) => Some(ident.ident.to_string()),
        syn::Pat::Type(typed) => bound_name(&typed.pat),
        _ => None,
    }
}

/// Route model binding happens for the parameters of a function registered as a route handler.
/// Every registration in `src/` is collected ([`registrations`]), each handler path is resolved to
/// its function through the file's `use`s and the module tree, wherever that function lives, and a
/// parameter whose type mentions an owned model (by value, `Option`, `Result`, any wrapper) is
/// flagged. A registration whose handler cannot be resolved to a function is flagged too.
fn route_bindings(sources: &BTreeMap<String, String>, world: &World) -> Vec<Violation> {
    let mut violations = Vec::new();
    for (path, source) in sources {
        let mut collector = Collector::default();
        collector.visit_file(&parse(path, source));
        let line_of = |line: usize| {
            source
                .lines()
                .nth(line.saturating_sub(1))
                .unwrap_or("")
                .trim()
                .to_owned()
        };
        let module = module_of(path);
        for (line, handler) in registrations(path, source) {
            match handler {
                Handler::Closure(inputs) => {
                    for (input_line, ty) in inputs {
                        if let Some(model) = ty.as_ref().and_then(|ty| owned_in_type(ty, &world.owned)) {
                            violations.push(binding(path, input_line, &model, line_of(input_line)));
                        }
                    }
                }
                Handler::Path(segments) => {
                    let resolved = resolve_path(&segments, &module, &collector.imports)
                        .and_then(|absolute| find_function(&absolute, sources));
                    match resolved {
                        Some((file, function)) => {
                            let lines = sources[&file].lines().collect::<Vec<_>>();
                            for input in &function.sig.inputs {
                                if let syn::FnArg::Typed(typed) = input
                                    && let Some(model) = owned_in_type(&typed.ty, &world.owned)
                                {
                                    let at = typed.span().start().line;
                                    let text = lines
                                        .get(at.saturating_sub(1))
                                        .map_or("", |text| text.trim())
                                        .to_owned();
                                    violations.push(binding(&file, at, &model, text));
                                }
                            }
                        }
                        None => violations.push(binding(path, line, "cannot resolve handler", line_of(line))),
                    }
                }
                Handler::Unresolvable => violations.push(binding(path, line, "cannot resolve handler", line_of(line))),
            }
        }
    }
    violations.sort();
    violations.dedup();
    violations
}

/// Whether macro tokens hold a route registration, at any depth: a `.get(a, b)`-like,
/// `.on(a, b, c)` or `.fallback(a)` call whose handler (last argument) is a multi-segment path
/// (`handlers::show`) or a closure, on any receiver; or with any handler, on a receiver named like
/// a router (`route`, `router`, `routes`, `routing`) or with a literal path (`"/x"`) as its URI.
/// A bare identifier handler on another receiver (`r.get(PATH, show)`) is not caught: it reads
/// like `map.get(key, default)`.
fn registers_routes(tokens: TokenStream) -> bool {
    let tokens = tokens.into_iter().collect::<Vec<_>>();
    tokens.iter().enumerate().any(|(index, token)| match token {
        TokenTree::Ident(ident) if index >= 1 && is_punct(&tokens[index - 1], '.') => {
            let Some(TokenTree::Group(call)) = tokens.get(index + 1) else {
                return false;
            };
            let arguments = arguments(call.stream());
            let name = ident.to_string();
            let arity = match name.as_str() {
                method if ROUTE_METHODS.contains(&method) => 2,
                "on" => 3,
                "fallback" => 1,
                _ => return false,
            };
            if call.delimiter() != Delimiter::Parenthesis || arguments.len() != arity {
                return false;
            }
            let on_router = index >= 2
                && matches!(&tokens[index - 2], TokenTree::Ident(receiver)
                    if matches!(receiver.to_string().as_str(), "route" | "router" | "routes" | "routing"));
            let literal_path = arity > 1
                && matches!(arguments[arity - 2].as_slice(), [TokenTree::Literal(literal)]
                    if string_literal(literal).is_some_and(|uri| uri.starts_with('/')));
            on_router || literal_path || arguments.last().is_some_and(|handler| is_handler(handler))
        }
        TokenTree::Group(group) => registers_routes(group.stream()),
        _ => false,
    })
}

/// A multi-segment path (`handlers::show`) or a closure (`|issue| ..`, `async move || ..`).
fn is_handler(tokens: &[TokenTree]) -> bool {
    let is_path = tokens.iter().any(|token| is_punct(token, ':'))
        && tokens
            .iter()
            .all(|token| matches!(token, TokenTree::Ident(_)) || is_punct(token, ':'));
    let is_closure = tokens
        .iter()
        .find(|token| !matches!(token, TokenTree::Ident(ident) if ident == "async" || ident == "move"))
        .is_some_and(|token| is_punct(token, '|'));
    is_path || is_closure
}

/// The top-level arguments of a call's tokens, split on commas, except those between a closure's
/// `|..|` parameters.
fn arguments(stream: TokenStream) -> Vec<Vec<TokenTree>> {
    let mut arguments = vec![Vec::new()];
    let mut in_parameters = false;
    for token in stream {
        let current = arguments.last().expect("never empty");
        if is_punct(&token, '|') {
            let at_start = current
                .iter()
                .all(|token| matches!(token, TokenTree::Ident(ident) if ident == "async" || ident == "move"));
            if in_parameters {
                in_parameters = false;
            } else if at_start {
                in_parameters = true;
            }
        } else if is_punct(&token, ',') && !in_parameters {
            arguments.push(Vec::new());
            continue;
        }
        arguments.last_mut().expect("never empty").push(token);
    }
    arguments.retain(|argument| !argument.is_empty());
    arguments
}

/// Whether a type is (a reference to) the router.
fn mentions_router(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(reference) => mentions_router(&reference.elem),
        syn::Type::Path(path) => path
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "Router"),
        _ => false,
    }
}

/// The variable a method chain starts from: `route` in `route.middleware(x).get(..)`.
fn receiver_root(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::MethodCall(call) => receiver_root(&call.receiver),
        syn::Expr::Path(path) if path.path.segments.len() == 1 => Some(path.path.segments[0].ident.to_string()),
        syn::Expr::Paren(inner) => receiver_root(&inner.expr),
        syn::Expr::Reference(inner) => receiver_root(&inner.expr),
        _ => None,
    }
}

fn binding(path: &str, line: usize, subject: &str, text: String) -> Violation {
    Violation {
        path: path.to_owned(),
        line,
        rule: "binding",
        subject: subject.to_owned(),
        text,
    }
}

/// `src/a/b.rs` and `src/a/b/mod.rs` as `crate::a::b`; `src/lib.rs` as `crate`.
fn module_of(path: &str) -> Vec<String> {
    let inner = path.trim_start_matches("src/").trim_end_matches(".rs");
    let mut module = vec!["crate".to_owned()];
    module.extend(
        inner
            .split('/')
            .filter(|segment| !matches!(*segment, "lib" | "main" | "mod"))
            .map(str::to_owned),
    );
    module
}

/// The absolute path of a handler path written in `module` with these `use` imports.
fn resolve_path(
    segments: &[String],
    module: &[String],
    imports: &BTreeMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    let (first, rest) = segments.split_first()?;
    let mut absolute = match first.as_str() {
        "crate" => vec!["crate".to_owned()],
        "self" => module.to_vec(),
        "super" => module[..module.len().checked_sub(1)?].to_vec(),
        _ => match imports.get(first) {
            Some(full) => resolve_path(full, module, &BTreeMap::new())?,
            None => {
                let mut local = module.to_vec();
                local.push(first.clone());
                local
            }
        },
    };
    absolute.extend(rest.iter().cloned());
    Some(absolute)
}

/// The function at an absolute path: `fn name` at the top of the module's file, or behind one
/// `pub use` of that file.
fn find_function(absolute: &[String], sources: &BTreeMap<String, String>) -> Option<(String, syn::ItemFn)> {
    let (name, module) = absolute.split_last()?;
    let inner = module.iter().skip(1).cloned().collect::<Vec<_>>().join("/");
    let candidates = if inner.is_empty() {
        vec!["src/lib.rs".to_owned()]
    } else {
        vec![format!("src/{inner}.rs"), format!("src/{inner}/mod.rs")]
    };
    let file = candidates.into_iter().find(|file| sources.contains_key(file))?;
    let parsed = parse(&file, &sources[&file]);
    for item in &parsed.items {
        if let syn::Item::Fn(function) = item
            && function.sig.ident == name
        {
            return Some((file, function.clone()));
        }
    }
    let mut collector = Collector::default();
    collector.visit_file(&parsed);
    let target = collector.imports.get(name)?;
    let target = resolve_path(target, module, &BTreeMap::new())?;
    (target != absolute).then(|| find_function(&target, sources)).flatten()
}
