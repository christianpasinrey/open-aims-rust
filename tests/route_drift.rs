//! Route drift check: the Vue frontend (copied from PHP, untouched) calls routes through the generated
//! Wayfinder files under `resources/js/routes/**` and `resources/js/actions/**`. A route the port serves
//! with another method, URI or parameter name than those files declare would only show up as a 404 in
//! the browser, so this test compares the application's real route table with what the files declare.
//!
//! * Routes the frontend declares and the port does not serve yet are listed, sorted, in
//!   `tests/fixtures/route-drift/not-served.txt`. The list can only shrink: the test fails when a route
//!   that was served disappears, and when the baseline still lists a route that is served now.
//! * Routes PHP has that the port will never serve (parity `n/a`) are in `never-served.txt`, each with its
//!   reason; one that gets served fails the test.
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
    ("GET", "/projects/{slug}/support", "the support widget (HaTRuM's fork)"),
    ("HEAD", "/projects/{slug}/support", "the support widget (HaTRuM's fork)"),
    ("POST", "/projects/{slug}/support", "the support widget (HaTRuM's fork)"),
    (
        "POST",
        "/projects/{slug}/support/rotate",
        "the support widget (HaTRuM's fork)",
    ),
    ("GET", "/support/files/{file}", "the support widget (HaTRuM's fork)"),
    ("HEAD", "/support/files/{file}", "the support widget (HaTRuM's fork)"),
    ("GET", "/widget/v1.js", "the support widget (HaTRuM's fork)"),
    ("HEAD", "/widget/v1.js", "the support widget (HaTRuM's fork)"),
    (
        "OPTIONS",
        "/widget/v1/{key}/tickets",
        "the support widget (HaTRuM's fork)",
    ),
    ("POST", "/widget/v1/{key}/tickets", "the support widget (HaTRuM's fork)"),
    (
        "POST",
        "/issues/{identifier}/comments",
        "the client portal (HaTRuM's fork)",
    ),
    ("POST", "/clients/{client}/preview", "the client portal (HaTRuM's fork)"),
    (
        "DELETE",
        "/clients/{client}/preview",
        "the client portal (HaTRuM's fork)",
    ),
    ("GET", "/portal/invitacion/{token}", "the client portal (HaTRuM's fork)"),
    (
        "HEAD",
        "/portal/invitacion/{token}",
        "the client portal (HaTRuM's fork)",
    ),
    (
        "POST",
        "/portal/invitacion/{token}",
        "the client portal (HaTRuM's fork)",
    ),
    ("GET", "/portal", "the client portal (HaTRuM's fork)"),
    ("HEAD", "/portal", "the client portal (HaTRuM's fork)"),
    ("GET", "/portal/proyectos/{slug}", "the client portal (HaTRuM's fork)"),
    ("HEAD", "/portal/proyectos/{slug}", "the client portal (HaTRuM's fork)"),
    (
        "GET",
        "/portal/tareas/{identifier}",
        "the client portal (HaTRuM's fork)",
    ),
    (
        "HEAD",
        "/portal/tareas/{identifier}",
        "the client portal (HaTRuM's fork)",
    ),
    (
        "POST",
        "/portal/tareas/{identifier}/comentarios",
        "the client portal (HaTRuM's fork)",
    ),
    ("GET", "/portal/ofertas", "the client portal (HaTRuM's fork)"),
    ("HEAD", "/portal/ofertas", "the client portal (HaTRuM's fork)"),
    ("GET", "/portal/ofertas/{number}", "the client portal (HaTRuM's fork)"),
    ("HEAD", "/portal/ofertas/{number}", "the client portal (HaTRuM's fork)"),
    (
        "POST",
        "/portal/ofertas/{number}/paquetes/{package}/aceptar",
        "the client portal (HaTRuM's fork)",
    ),
    (
        "POST",
        "/portal/ofertas/{number}/paquetes/{package}/rechazar",
        "the client portal (HaTRuM's fork)",
    ),
    (
        "GET",
        "/portal/ofertas/{number}/presentacion",
        "an offer's presentation (HaTRuM's fork)",
    ),
    (
        "HEAD",
        "/portal/ofertas/{number}/presentacion",
        "an offer's presentation (HaTRuM's fork)",
    ),
    (
        "GET",
        "/offers/{offer}/presentation/{deck}",
        "an offer's presentation (HaTRuM's fork)",
    ),
    (
        "HEAD",
        "/offers/{offer}/presentation/{deck}",
        "an offer's presentation (HaTRuM's fork)",
    ),
    (
        "POST",
        "/offers/{offer}/presentation/{deck}/share",
        "an offer's presentation (HaTRuM's fork)",
    ),
    (
        "DELETE",
        "/offers/{offer}/presentation/share",
        "an offer's presentation (HaTRuM's fork)",
    ),
    (
        "POST",
        "/api/offers/{offer}/images",
        "an offer's presentation (HaTRuM's fork)",
    ),
    ("GET", "/offers", "the offers (HaTRuM's fork)"),
    ("HEAD", "/offers", "the offers (HaTRuM's fork)"),
    ("POST", "/offers", "the offers (HaTRuM's fork)"),
    ("GET", "/offers/{offer}", "the offers (HaTRuM's fork)"),
    ("HEAD", "/offers/{offer}", "the offers (HaTRuM's fork)"),
    ("PATCH", "/offers/{offer}", "the offers (HaTRuM's fork)"),
    ("POST", "/offers/{offer}/send", "the offers (HaTRuM's fork)"),
    ("POST", "/offers/{offer}/packages", "the offers (HaTRuM's fork)"),
    (
        "PATCH",
        "/offers/{offer}/packages/{package}",
        "the offers (HaTRuM's fork)",
    ),
    (
        "DELETE",
        "/offers/{offer}/packages/{package}",
        "the offers (HaTRuM's fork)",
    ),
    (
        "PUT",
        "/offers/{offer}/packages/{package}/issues",
        "the offers (HaTRuM's fork)",
    ),
    (
        "POST",
        "/offers/{offer}/packages/{package}/sprint",
        "the offers (HaTRuM's fork)",
    ),
    (
        "PUT",
        "/offers/{offer}/packages/{package}/dependencies",
        "the offers (HaTRuM's fork)",
    ),
    ("GET", "/plan", "the offers (HaTRuM's fork)"),
    ("HEAD", "/plan", "the offers (HaTRuM's fork)"),
    ("PUT", "/plan/order", "the offers (HaTRuM's fork)"),
    ("GET", "/clients", "the clients (HaTRuM's fork)"),
    ("HEAD", "/clients", "the clients (HaTRuM's fork)"),
    ("POST", "/clients", "the clients (HaTRuM's fork)"),
    ("GET", "/agents", "agents (HaTRuM's fork)"),
    ("HEAD", "/agents", "agents (HaTRuM's fork)"),
    ("GET", "/agents/confirm-password", "agents (HaTRuM's fork)"),
    ("HEAD", "/agents/confirm-password", "agents (HaTRuM's fork)"),
    ("POST", "/agents", "agents (HaTRuM's fork)"),
    ("POST", "/agents/{agent}/token", "agents (HaTRuM's fork)"),
    ("PUT", "/agents/{agent}/webhook", "agents (HaTRuM's fork)"),
    ("PATCH", "/agents/{agent}", "agents (HaTRuM's fork)"),
    ("POST", "/agents/{agent}/revoke", "agents (HaTRuM's fork)"),
    ("DELETE", "/agents/{agent}", "agents (HaTRuM's fork)"),
    ("PUT", "/agents-instructions", "agents (HaTRuM's fork)"),
    ("GET", "/changes", "the change map (HaTRuM's fork)"),
    ("HEAD", "/changes", "the change map (HaTRuM's fork)"),
    ("GET", "/decide", "the review of the work (HaTRuM's fork)"),
    ("HEAD", "/decide", "the review of the work (HaTRuM's fork)"),
    (
        "POST",
        "/deliveries/{delivery}/approve",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/deliveries/{delivery}/return",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/deliveries/{delivery}/share",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/deliveries/{delivery}/media",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/issues/{identifier}/criteria",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/issues/{identifier}/variants",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/issues/{identifier}/decision",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/ideas/{identifier}/decide",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/questions/{question}/answer",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "GET",
        "/review/media/{delivery}/{media}",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "HEAD",
        "/review/media/{delivery}/{media}",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/portal/tareas/{identifier}/entregas/{delivery}/veredicto",
        "the review of the work (HaTRuM's fork)",
    ),
    (
        "POST",
        "/api/deliveries/{delivery}/media",
        "the review of the work (HaTRuM's fork)",
    ),
    ("GET", "/clients/{client}", "the clients (HaTRuM's fork)"),
    ("HEAD", "/clients/{client}", "the clients (HaTRuM's fork)"),
    ("PATCH", "/clients/{client}", "the clients (HaTRuM's fork)"),
    ("POST", "/clients/{client}/archive", "the clients (HaTRuM's fork)"),
    (
        "PUT",
        "/clients/{client}/projects/{project}",
        "the clients (HaTRuM's fork)",
    ),
    (
        "DELETE",
        "/clients/{client}/projects/{project}",
        "the clients (HaTRuM's fork)",
    ),
    ("POST", "/clients/{client}/invitations", "the clients (HaTRuM's fork)"),
    (
        "DELETE",
        "/clients/{client}/contacts/{user}",
        "the clients (HaTRuM's fork)",
    ),
    (
        "HEAD",
        "/projects/{slug}/backlog",
        "the product backlog (HaTRuM's fork)",
    ),
    ("GET", "/projects/{slug}/backlog", "the product backlog (HaTRuM's fork)"),
    (
        "PUT",
        "/projects/{slug}/backlog/order",
        "the order of the product backlog (HaTRuM's fork)",
    ),
    (
        "POST",
        "/cycles/{number}/close",
        "closes a sprint (HaTRuM's fork, ruling D134)",
    ),
    (
        "GET",
        "/settings/developer/confirm-password",
        "confirms the password before a personal token is created (ruling D124)",
    ),
    (
        "HEAD",
        "/settings/developer/confirm-password",
        "confirms the password before a personal token is created (ruling D124)",
    ),
    ("POST", "/inbox/read", "marks the whole inbox as read (from the fork)"),
    ("GET", "/files/{kind}/{id}", "private attachments (ruling D126)"),
    ("HEAD", "/files/{kind}/{id}", "private attachments (ruling D126)"),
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

    let never = read_list("never-served.txt");
    let wrongly_listed: Vec<String> = never
        .iter()
        .filter(|route| served.contains(*route) || !frontend.contains(*route))
        .map(label)
        .collect();
    assert!(
        wrongly_listed.is_empty(),
        "never-served.txt lists routes that are served now or that no Wayfinder file declares; remove them:\n  {}",
        wrongly_listed.join("\n  ")
    );
    let not_served: BTreeSet<Route> = not_served.difference(&never).cloned().collect();

    let baseline = read_list("not-served.txt");
    let ported: Vec<String> = baseline.difference(&not_served).map(label).collect();
    let lost: Vec<String> = not_served.difference(&baseline).map(label).collect();
    assert!(
        ported.is_empty() && lost.is_empty(),
        "tests/fixtures/route-drift/not-served.txt is out of date.\n\
         Served now (or moved to never-served.txt), delete from the baseline (the task that ports a route updates \
         the baseline in the same commit):\n  {}\n\
         Declared by the frontend, not served and not in the baseline (a route that was served disappeared, or a \
         Wayfinder file changed):\n  {}",
        ported.join("\n  "),
        lost.join("\n  ")
    );
}

