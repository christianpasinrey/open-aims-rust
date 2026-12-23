//! Task 3.7: the initiatives web routes (PHP's `InitiativeListController`, `InitiativeDetailController`
//! and `InitiativeWriteController`). PHP has no test for them: the contract is what the PHP app
//! answered and left behind in `tools/reference/sections/p3-7-initiatives.php`.
//!
//! The dataset below is that section's, step by step and minute by minute: keep the two in sync.
//! PHP shows any user as an owner, lead or member; the port shows a user only while a member of the
//! workspace (D46), so the pages are compared with PHP's after taking out the users who are not
//! members (`hide`) and numbering the ids again.

mod support;

use std::collections::{BTreeMap, HashMap};

use app::models::User;
use app::modules::initiatives::models::{Initiative, InitiativeMember, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::projects::models::Project;
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::workspaces::models::{Workspace, WorkspaceMember};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use regex::Regex;
use serde_json::{Map, Value, json};
use support::join;
use support::normalize::normalize as normalize_ids;

/// The Inertia `name` prop is the app name; the PHP fixtures were captured with `APP_NAME=Dermolinear`.
fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

fn base() -> Timestamp {
    "2026-03-02T09:00:00Z".parse().unwrap()
}

/// `$p37_at($minute)`.
fn at(app: &Application, minute: i64) {
    app.travel_to(base() + minute.minutes());
}

/// The clock of the section's requests: 2026-03-10 12:00 UTC, then a minute per write case.
const REQUESTS: &str = "2026-03-10T12:00:00Z";

fn day(date: &str) -> Date {
    date.parse().unwrap()
}

fn instant(text: &str) -> Timestamp {
    text.parse().unwrap()
}

const DEFAULT_STATES: [(&str, &str, &str); 6] = [
    ("Triage", "triage", "#94a3b8"),
    ("Backlog", "backlog", "#64748b"),
    ("Todo", "unstarted", "#475569"),
    ("In Progress", "started", "#facc15"),
    ("Done", "completed", "#10b981"),
    ("Canceled", "canceled", "#ef4444"),
];

// ---------------------------------------------------------------------------------------------
// The dataset of the dump section

struct World {
    users: HashMap<&'static str, User>,
    a: Workspace,
    projects: HashMap<&'static str, Project>,
    inits: HashMap<&'static str, Initiative>,
}

#[derive(Default)]
struct Spec {
    description: Option<String>,
    state: &'static str,
    owner: Option<&'static str>,
    parent: Option<&'static str>,
    color: Option<&'static str>,
    icon: Option<&'static str>,
    start: Option<&'static str>,
    target: Option<&'static str>,
    completed: Option<&'static str>,
    sort_order: u32,
}

async fn initiative(
    workspace: &Workspace,
    users: &HashMap<&'static str, User>,
    inits: &HashMap<&'static str, Initiative>,
    name: &str,
    slug: &str,
    spec: Spec,
) -> laravel::Result<Initiative> {
    let mut draft = Initiative::factory()
        .create()
        .workspace_id(workspace.id)
        .name(name)
        .slug(slug)
        .state(spec.state)
        .sort_order(spec.sort_order);
    if let Some(text) = spec.description {
        draft = draft.description(text);
    }
    if let Some(who) = spec.owner {
        draft = draft.owner_user_id(users[who].id);
    }
    if let Some(parent) = spec.parent {
        draft = draft.parent_initiative_id(inits[parent].id);
    }
    if let Some(color) = spec.color {
        draft = draft.color(color);
    }
    if let Some(icon) = spec.icon {
        draft = draft.icon(icon);
    }
    if let Some(start) = spec.start {
        draft = draft.start_date(day(start));
    }
    if let Some(target) = spec.target {
        draft = draft.target_date(day(target));
    }
    if let Some(completed) = spec.completed {
        draft = draft.completed_at(instant(completed));
    }
    draft.await
}

impl World {
    async fn new(app: &Application) -> laravel::Result<Self> {
        at(app, 1);
        let mut users = HashMap::new();
        for (key, name, email) in [
            ("ola", "Ola Owner", "ola@init.test"),
            ("mia", "Mia Member", "mia@init.test"),
            ("leo", "Leo Leaver", "leo@init.test"),
            ("gus", "Gus Guest", "gus@init.test"),
            ("dan", "Dan Admin", "dan@init.test"),
            ("eve", "Eve Elsewhere", "eve@init.test"),
            ("ben", "Ben Beta", "ben@init.test"),
            ("zed", "Zed Empty", "zed@init.test"),
        ] {
            users.insert(
                key,
                create!(User::factory() { name: name, email: email, email_verified_at: laravel::now() }).await?,
            );
        }

        at(app, 2);
        let mut workspaces = Vec::new();
        for (name, slug, owner, members) in [
            (
                "Init Lab",
                "p37-init-lab",
                "ola",
                vec![
                    ("ola", "owner"),
                    ("mia", "member"),
                    ("leo", "member"),
                    ("gus", "guest"),
                    ("dan", "admin"),
                ],
            ),
            (
                "Beta Init",
                "p37-beta-init",
                "ben",
                vec![("ben", "owner"), ("eve", "member")],
            ),
            ("Empty Init", "p37-empty-init", "zed", vec![("zed", "owner")]),
        ] {
            let workspace = create!(Workspace::factory() {
                name: name,
                slug: slug,
                owner: &users[owner],
                join_policy: "request",
            })
            .await?;
            for (who, role) in members {
                join(&workspace, &users[who], role).await?;
            }
            workspaces.push(workspace);
        }
        let [a, b, _c]: [Workspace; 3] = workspaces.try_into().unwrap();

        at(app, 3);
        let core = create!(Team::factory() { workspace: &a, name: "Core", key: "PRJ", color: "#6366f1" }).await?;
        let mut states = HashMap::new();
        for (position, (name, kind, color)) in (0_u16..).zip(DEFAULT_STATES) {
            states.insert(
                name,
                create!(WorkflowState::factory() {
                    team: &core,
                    name: name,
                    kind: kind,
                    color: color,
                    position: position,
                })
                .await?,
            );
        }

        at(app, 4);
        let mut projects = HashMap::new();
        for (key, workspace, owner, name, slug, state, lead, color, icon, target) in [
            (
                "alpha",
                &a,
                "ola",
                "Alpha",
                "alpha",
                "started",
                Some("mia"),
                Some("#0ea5e9"),
                Some("rocket"),
                Some("2026-04-01"),
            ),
            (
                "beta",
                &a,
                "ola",
                "Beta",
                "beta",
                "planned",
                Some("leo"),
                Some("#f97316"),
                None,
                None,
            ),
            ("gamma", &a, "ola", "Gamma", "gamma", "backlog", None, None, None, None),
            ("delta", &a, "ola", "Delta", "delta", "started", None, None, None, None),
            (
                "free",
                &a,
                "ola",
                "Free",
                "free",
                "backlog",
                None,
                Some("#a855f7"),
                Some("globe"),
                None,
            ),
            (
                "zeta",
                &a,
                "ola",
                "Zeta",
                "zeta",
                "backlog",
                Some("ola"),
                None,
                None,
                None,
            ),
            (
                "bproj",
                &b,
                "ben",
                "B Project",
                "p37-bproj",
                "backlog",
                Some("ben"),
                None,
                None,
                None,
            ),
        ] {
            let mut draft = Project::factory()
                .create()
                .workspace_id(workspace.id)
                .name(name)
                .slug(slug)
                .state(state)
                .creator_user_id(users[owner].id);
            if let Some(lead) = lead {
                draft = draft.lead_user_id(users[lead].id);
            }
            if let Some(color) = color {
                draft = draft.color(color);
            }
            if let Some(icon) = icon {
                draft = draft.icon(icon);
            }
            if let Some(target) = target {
                draft = draft.target_date(day(target));
            }
            projects.insert(key, draft.await?);
        }

        at(app, 5);
        let mut number = 0_u64;
        let mut issue = async |project: &str, state: &str, completed: Option<&str>, archived: bool, trashed: bool| {
            number += 1;
            let mut draft = Issue::factory()
                .in_team(&core, &states[state], &users["ola"])
                .create()
                .number(number)
                .title(format!("Issue {number}"))
                .project_id(projects[project].id);
            if let Some(completed) = completed {
                draft = draft.completed_at(instant(completed));
            }
            if archived {
                draft = draft.archived_at(instant("2026-03-01T12:00:00Z"));
            }
            let mut made = draft.await?;
            if trashed {
                update!(made {
                    deleted_at: laravel::now()
                })
                .await?;
            }
            Ok::<_, laravel::Error>(())
        };
        let done = Some("2026-03-01T10:00:00Z");
        issue("alpha", "Done", done, false, false).await?;
        issue("alpha", "Done", Some("2026-03-01T11:00:00Z"), true, false).await?;
        issue("alpha", "Todo", None, false, false).await?;
        issue("alpha", "Todo", None, false, true).await?;
        issue("beta", "Done", done, false, false).await?;
        issue("beta", "Todo", None, false, false).await?;
        issue("beta", "In Progress", None, false, false).await?;
        issue("zeta", "Done", done, false, false).await?;
        for _ in 0..7 {
            issue("zeta", "Todo", None, false, false).await?;
        }
        let mut core = core;
        update!(core { issue_counter: number }).await?;

        at(app, 6);
        let long = format!(
            "Crecimiento del ñandú <b>sin límites</b>: {}El final.",
            "una descripción larguísima que sigue y sigue. ".repeat(8)
        );
        let mut inits: HashMap<&'static str, Initiative> = HashMap::new();
        macro_rules! init {
            ($key:literal, $ws:expr, $name:literal, $slug:literal, $spec:expr) => {{
                let made = initiative($ws, &users, &inits, $name, $slug, $spec).await?;
                inits.insert($key, made);
            }};
        }
        init!(
            "binit",
            &b,
            "B Init",
            "b-init",
            Spec {
                state: "active",
                owner: Some("ben"),
                ..Spec::default()
            }
        );
        init!(
            "growth",
            &a,
            "Growth",
            "growth",
            Spec {
                description: Some(long),
                state: "active",
                owner: Some("ola"),
                color: Some("#0ea5e9"),
                icon: Some("rocket"),
                start: Some("2026-01-01"),
                target: Some("2026-12-31"),
                ..Spec::default()
            }
        );
        init!(
            "platform",
            &a,
            "Platform",
            "platform",
            Spec {
                description: Some("Short".to_owned()),
                state: "planned",
                owner: Some("leo"),
                parent: Some("growth"),
                sort_order: 1,
                ..Spec::default()
            }
        );
        init!(
            "sub",
            &a,
            "Platform Sub",
            "sub",
            Spec {
                state: "active",
                parent: Some("platform"),
                ..Spec::default()
            }
        );
        init!(
            "retro",
            &a,
            "Retro",
            "retro",
            Spec {
                description: Some(String::new()),
                state: "completed",
                color: Some("#64748b"),
                completed: Some("2026-02-20T10:00:00Z"),
                ..Spec::default()
            }
        );
        init!(
            "dropped",
            &a,
            "Dropped",
            "dropped",
            Spec {
                state: "canceled",
                owner: Some("mia"),
                completed: Some("2026-02-10T08:30:00Z"),
                sort_order: 5,
                ..Spec::default()
            }
        );
        init!(
            "another",
            &a,
            "Another",
            "another",
            Spec {
                state: "active",
                owner: Some("mia"),
                ..Spec::default()
            }
        );
        init!(
            "half",
            &a,
            "Half",
            "half",
            Spec {
                state: "planned",
                sort_order: 3,
                ..Spec::default()
            }
        );
        init!(
            "orphan",
            &a,
            "Orphan",
            "orphan",
            Spec {
                state: "active",
                owner: Some("eve"),
                parent: Some("binit"),
                sort_order: 2,
                ..Spec::default()
            }
        );
        init!(
            "zkid",
            &a,
            "Zed Kid",
            "zkid",
            Spec {
                state: "planned",
                parent: Some("growth"),
                color: Some("#ec4899"),
                icon: Some("star"),
                ..Spec::default()
            }
        );
        init!(
            "att",
            &a,
            "Att",
            "att",
            Spec {
                state: "planned",
                ..Spec::default()
            }
        );
        init!(
            "upd",
            &a,
            "Upd",
            "upd",
            Spec {
                state: "planned",
                ..Spec::default()
            }
        );
        init!(
            "finished",
            &a,
            "Finished",
            "finished",
            Spec {
                state: "completed",
                completed: Some("2026-01-10T08:00:00Z"),
                ..Spec::default()
            }
        );

        at(app, 7);
        for (initiative, project, order) in [
            ("growth", "alpha", 1_u32),
            ("growth", "beta", 2),
            ("growth", "gamma", 3),
            ("growth", "delta", 9),
            ("growth", "bproj", 20),
            ("platform", "beta", 1),
            ("platform", "alpha", 1),
            ("half", "zeta", 1),
            ("dropped", "free", 0),
        ] {
            create!(InitiativeProject::factory() {
                initiative_id: inits[initiative].id,
                project_id: projects[project].id,
                sort_order: order,
            })
            .await?;
        }

        at(app, 8);
        for (who, role) in [("mia", "lead"), ("leo", "member"), ("eve", "member")] {
            create!(InitiativeMember::factory() {
                initiative_id: inits["growth"].id,
                user_id: users[who].id,
                role: role,
                joined_at: laravel::now(),
            })
            .await?;
        }

        at(app, 9);
        let mut delta = projects["delta"].clone();
        update!(delta {
            deleted_at: laravel::now()
        })
        .await?;

        app.travel_to(instant(REQUESTS));
        Ok(Self {
            users,
            a,
            projects,
            inits,
        })
    }

    async fn leo_leaves(&self) -> laravel::Result<()> {
        WorkspaceMember::query()
            .filter(WorkspaceMember::workspace_id.eq(self.a.id) & WorkspaceMember::user_id.eq(self.users["leo"].id))
            .delete()
            .await?;
        Ok(())
    }

    /// `@user.<who>`, `@init.<slug>` and `@project.<slug>` as the id now.
    fn id_of(&self, reference: &str) -> u64 {
        let (kind, name) = reference.split_once('.').expect("kind.name");
        match kind {
            "user" => self.users[name].id,
            "init" => self.inits[name].id,
            "project" => self.projects[name].id,
            other => panic!("no kind {other}"),
        }
    }

    /// A body value of the fixture: `@kind.name` is an id, `#@kind.name` the id as text.
    fn resolve(&self, value: &Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.iter().map(|item| self.resolve(item)).collect()),
            Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), self.resolve(v))).collect()),
            Value::String(text) if text.starts_with("#@") => json!(self.id_of(&text[2..]).to_string()),
            Value::String(text) if text.starts_with('@') => json!(self.id_of(&text[1..])),
            other => other.clone(),
        }
    }

    /// The `@kind.name` inside a URI.
    fn resolve_uri(&self, uri: &str) -> String {
        Regex::new(r"@(user|init|project)\.([a-z]+)")
            .unwrap()
            .replace_all(uri, |found: &regex::Captures| {
                self.id_of(&format!("{}.{}", &found[1], &found[2])).to_string()
            })
            .into_owned()
    }
}

