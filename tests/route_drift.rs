//! Route drift check: the Vue frontend (copied from PHP, untouched) calls routes through the generated
//! Wayfinder files under `resources/js/routes/**` and `resources/js/actions/**`. A route the port serves
//! with another method, URI or parameter name than those files declare would only show up as a 404 in
//! the browser, so this test compares the application's real route table with what the files declare.
//!
//! * Routes the frontend declares and the port does not serve yet are listed, sorted, in
//!   `tests/fixtures/route-drift/not-served.txt`. The list can only shrink: the test fails when a route
//!   that was served disappears, and when the baseline still lists a route that is served now.
//! * A route served with another parameter name than the Wayfinder file is a mismatch: always an error.
//! * A route the port serves that no Wayfinder file declares must be in `RUST_ONLY`, with its reason.
//!
//! Pure file parsing plus the in-process route table: no database, no network.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

/// Verbs `Router::any` registers (`["ANY"]` in the route table).
const ANY: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

/// Routes the port serves that PHP's Wayfinder files do not declare (parity.md section 1.15).
const RUST_ONLY: &[(&str, &str, &str)] = &[
    ("POST", "/broadcasting/auth", "framework-provided channel authorisation"),
    (
        "GET",
        "/_workflow/resume",
        "framework-provided durable workflow resume URL",
    ),
    (
        "HEAD",
        "/_workflow/resume",
        "framework-provided durable workflow resume URL",
    ),
    (
        "POST",
        "/_workflow/resume",
        "framework-provided durable workflow resume URL",
    ),
    (
        "POST",
        "/oauth/revoke",
        "RFC 7009 revocation, an addition with no PHP counterpart",
    ),
    (
        "GET",
        "/mcp",
        "the 405 handler for the non-POST methods (PHP lists GET and DELETE separately)",
    ),
    ("HEAD", "/mcp", "the 405 handler for the non-POST methods"),
    ("PUT", "/mcp", "the 405 handler for the non-POST methods"),
    ("PATCH", "/mcp", "the 405 handler for the non-POST methods"),
    ("DELETE", "/mcp", "the 405 handler for the non-POST methods"),
    (
        "POST",
        "/mcp",
        "the MCP endpoint: PHP registers it with laravel/mcp, outside Wayfinder",
    ),
    (
        "GET",
        "/{fallback}",
        "unmatched web routes abort 404 (rendered as the Inertia Error page)",
    ),
    (
        "HEAD",
        "/{fallback}",
        "unmatched web routes abort 404 (rendered as the Inertia Error page)",
    ),
];

type Route = (String, String);

#[test]
fn the_routes_match_what_the_frontend_declares() {
    let frontend = frontend_routes();
    let served = served_routes();

    // Same method and shape (`{}` for every parameter) but another parameter name: a mismatch.
    let mut mismatches = Vec::new();
    for route in frontend.difference(&served) {
        if let Some(other) = served.iter().find(|candidate| shape(candidate) == shape(route)) {
            mismatches.push(format!(
                "{} {}: the frontend declares {}, the port serves {}",
                route.0, route.1, route.1, other.1
            ));
        }
    }
    assert!(
        mismatches.is_empty(),
        "routes whose parameter names differ from the Wayfinder files (the frontend passes arguments by those names):\n  {}",
        mismatches.join("\n  ")
    );

    let not_served: BTreeSet<Route> = frontend
        .difference(&served)
        .filter(|route| !served.iter().any(|candidate| shape(candidate) == shape(route)))
        .cloned()
        .collect();
    let extra: BTreeSet<Route> = served.difference(&frontend).cloned().collect();

    let allowed: BTreeSet<Route> = RUST_ONLY
        .iter()
        .map(|(method, uri, _)| ((*method).to_owned(), (*uri).to_owned()))
        .collect();
    let unexplained: Vec<String> = extra.difference(&allowed).map(label).collect();
    assert!(
        unexplained.is_empty(),
        "routes the port serves that no Wayfinder file declares (PHP has no such route). Port them with the PHP \
         URI, or add them to RUST_ONLY with the reason:\n  {}",
        unexplained.join("\n  ")
    );
    let stale: Vec<String> = allowed.difference(&extra).map(label).collect();
    assert!(
        stale.is_empty(),
        "RUST_ONLY lists routes that are no longer served as Rust-only; remove them:\n  {}",
        stale.join("\n  ")
    );

    let path = baseline_path();
    let baseline_text = fs::read_to_string(&path).expect("the baseline file exists");
    let baseline: BTreeSet<Route> = baseline_text.lines().map(parse_line).collect();
    let listed: Vec<&str> = baseline_text.lines().collect();
    let sorted: Vec<String> = baseline.iter().map(label).collect();
    let misplaced = listed.iter().zip(&sorted).find(|(listed, sorted)| listed != sorted);
    assert!(
        listed.len() == sorted.len() && misplaced.is_none(),
        "{} must hold one `METHOD /uri` per line, sorted (by method, then URI) and without duplicates; \
         first line out of place: {:?}",
        path.display(),
        misplaced
    );

    let ported: Vec<String> = baseline.difference(&not_served).map(label).collect();
    let lost: Vec<String> = not_served.difference(&baseline).map(label).collect();
    assert!(
        ported.is_empty() && lost.is_empty(),
        "tests/fixtures/route-drift/not-served.txt is out of date.\n\
         Served now, delete from the baseline (the task that ports a route updates the baseline in the same commit):\n  {}\n\
         Declared by the frontend, not served and not in the baseline (a route that was served disappeared, or a \
         Wayfinder file changed):\n  {}",
        ported.join("\n  "),
        lost.join("\n  ")
    );
}