/// One of the files in `tests/fixtures/route-drift/`: `METHOD /uri` per line, optionally followed by
/// `  # reason`, sorted by method then URI and without duplicates.
fn read_list(name: &str) -> BTreeSet<Route> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/route-drift")
        .join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let listed: Vec<Route> = text
        .lines()
        .map(|line| parse_line(line.split("  #").next().unwrap_or(line).trim()))
        .collect();
    let routes: BTreeSet<Route> = listed.iter().cloned().collect();
    let misplaced = listed.iter().zip(&routes).find(|(listed, sorted)| listed != sorted);
    assert!(
        listed.len() == routes.len() && misplaced.is_none(),
        "{} must hold one `METHOD /uri` per line, sorted (by method, then URI) and without duplicates; \
         first line out of place: {:?}",
        path.display(),
        misplaced
    );
    routes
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
    let definition_marker = Regex::new(r"\.definition\s*=").expect("valid pattern");
    let verb = Regex::new(r#""(\w+)""#).expect("valid pattern");

    let mut routes = BTreeSet::new();
    let mut declared = 0;
    let mut parsed = 0;
    for dir in ["routes", "actions"] {
        for file in typescript_files(&root.join(dir)) {
            let source = fs::read_to_string(&file).expect("readable source");
            declared += definition_marker.find_iter(&source).count();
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