// ---------------------------------------------------------------------------------------------
// Comparing with the fixtures

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

thread_local! {
    static HOST: Regex = Regex::new(r"^https?://[^/]+").unwrap();
    static RANDOM: Regex = Regex::new(r"-[a-z0-9]{6}$").unwrap();
    static OWNER: Regex = Regex::new(r"owner=\d+").unwrap();
}

/// The random suffix of a new slug, as the dump wrote it.
fn unrandom(text: &str) -> String {
    RANDOM.with(|re| re.replace(text, "-<rand>").into_owned())
}

/// The host differs, the random suffix of a slug and the id after `owner=` are not stable, and
/// Symfony sorts the query parameters. The suffix is scrubbed only where a slug can be: a `slug`
/// key and a path or URL, as the PHP side scrubs `slug` keys (review 3.7 M2: names, descriptions
/// and colours ending like `-abc123` are compared as they are).
fn scrub(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            let text = HOST.with(|re| re.replace(text, "http://<host>").into_owned());
            let text = if text.starts_with('/') || text.starts_with("http") {
                unrandom(&text)
            } else {
                text
            };
            // Symfony writes the brackets of an array parameter `%5B0%5D`; the port keeps what was sent.
            let text = text.replace("%5B0%5D", "[]").replace("%5B%5D", "[]");
            let text = OWNER.with(|re| re.replace_all(&text, "owner=<id>").into_owned());
            Value::String(match text.split_once('?') {
                Some((path, query)) if path.starts_with('/') => {
                    let mut pairs: Vec<&str> = query.split('&').collect();
                    pairs.sort_unstable();
                    format!("{path}?{}", pairs.join("&"))
                }
                _ => text,
            })
        }
        Value::Array(items) => Value::Array(items.iter().map(scrub).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| match (k.as_str(), v) {
                    ("slug", Value::String(slug)) => (k.clone(), Value::String(unrandom(slug))),
                    _ => (k.clone(), scrub(v)),
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The page as `{component, props, url}`, without the `head` prop.
fn page_document(response: &TestResponse) -> Value {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    json!({ "component": page.component, "props": props, "url": page.url })
}

/// A page, normalized as the dump does, with `filters.owner` named by the user it is the id of.
async fn page(app: &Application, world: &World, who: &str, uri: &str) -> Value {
    let response = app.get(world.resolve_uri(uri)).acting_as(&world.users[who]).await;
    response.assert_ok();
    let mut document = page_document(&response);
    if let Some(owner) = document["props"]["filters"]["owner"].as_u64() {
        for (key, user) in &world.users {
            if user.id == owner {
                document["props"]["filters"]["owner"] = json!(format!("<user:{key}>"));
            }
        }
    }
    scrub(&normalize_ids(&document))
}

/// PHP names any user it finds; the port only the members. `emails` are the users who are not
/// members: an object with one of those emails becomes `null` where it stands and goes from a list.
fn hide(value: &mut Value, emails: &[&str]) {
    let is_user = |value: &Value| {
        value
            .get("email")
            .and_then(Value::as_str)
            .is_some_and(|email| emails.contains(&email))
    };
    match value {
        Value::Array(items) => {
            items.retain(|item| !is_user(item));
            items.iter_mut().for_each(|item| hide(item, emails));
        }
        Value::Object(map) => {
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if is_user(&map[&key]) {
                    map.insert(key, Value::Null);
                } else {
                    hide(map.get_mut(&key).unwrap(), emails);
                }
            }
        }
        _ => {}
    }
}

/// Numbers the `<id:kind:n>` placeholders again, by first appearance, after a user was taken out.
fn renumber(value: &mut Value) {
    fn walk(value: &mut Value, seen: &mut HashMap<String, Vec<String>>) {
        match value {
            Value::String(text) => {
                let Some(inner) = text.strip_prefix("<id:").and_then(|rest| rest.strip_suffix('>')) else {
                    return;
                };
                let (kind, _) = inner.rsplit_once(':').unwrap();
                let (kind, old) = (kind.to_owned(), text.clone());
                let list = seen.entry(kind.clone()).or_default();
                let position = list.iter().position(|known| *known == old).unwrap_or_else(|| {
                    list.push(old);
                    list.len() - 1
                });
                *text = format!("<id:{kind}:{}>", position + 1);
            }
            Value::Array(items) => items.iter_mut().for_each(|item| walk(item, seen)),
            Value::Object(map) => map.values_mut().for_each(|item| walk(item, seen)),
            _ => {}
        }
    }
    walk(value, &mut HashMap::new());
}

fn differences(actual: &Value, expected: &Value) -> Vec<String> {
    let mut out = Vec::new();
    support::normalize::differences_between("", actual, expected, &mut out);
    out
}

/// Asserts equality of values and then of key order (the pretty JSON).
fn assert_same(actual: &Value, expected: &Value, what: &str) {
    let found = differences(actual, expected);
    assert!(
        found.is_empty(),
        "{what}: differs from the PHP fixture:\n{}",
        found.join("\n")
    );
    assert_eq!(
        serde_json::to_string_pretty(actual).unwrap(),
        serde_json::to_string_pretty(expected).unwrap(),
        "{what}: same values, but the keys are not in PHP's order"
    );
}

/// PHP's page of a case, as the port shows it: the users who are not members are left out.
fn php_page(case: &Value, hidden: &[&str]) -> Value {
    let mut expected = scrub(&case["page"]);
    hide(&mut expected, hidden);
    renumber(&mut expected);
    expected
}

/// Eve belongs to another workspace only, Leo to this one until he leaves.
const NOT_MEMBERS: [&str; 1] = ["eve@init.test"];
const NOT_MEMBERS_AFTER: [&str; 2] = ["eve@init.test", "leo@init.test"];

// ---------------------------------------------------------------------------------------------
// The read pages

#[laravel::test(app = app_named_like_php)]
async fn the_index_matches_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for case in fixture("inertia-initiatives-index.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let who = match name {
            "empty_workspace" => "zed",
            "as_guest" => "gus",
            _ => "ola",
        };
        let actual = page(&app, &world, who, case["uri"].as_str().unwrap()).await;
        assert_same(&actual, &php_page(case, &NOT_MEMBERS), name);
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_show_page_matches_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for case in fixture("inertia-initiatives-show.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let who = if name == "growth_as_guest" { "gus" } else { "ola" };
        let actual = page(&app, &world, who, case["uri"].as_str().unwrap()).await;
        assert_same(&actual, &php_page(case, &NOT_MEMBERS), name);
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_not_found_answers_match_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for case in fixture("initiatives-read-errors.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let who = if name == "own_slug_in_an_empty_workspace" {
            "zed"
        } else {
            "ola"
        };
        let response = app
            .get(case["uri"].as_str().unwrap())
            .acting_as(&world.users[who])
            .header("accept", "application/json")
            .await;
        assert_eq!(
            u64::from(response.status().as_u16()),
            case["status"].as_u64().unwrap(),
            "{name}: status"
        );
        // The framework words its own "method not supported" and PHP's JSON has no body for a page.
        if let Some(message) = case["body"]["message"]
            .as_str()
            .filter(|m| !m.starts_with("The GET method"))
        {
            assert_eq!(response.json()["message"], message, "{name}: message");
        }
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn a_member_who_left_is_shown_nowhere(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    world.leo_leaves().await?;
    for case in fixture("inertia-initiatives-left.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let actual = page(&app, &world, "ola", case["uri"].as_str().unwrap()).await;
        let expected = php_page(case, &NOT_MEMBERS_AFTER);
        assert_same(&actual, &expected, name);
        let text = actual.to_string();
        for email in NOT_MEMBERS_AFTER {
            assert!(!text.contains(email), "{name} names {email}");
        }
    }
    Ok(())
}

#[laravel::test]
async fn the_pages_open_for_every_role(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for who in ["ola", "dan", "mia", "gus"] {
        for uri in ["/initiatives", "/initiatives/growth"] {
            app.get(uri).acting_as(&world.users[who]).await.assert_ok();
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The writes

/// The initiatives of both workspaces by position and every link, as the dump's `$p37_snap`.
async fn snapshot(world: &World) -> laravel::Result<(Vec<Value>, BTreeMap<String, Value>, u64)> {
    let mut emails: HashMap<u64, String> = HashMap::new();
    for user in world.users.values() {
        emails.insert(user.id, user.email.clone());
    }
    let rows = Initiative::query().order_by(Initiative::id).get().await?;
    let position: HashMap<u64, usize> = rows.iter().enumerate().map(|(i, row)| (row.id, i)).collect();
    let slugs: HashMap<u64, String> = rows.iter().map(|row| (row.id, row.slug.clone())).collect();
    let ts = |at: Option<Timestamp>| at.map_or(Value::Null, |at| json!(at.to_string()));
    let initiatives = rows
        .iter()
        .map(|row| {
            json!({
                "workspace": if row.workspace_id == world.a.id { "a" } else { "b" },
                "slug": unrandom(&row.slug),
                "name": row.name,
                "description": row.description,
                "color": row.color,
                "icon": row.icon,
                "state": row.state,
                "owner": row.owner_user_id.map(|id| emails[&id].clone()),
                "parent": row.parent_initiative_id.map(|id| unrandom(&slugs[&id])),
                "start_date": row.start_date.map(|day| day.to_string()),
                "target_date": row.target_date.map(|day| day.to_string()),
                "completed_at": ts(row.completed_at),
                "sort_order": row.sort_order,
                "created_at": ts(row.created_at),
                "updated_at": ts(row.updated_at),
            })
        })
        .collect();
    let projects: HashMap<u64, String> = Project::query()
        .get()
        .await?
        .into_iter()
        .map(|project| (project.id, project.slug))
        .collect();
    let mut links = BTreeMap::new();
    for link in InitiativeProject::query().order_by(InitiativeProject::id).get().await? {
        let key = format!("{}|{}", position[&link.initiative_id], projects[&link.project_id]);
        links.insert(
            key,
            json!({
                "initiative": position[&link.initiative_id],
                "project": projects[&link.project_id],
                "sort_order": link.sort_order,
                "created_at": ts(link.created_at),
                "updated_at": ts(link.updated_at),
            }),
        );
    }
    let members = InitiativeMember::query().count().await?;
    Ok((initiatives, links, members))
}

type State = (Vec<Value>, BTreeMap<String, Value>, u64);

/// A fixture's `baseline` or `changes` as a state, or a state with `changes` applied.
fn expected_state(baseline: &Value) -> State {
    let links = baseline["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|link| {
            (
                format!("{}|{}", link["initiative"], link["project"].as_str().unwrap()),
                link.clone(),
            )
        })
        .collect();
    (
        baseline["initiatives"].as_array().unwrap().clone(),
        links,
        baseline["members"].as_u64().unwrap(),
    )
}

fn apply(state: &mut State, changes: &Value) {
    for pair in changes["initiatives"].as_array().unwrap() {
        let index = usize::try_from(pair[0].as_u64().unwrap()).unwrap();
        let row = pair[1].clone();
        if index < state.0.len() {
            state.0[index] = row;
        } else {
            assert_eq!(index, state.0.len(), "rows are appended in order");
            state.0.push(row);
        }
    }
    for link in changes["links"].as_array().unwrap() {
        let key = format!("{}|{}", link["initiative"], link["project"].as_str().unwrap());
        state.1.insert(key, link.clone());
    }
    for key in changes["links_removed"].as_array().unwrap() {
        state.1.remove(key.as_str().unwrap());
    }
    state.2 = changes["members"].as_u64().unwrap();
}

/// Where the port is deliberately different from PHP: PHP's own answer stays in the fixture.
enum Deviation {
    /// Decision D22: only a member of the workspace may own an initiative: a 422 on the owner.
    NotAMember,
    /// Decision D37: a `{project}` that is not a whole number is a 404 (PHP: a 500, or a coerced id).
    NotFound,
}

fn deviation(name: &str) -> Option<Deviation> {
    match name {
        "create_owner_who_is_not_a_member_is_accepted_by_php"
        | "create_owner_of_another_workspace_is_accepted_by_php"
        | "update_owner_who_is_not_a_member_is_accepted_by_php"
        | "update_owner_of_another_workspace_is_accepted_by_php"
        | "update_owner_who_left_is_accepted_by_php" => Some(Deviation::NotAMember),
        "detach_not_numeric" | "detach_from_an_unknown_initiative_not_numeric" | "detach_a_fraction" => {
            Some(Deviation::NotFound)
        }
        _ => None,
    }
}

fn path_of(location: &str) -> String {
    let path = match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]).to_owned(),
        None => location.to_owned(),
    };
    unrandom(&path)
}

async fn send(app: &Application, world: &World, case: &Value) -> TestResponse {
    app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
    let who = case["as"].as_str().unwrap();
    let uri = world.resolve_uri(case["uri"].as_str().unwrap());
    let request = match case["method"].as_str().unwrap() {
        "POST" => app.post(&uri),
        "PATCH" => app.patch(&uri),
        "DELETE" => app.delete(&uri),
        other => panic!("no {other}"),
    }
    .acting_as(&world.users[who])
    .from("/initiatives/growth");
    let request = match &case["body"] {
        Value::Null => request,
        // PHP's `json_encode([])` is `[]`: an empty object here.
        Value::Array(items) if items.is_empty() => request.json(json!({})),
        Value::Object(body) => {
            let mut resolved = Map::new();
            for (key, value) in body {
                resolved.insert(key.clone(), world.resolve(value));
            }
            request.json(Value::Object(resolved))
        }
        other => panic!("unexpected body {other}"),
    };
    if case["inertia"].as_bool().unwrap() {
        request
            .header("x-inertia", "true")
            .header("accept", "text/html, application/xhtml+xml")
            .await
    } else {
        request.header("accept", "application/json").await
    }
}

fn assert_same_answer(name: &str, response: &TestResponse, case: &Value) {
    let status = case["status"].as_u64().unwrap();
    match deviation(name) {
        Some(Deviation::NotAMember) => {
            assert_eq!(response.status().as_u16(), 422, "{name}: status");
            assert_eq!(
                response.json()["errors"]["owner_user_id"][0],
                json!("The selected owner user id is invalid."),
                "{name}: the error on the owner"
            );
            return;
        }
        Some(Deviation::NotFound) => {
            assert_eq!(response.status().as_u16(), 404, "{name}: status");
            return;
        }
        None => {}
    }
    assert_eq!(u64::from(response.status().as_u16()), status, "{name}: status");
    if status == 302 || status == 303 {
        let expected = path_of(case["location"].as_str().unwrap());
        let location = path_of(response.header("location").unwrap_or_default());
        assert_eq!(location, expected, "{name}: where it redirects");
        return;
    }
    let expected = &case["response"];
    let actual = response.json();
    assert_eq!(actual["message"], expected["message"], "{name}: message");
    if name == "create_several_invalid_fields" {
        // A field that is not an integer is reported when the body is read, after the rules of the
        // other fields: the same messages, in another order.
        assert_eq!(actual["errors"], expected["errors"], "{name}: errors");
    } else if expected.get("errors").is_some() {
        assert_eq!(
            serde_json::to_string(&actual["errors"]).unwrap(),
            serde_json::to_string(&expected["errors"]).unwrap(),
            "{name}: errors, in PHP's order"
        );
    }
}

#[laravel::test(app = app_named_like_php)]
async fn the_write_routes_answer_and_write_like_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    world.leo_leaves().await?;
    let recorded = fixture("initiatives-write.json");
    let mut expected = expected_state(&recorded["baseline"]);
    let (initiatives, links, members) = snapshot(&world).await?;
    assert_eq!(
        (initiatives, links, members),
        expected,
        "the dataset is the dump's before the first case"
    );

    for case in recorded["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let response = send(&app, &world, case).await;
        assert_same_answer(name, &response, case);
        // A page that fails validation goes back with the errors flashed: same keys, same order.
        if case["errors"].is_object() {
            assert_eq!(
                serde_json::to_string(
                    &response
                        .session("errors")
                        .map_or(Value::Null, |bags| bags["default"].clone())
                )
                .unwrap(),
                serde_json::to_string(&case["errors"]).unwrap(),
                "{name}: flashed validation errors"
            );
        }
        // Where the port differs from PHP it leaves the rows alone.
        if deviation(name).is_none() {
            apply(&mut expected, &case["changes"]);
        }
        let actual = snapshot(&world).await?;
        for (index, (actual, expected)) in actual.0.iter().zip(&expected.0).enumerate() {
            if let Some(difference) = differences(&support::normalize::with_php_colors(actual), expected).first() {
                panic!("{name}: initiative {index} differs from PHP's at {difference}");
            }
        }
        assert_eq!(actual.0.len(), expected.0.len(), "{name}: the number of initiatives");
        for key in actual.1.keys().chain(expected.1.keys()) {
            assert_eq!(
                actual.1.get(key),
                expected.1.get(key),
                "{name}: the link {key} (actual, then PHP)"
            );
        }
        assert_eq!(actual.2, expected.2, "{name}: the members");
    }

    // The page of what the writes re-ordered.
    for case in fixture("inertia-initiatives-after-writes.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let actual = page(&app, &world, "ola", case["uri"].as_str().unwrap()).await;
        assert_same(&actual, &php_page(case, &NOT_MEMBERS_AFTER), name);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Beyond PHP's fixture

use app::core::workspace::CurrentWorkspace;
use app::modules::initiatives::write::{NewInitiativeInput, create_initiative};
use app::modules::projects::write::SlugStyle;

fn input(name: &str, state: Option<&str>, slug: SlugStyle) -> NewInitiativeInput {
    NewInitiativeInput {
        name: name.to_owned(),
        description: None,
        state: state.map(str::to_owned),
        owner_user_id: None,
        parent_initiative_id: None,
        color: None,
        icon: None,
        start_date: None,
        target_date: None,
        slug,
    }
}

/// What `initiatives-create` (task 3.10) calls: its slug is `Str::slug(name)-Str::random(6)` with no
/// probe and no fallback name, and it never stamps `completed_at`; the page's is lower case, probed,
/// `initiative` for a name without letters, and stamps a finished state.
#[laravel::test]
async fn create_initiative_makes_the_slug_and_the_stamp_of_each_style(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ws = CurrentWorkspace::for_member(world.a.clone(), world.users["ola"].id)
        .await?
        .expect("a member");

    let tool = create_initiative(&ws, input("!!!", Some("completed"), SlugStyle::Mcp)).await?;
    assert!(
        Regex::new(r"^-[A-Za-z0-9]{6}$").unwrap().is_match(&tool.slug),
        "{}",
        tool.slug
    );
    assert_eq!(tool.completed_at, None, "the tool never stamps");
    assert_eq!(
        (tool.state.as_str(), tool.color.as_str()),
        ("completed", app::palette::ENTITY)
    );

    let tool = create_initiative(&ws, input("Big Plans", None, SlugStyle::Mcp)).await?;
    assert!(
        Regex::new(r"^big-plans-[A-Za-z0-9]{6}$").unwrap().is_match(&tool.slug),
        "{}",
        tool.slug
    );
    assert_eq!(tool.state, "planned");

    let page = create_initiative(&ws, input("!!!", Some("canceled"), SlugStyle::Web)).await?;
    assert!(
        Regex::new(r"^initiative-[a-z0-9]{6}$").unwrap().is_match(&page.slug),
        "{}",
        page.slug
    );
    assert_eq!(
        page.completed_at,
        Some(laravel::now().into()),
        "the page stamps a finished state"
    );
    assert_eq!(page.workspace_id, world.a.id);
    Ok(())
}

/// A link whose `sort_order` is the column's largest value leaves no place after it: a 422 on the
/// project, not the 500 PHP's overflow would be, and nothing is written.
#[laravel::test]
async fn attach_after_the_largest_sort_order_is_refused(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mut link = InitiativeProject::query()
        .filter(InitiativeProject::initiative_id.eq(world.inits["half"].id))
        .first()
        .await?
        .expect("a link");
    update!(link { sort_order: u32::MAX }).await?;
    let response = app
        .post("/initiatives/half/projects")
        .acting_as(&world.users["ola"])
        .header("accept", "application/json")
        .json(json!({ "project_id": world.projects["free"].id }))
        .await;
    assert_eq!(response.status().as_u16(), 422);
    assert!(response.json()["errors"]["project_id"].is_array());
    assert_eq!(
        InitiativeProject::query()
            .filter(InitiativeProject::initiative_id.eq(world.inits["half"].id))
            .count()
            .await?,
        1
    );
    Ok(())
}

/// Any member may write (PHP has no role check, decision D21): the four roles, on all four writes.
#[laravel::test]
async fn every_role_writes_like_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for who in ["ola", "dan", "mia", "gus"] {
        let user = &world.users[who];
        let created = app
            .post("/initiatives")
            .acting_as(user)
            .json(json!({ "name": format!("By {who}") }))
            .await;
        assert_eq!(created.status().as_u16(), 302, "{who}: create");
        let patched = app
            .patch("/initiatives/finished")
            .acting_as(user)
            .json(json!({ "icon": who }))
            .await;
        assert_eq!(patched.status().as_u16(), 302, "{who}: update");
        let attached = app
            .post("/initiatives/finished/projects")
            .acting_as(user)
            .json(json!({ "project_id": world.projects["free"].id }))
            .await;
        assert_eq!(attached.status().as_u16(), 302, "{who}: attach");
        let detached = app
            .delete(format!("/initiatives/finished/projects/{}", world.projects["free"].id))
            .acting_as(user)
            .await;
        assert_eq!(detached.status().as_u16(), 302, "{who}: detach");
    }
    Ok(())
}

/// The two ends of a link are never both read from the URL alone: a project of another workspace on
/// an initiative of this one is a 404 whatever the id, and a foreign id the user typed in the URL of
/// a detach touches nothing of this workspace's other links.
#[laravel::test]
async fn detach_removes_only_the_named_link(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let before = InitiativeProject::query().count().await?;
    let response = app
        .delete(format!("/initiatives/platform/projects/{}", world.projects["alpha"].id))
        .acting_as(&world.users["ola"])
        .await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(InitiativeProject::query().count().await?, before - 1);
    let still = InitiativeProject::query()
        .filter(
            InitiativeProject::initiative_id.eq(world.inits["growth"].id)
                & InitiativeProject::project_id.eq(world.projects["alpha"].id),
        )
        .exists()
        .await?;
    assert!(still, "growth keeps alpha");
    Ok(())
}

/// Review 3.7 M4 (Phase 3 close-out): `initiatives-members-order.json` records the order PHP lists
/// `initiative.members` in when the rows were inserted in descending user-id order: by user id (its
/// eager load has no `ORDER BY` and walks the unique index `(initiative_id, user_id)`), not by row.
#[laravel::test]
async fn the_initiative_members_are_listed_in_phps_order(app: Application) -> laravel::Result<()> {
    let recorded = fixture("initiatives-members-order.json");
    assert_eq!(
        recorded["user_ids_descending"], true,
        "the dump inserted in descending user-id order"
    );
    let (a, _b) = support::two_workspaces(&app).await?;
    // Created in ascending id order, Mia first, as in the dump; inserted as members the other way.
    let mut users = HashMap::new();
    for name in ["Mia Member", "Gus Guest", "Dan Admin"] {
        let email = format!("{}@order.test", name.split_whitespace().next().unwrap().to_lowercase());
        let user = create!(User::factory() { name: name, email: email, email_verified_at: laravel::now() }).await?;
        join(&a.workspace, &user, "member").await?;
        users.insert(name, user);
    }
    let initiative =
        create!(Initiative::factory() { workspace_id: a.workspace.id, slug: "order", name: "Order" }).await?;
    for name in recorded["inserted"].as_array().unwrap() {
        let user = &users[name.as_str().unwrap()];
        create!(InitiativeMember::factory() { initiative_id: initiative.id, user_id: user.id, role: "member" }).await?;
    }

    let response = app.get("/initiatives/order").acting_as(&a.user).await;
    response.assert_ok();
    let props = response.assert_inertia().page().props.clone();
    let shown: Vec<Value> = props["initiative"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["name"].clone())
        .collect();
    assert_eq!(Value::Array(shown), recorded["shown"]);
    Ok(())
}