/// `METHOD /uri`, the baseline's line format.
fn label(route: &Route) -> String {
    format!("{} {}", route.0, route.1)
}

fn parse_line(line: &str) -> Route {
    let (method, uri) = line
        .split_once(' ')
        .unwrap_or_else(|| panic!("bad baseline line `{line}`"));
    (method.to_owned(), uri.to_owned())
}

fn baseline_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/route-drift/not-served.txt")
}

/// The method and the URI with every parameter name erased.
fn shape(route: &Route) -> (String, String) {
    static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{[^}]*\}").expect("valid pattern"));
    (route.0.clone(), PLACEHOLDER.replace_all(&route.1, "{}").into_owned())
}

/// The `(METHOD, uri)` pairs of the in-process route table, `{*name}` normalised to `{name}` as
/// Wayfinder writes it and `ANY` expanded.
fn served_routes() -> BTreeSet<Route> {
    let app = app::create();
    let wildcard = Regex::new(r"\{\*(\w+)\}").expect("valid pattern");
    let mut routes = BTreeSet::new();
    for info in app.routes().iter() {
        let uri = wildcard.replace_all(&info.uri, "{$1}").into_owned();
        for method in &info.methods {
            if method.eq_ignore_ascii_case("ANY") {
                routes.extend(ANY.iter().map(|verb| ((*verb).to_owned(), uri.clone())));
            } else {
                routes.insert((method.to_uppercase(), uri.clone()));
            }
        }
    }
    routes
}

/// Every `.definition = { methods: [...], url: '...' }` the generated files declare. The files are
/// machine-generated and regular; a file with a `.definition` the pattern cannot read fails the count check.
fn frontend_routes() -> BTreeSet<Route> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/js");
    let definition =
        Regex::new(r#"\.definition\s*=\s*\{\s*methods:\s*\[([^\]]*)\],\s*url:\s*'([^']*)'"#).expect("valid pattern");
    let verb = Regex::new(r#""(\w+)""#).expect("valid pattern");

    let mut routes = BTreeSet::new();
    let mut declared = 0;
    let mut parsed = 0;
    for dir in ["routes", "actions"] {
        for file in typescript_files(&root.join(dir)) {
            let source = fs::read_to_string(&file).expect("readable source");
            declared += source.matches(".definition =").count();
            for captures in definition.captures_iter(&source) {
                parsed += 1;
                for method in verb.captures_iter(&captures[1]) {
                    routes.insert((method[1].to_uppercase(), captures[2].to_owned()));
                }
            }
        }
    }
    assert!(
        parsed > 0,
        "no Wayfinder definition found under resources/js/{{routes,actions}}"
    );
    assert_eq!(
        declared, parsed,
        "a `.definition` in the Wayfinder files has a shape this test cannot read"
    );
    routes
}

fn typescript_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display())) {
        let path = entry.expect("readable entry").path();
        if path.is_dir() {
            files.extend(typescript_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "ts") {
            files.push(path);
        }
    }
    files
}
