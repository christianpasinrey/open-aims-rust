//! Task 3.8: saved views (`/views`) and favourites (`/favourites`) compared with the fixtures of
//! `tools/reference/sections/p3-8-views-favourites.php`.
//!
//! [`world`] is that section's data, step by step and minute by minute: keep the two in sync. The
//! pages are requested at the section's clock (2026-03-04 12:00 UTC); the write cases replay the
//! dump's in file order on one dataset, each at the minute the dump ran it, views first and
//! favourites after (the favourites' world is what the views' cases left).

mod support;

use std::collections::{BTreeMap, HashMap, HashSet};

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::favourites::models::UserFavourite;
use app::modules::teams::models::Team;
use app::modules::views::models::IssueView;
use app::modules::workspaces::models::Workspace;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use regex::Regex;
use serde_json::{Value, json};
use support::join;
use support::normalize::{differences_between, normalize};

fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

fn ts(text: &str) -> Timestamp {
    format!("{}Z", text.replace(' ', "T")).parse().unwrap()
}

fn at(app: &Application, text: &str) {
    app.travel_to(ts(text));
}

pub struct World {
    pub users: HashMap<&'static str, User>,
    /// `A` (View Lab), `B` (Other Lab), `L` (Lone Lab).
    pub ws: HashMap<&'static str, Workspace>,
    pub teams: HashMap<&'static str, Team>,
    pub views: HashMap<String, u64>,
    pub favs: HashMap<String, u64>,
}

async fn user(name: &str, email: &str) -> laravel::Result<User> {
    create!(User::factory() { name: name, email: email, email_verified_at: laravel::now() }).await
}

async fn workspace(name: &str, slug: &str, owner: &User) -> laravel::Result<Workspace> {
    let workspace =
        create!(Workspace::factory() { name: name, slug: slug, owner: owner, join_policy: "request" }).await?;
    join(&workspace, owner, "owner").await?;
    Ok(workspace)
}

async fn team(workspace: &Workspace, name: &str, key: &str, color: &str) -> laravel::Result<Team> {
    create!(Team::factory() { workspace: workspace, name: name, key: key, color: color }).await
}

/// One view of the dump's world.
pub struct V<'a> {
    pub name: &'a str,
    pub scope: &'a str,
    pub team: Option<&'a Team>,
    pub filters: Value,
    pub grouping: &'a str,
    pub sorting: &'a str,
    pub favorite: bool,
    pub order: u32,
    pub description: Option<&'a str>,
}

impl<'a> V<'a> {
    pub fn new(name: &'a str, scope: &'a str, filters: Value) -> Self {
        V {
            name,
            scope,
            team: None,
            filters,
            grouping: "status",
            sorting: "priority",
            favorite: false,
            order: 0,
            description: None,
        }
    }
}

pub async fn make_view(
    views: &mut HashMap<String, u64>,
    workspace: &Workspace,
    owner: &User,
    spec: V<'_>,
) -> laravel::Result<IssueView> {
    let view = create!(IssueView::factory() {
        workspace_id: workspace.id,
        owner_user_id: owner.id,
        name: spec.name,
        description: spec.description.map(str::to_owned),
        scope: spec.scope,
        team_id: spec.team.map(|team| team.id),
        filters: spec.filters,
        grouping: spec.grouping,
        sorting: spec.sorting,
        is_favorite: spec.favorite,
        sort_order: spec.order,
    })
    .await?;
    views.insert(spec.name.to_owned(), view.id);
    Ok(view)
}

#[allow(clippy::too_many_arguments)]
async fn make_favourite(
    favs: &mut HashMap<String, u64>,
    name: &str,
    user: &User,
    workspace: &Workspace,
    kind: &str,
    label: &str,
    href: &str,
    target: Option<(&str, u64)>,
    order: u32,
) -> laravel::Result<()> {
    let favourite = create!(UserFavourite::factory() {
        user: user,
        workspace: workspace,
        kind: kind,
        target_type: target.map(|(kind, _)| kind.to_owned()),
        target_id: target.map(|(_, id)| id),
        label: label,
        icon: "Star",
        color: Option::<String>::None,
        href: href,
        sort_order: order,
    })
    .await?;
    favs.insert(name.to_owned(), favourite.id);
    Ok(())
}

const VIEW_TYPE: &str = "App\\Modules\\Views\\Models\\IssueView";

/// The dump section's data. Leaves the clock at the end of the seeding.
pub async fn world(app: &Application) -> laravel::Result<World> {
    at(app, "2026-03-02 09:00:00");
    let sam = user("Sam Owner", "sam@views.test").await?;
    let dan = user("Dan Admin", "dan@views.test").await?;
    let mia = user("Mia Member", "mia@views.test").await?;
    let gus = user("Gus Guest", "gus@views.test").await?;
    let ben = user("Ben Other", "ben@views.test").await?;
    let lone = user("Lone Owner", "lone@views.test").await?;
    let ex = user("Ex Member", "ex@views.test").await?;
    let a = workspace("View Lab", "view-lab", &sam).await?;
    join(&a, &dan, "admin").await?;
    join(&a, &mia, "member").await?;
    join(&a, &gus, "guest").await?;
    let b = workspace("Other Lab", "other-lab", &ben).await?;
    let l = workspace("Lone Lab", "lone-lab", &lone).await?;

    at(app, "2026-03-02 09:01:00");
    let core = team(&a, "Core", "VWC", "#6366f1").await?;
    let design = team(&a, "Design", "VWD", "#ec4899").await?;
    let gone = team(&a, "Gone", "GON", "#6366f1").await?;
    let other_team = team(&b, "Elsewhere", "OVW", "#f59e0b").await?;

    let mut views = HashMap::new();
    at(app, "2026-03-02 10:00:00");
    let mut v = V::new(
        "mine",
        "personal",
        json!({ "assignee": "me", "state": "In Progress", "priority": 2 }),
    );
    v.description = Some("My own work");
    make_view(&mut views, &a, &sam, v).await?;
    make_view(
        &mut views,
        &a,
        &mia,
        V::new("mia_private", "personal", json!({ "state": "Todo" })),
    )
    .await?;
    make_view(&mut views, &a, &dan, V::new("dan_private", "personal", json!([]))).await?;

    at(app, "2026-03-02 10:01:00");
    let mut v = V::new(
        "core_team",
        "team",
        json!({ "team": "IGNORED", "assignee": "me", "state": "Todo", "priority": 3, "project": 12, "labels": [1, 2, 3] }),
    );
    v.team = Some(&core);
    v.grouping = "assignee";
    v.sorting = "updated";
    v.favorite = true;
    v.order = 1;
    v.description = Some("Core work");
    make_view(&mut views, &a, &mia, v).await?;
    let mut v = V::new(
        "design_team",
        "team",
        json!({ "unknown_key": { "deep": [1, 2] }, "priority": 0 }),
    );
    v.team = Some(&design);
    v.grouping = "cycle";
    v.sorting = "created";
    make_view(&mut views, &a, &sam, v).await?;
    make_view(
        &mut views,
        &a,
        &dan,
        V::new("team_without_team", "team", json!({ "team": "OVW", "state": "Done" })),
    )
    .await?;

    at(app, "2026-03-02 10:02:00");
    make_view(
        &mut views,
        &a,
        &dan,
        V::new(
            "ws_wide",
            "workspace",
            json!({
                "team": "VWD", "assignee": "me", "state": "a b&c=d/é",
                "labels": [1, "x", 3, "4", null, true, 5.9, " 6", "7 ", "1e3", "0x1A", ".5", [8], "99999999999999999999"]
            }),
        ),
    )
    .await?;
    make_view(&mut views, &a, &sam, V::new("ws_defaults", "workspace", json!([]))).await?;
    let mut v = V::new("ws_empty_filters", "workspace", json!([]));
    v.order = 5;
    make_view(&mut views, &a, &mia, v).await?;
    let mut v = V::new(
        "ws_odd_filters",
        "workspace",
        json!({ "team": ["VWC"], "assignee": 0, "state": "0", "priority": "2.7", "project": "x", "labels": "not-a-list" }),
    );
    v.grouping = "project";
    v.sorting = "due_date";
    make_view(&mut views, &a, &dan, v).await?;
    let mut v = V::new(
        "ws_numbers",
        "workspace",
        json!({ "priority": 0, "project": 7.9, "assignee": "", "team": "" }),
    );
    v.grouping = "";
    v.sorting = "";
    make_view(&mut views, &a, &dan, v).await?;
    make_view(
        &mut views,
        &a,
        &dan,
        V::new(
            "ws_big",
            "workspace",
            json!({ "priority": 1e19, "project": "1e30", "labels": [-3, "-4", 1e19] }),
        ),
    )
    .await?;
    let mut v = V::new(
        "ws_text",
        "workspace",
        json!({ "priority": "  5", "project": "5  ", "state": "x", "assignee": "~*()!'\"%" }),
    );
    v.grouping = "group by";
    v.sorting = "sort+by";
    make_view(&mut views, &a, &dan, v).await?;
    let mut v = V::new("ws_alpha_late", "workspace", json!([]));
    v.order = 5;
    make_view(&mut views, &a, &sam, v).await?;
    let mut v = V::new("ws_alpha_early", "workspace", json!([]));
    v.order = 5;
    make_view(&mut views, &a, &sam, v).await?;

    at(app, "2026-03-02 10:03:00");
    let mut v = V::new("b_team", "team", json!({ "state": "B" }));
    v.team = Some(&other_team);
    v.favorite = true;
    make_view(&mut views, &b, &ben, v).await?;
    make_view(
        &mut views,
        &b,
        &ben,
        V::new("b_workspace", "workspace", json!({ "state": "B" })),
    )
    .await?;
    make_view(
        &mut views,
        &b,
        &ben,
        V::new("b_personal", "personal", json!({ "state": "B" })),
    )
    .await?;

    let mut favs = HashMap::new();
    at(app, "2026-03-02 10:10:00");
    let core_id = views["core_team"];
    let b_team_id = views["b_team"];
    make_favourite(&mut favs, "sam_page", &sam, &a, "inbox", "Inbox", "/inbox", None, 0).await?;
    make_favourite(
        &mut favs,
        "sam_view_team",
        &sam,
        &a,
        "view",
        "Core work",
        "/views/@view.core_team",
        Some((VIEW_TYPE, core_id)),
        2,
    )
    .await?;
    make_favourite(&mut favs, "mia_page", &mia, &a, "inbox", "Inbox", "/inbox", None, 0).await?;
    make_favourite(&mut favs, "ben_page", &ben, &b, "inbox", "Inbox", "/inbox", None, 0).await?;
    make_favourite(
        &mut favs,
        "ben_view",
        &ben,
        &b,
        "view",
        "B view",
        "/views/@view.b_team",
        Some((VIEW_TYPE, b_team_id)),
        0,
    )
    .await?;
    make_favourite(
        &mut favs,
        "sam_dangling",
        &sam,
        &a,
        "view",
        "Dangling",
        "/views/999999",
        Some((VIEW_TYPE, 999_999)),
        3,
    )
    .await?;

    let users = HashMap::from([
        ("sam", sam),
        ("dan", dan),
        ("mia", mia),
        ("gus", gus),
        ("ben", ben),
        ("lone", lone),
        ("ex", ex),
    ]);
    Ok(World {
        users,
        ws: HashMap::from([("A", a), ("B", b), ("L", l)]),
        teams: HashMap::from([("VWC", core), ("VWD", design), ("GON", gone), ("OVW", other_team)]),
        views,
        favs,
    })
}

/// The two rows PHP renders that the port must not: an owner who left the workspace, and a view
/// with a team of another workspace. The dump creates them before the show cases.
pub async fn left_owner_and_corrupt_team(app: &Application, world: &mut World) -> laravel::Result<()> {
    at(app, "2026-03-02 11:00:00");
    let (a, ex, dan) = (&world.ws["A"], &world.users["ex"], &world.users["dan"]);
    make_view(
        &mut world.views,
        a,
        ex,
        V::new("left_owner", "workspace", json!({ "state": "Todo" })),
    )
    .await?;
    let mut v = V::new("corrupt_team", "team", json!({ "team": "IGNORED", "state": "Todo" }));
    v.team = Some(&world.teams["OVW"]);
    make_view(&mut world.views, a, dan, v).await?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The pages

pub fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

fn page_document(response: &TestResponse) -> Value {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    json!({ "component": page.component, "props": props, "url": page.url })
}

fn assert_same(actual: &Value, expected: &Value, what: &str) {
    let mut found = Vec::new();
    differences_between("", actual, expected, &mut found);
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

async fn raw_page(app: &Application, user: &User, uri: &str) -> Value {
    let response = app.get(uri).acting_as(user).await;
    response.assert_ok();
    page_document(&response)
}

async fn page(app: &Application, user: &User, uri: &str) -> Value {
    normalize(&raw_page(app, user, uri).await)
}

#[laravel::test(app = app_named_like_php)]
async fn the_index_pages_match_php(app: Application) -> laravel::Result<()> {
    let world = world(&app).await?;
    at(&app, "2026-03-04 12:00:00");
    for (file, uri, who) in [
        ("inertia-views-index.json", "/views", "sam"),
        (
            "inertia-views-index-scope-personal.json",
            "/views?scope=personal",
            "sam",
        ),
        ("inertia-views-index-scope-team.json", "/views?scope=team", "sam"),
        (
            "inertia-views-index-scope-workspace.json",
            "/views?scope=workspace",
            "sam",
        ),
        ("inertia-views-index-scope-bogus.json", "/views?scope=everything", "sam"),
        ("inertia-views-index-team-core.json", "/views?team=VWC", "sam"),
        ("inertia-views-index-team-lowercase.json", "/views?team=vwd", "sam"),
        ("inertia-views-index-team-unknown.json", "/views?team=nope", "sam"),
        ("inertia-views-index-team-blank.json", "/views?team=", "sam"),
        (
            "inertia-views-index-scope-and-team.json",
            "/views?scope=team&team=VWC",
            "sam",
        ),
        (
            "inertia-views-index-scope-array.json",
            "/views?scope[]=team&team[]=VWC",
            "sam",
        ),
        ("inertia-views-index-as-mia.json", "/views", "mia"),
        ("inertia-views-index-as-gus.json", "/views?scope=personal", "gus"),
        ("inertia-views-index-as-lone.json", "/views", "lone"),
    ] {
        let mut expected = fixture(file);
        // PHP's request builder re-encodes the query it echoes in `url` (`scope%5B0%5D`).
        if file.ends_with("scope-array.json") {
            expected["url"] = json!(uri);
        }
        assert_same(&page(&app, &world.users[who], uri).await, &expected, file);
    }
    Ok(())
}

/// PHP renders the owner of a view whether or not they still belong to the workspace; the port shows
/// users only while they are members (decision D46), so the owner is `null` and nothing else changes.
#[laravel::test(app = app_named_like_php)]
async fn an_owner_who_left_is_not_rendered(app: Application) -> laravel::Result<()> {
    let mut world = world(&app).await?;
    at(&app, "2026-03-02 11:00:00");
    let (a, ex) = (&world.ws["A"], &world.users["ex"]);
    let mut v = V::new("zz_probe", "workspace", json!({ "state": "Todo" }));
    v.team = Some(&world.teams["OVW"]);
    v.order = 99;
    make_view(&mut world.views, a, ex, v).await?;
    at(&app, "2026-03-04 12:00:00");
    let mut actual = page(&app, &world.users["sam"], "/views").await;
    let mut expected = fixture("inertia-views-index-corrupt.json");
    for (document, is_port) in [(&mut actual, true), (&mut expected, false)] {
        let views = document["props"]["views"].as_array_mut().unwrap();
        let probe = views.pop().unwrap();
        assert_eq!(probe["name"], "zz_probe");
        // The team of another workspace is not shown by either; the owner is the port's difference.
        assert_eq!(probe["team"], Value::Null);
        assert_eq!(probe["is_owner"], false);
        assert_eq!(probe["owner"].is_null(), is_port, "the owner who left");
    }
    assert_same(&actual, &expected, "the page without the probe row");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The write cases

fn path_of(location: &str) -> String {
    match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]).to_owned(),
        None => location.to_owned(),
    }
}

fn resolve_text(world: &World, text: &str) -> String {
    let re = Regex::new(r"@(view|fav)\.(\w+)").unwrap();
    re.replace_all(text, |caps: &regex::Captures| {
        let table = if &caps[1] == "view" { &world.views } else { &world.favs };
        table[&caps[2]].to_string()
    })
    .into_owned()
}

fn resolve_body(world: &World, body: &Value) -> Value {
    let Value::Object(map) = body else { return body.clone() };
    let whole = Regex::new(r"^@(view|fav)\.(\w+)$").unwrap();
    Value::Object(
        map.iter()
            .map(|(key, value)| {
                let value = match value.as_str().and_then(|text| whole.captures(text)) {
                    Some(caps) => {
                        let table = if &caps[1] == "view" { &world.views } else { &world.favs };
                        json!(table[&caps[2]])
                    }
                    None => value.clone(),
                };
                (key.clone(), value)
            })
            .collect(),
    )
}

async fn send(app: &Application, world: &World, case: &Value) -> TestResponse {
    app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
    let uri = resolve_text(world, case["uri"].as_str().unwrap());
    let request = match case["method"].as_str().unwrap() {
        "GET" => app.get(uri),
        "POST" => app.post(uri),
        "PATCH" => app.patch(uri),
        "DELETE" => app.delete(uri),
        other => panic!("no {other}"),
    }
    .acting_as(&world.users[case["as"].as_str().unwrap()])
    .from("/views");
    let request = match &case["body"] {
        Value::Null => request,
        Value::Array(items) if items.is_empty() => request.json(json!({})),
        body @ Value::Object(_) => request.json(resolve_body(world, body)),
        other => panic!("unexpected body {other}"),
    };
    match case["mode"].as_str().unwrap() {
        "json" => request.header("accept", "application/json").await,
        // A GET with `x-inertia` and no asset version is a `409` once a frontend build exists (the
        // dump sent PHP's version); the redirect of `GET /views/{view}` does not depend on it.
        "inertia" if case["method"] == "GET" => request.header("accept", "text/html, application/xhtml+xml").await,
        "inertia" => {
            request
                .header("x-inertia", "true")
                .header("accept", "text/html, application/xhtml+xml")
                .header("x-requested-with", "XMLHttpRequest")
                .await
        }
        "json_inertia" => {
            request
                .header("x-inertia", "true")
                .header("accept", "application/json")
                .header("x-requested-with", "XMLHttpRequest")
                .await
        }
        "browser" => request.header("accept", "text/html").await,
        other => panic!("no mode {other}"),
    }
}

/// A row's text the way the dump shortens it.
fn short(text: &str) -> String {
    if text.len() > 64 {
        format!("{}~{}", String::from_utf8_lossy(&text.as_bytes()[..32]), text.len())
    } else {
        text.to_owned()
    }
}

fn mysql_time(at: &Option<Timestamp>) -> Value {
    at.as_ref()
        .map_or(Value::Null, |at| json!(at.strftime("%Y-%m-%d %H:%M:%S").to_string()))
}

type Rows = BTreeMap<String, Value>;

/// The rows of `issue_views` and `user_favourites` of the three workspaces, keyed as the dump keys them.
async fn snapshot(world: &World) -> laravel::Result<(Rows, Rows)> {
    let workspace_key: HashMap<u64, &str> = world.ws.iter().map(|(key, ws)| (ws.id, *key)).collect();
    let user_key: HashMap<u64, &str> = world.users.iter().map(|(key, user)| (user.id, *key)).collect();
    let team_key: HashMap<u64, &str> = world.teams.iter().map(|(key, team)| (team.id, *key)).collect();
    let view_name: HashMap<u64, &String> = world.views.iter().map(|(name, id)| (*id, name)).collect();

    let mut views = Rows::new();
    let rows = IssueView::query()
        .filter(IssueView::workspace_id.is_in(workspace_key.keys().copied().collect::<Vec<_>>()))
        .order_by(IssueView::id)
        .get()
        .await?;
    for row in rows {
        let workspace = workspace_key[&row.workspace_id];
        let value = json!({
            "workspace": workspace,
            "name": short(&row.name),
            "description": row.description.as_deref().map(short),
            "owner": user_key.get(&row.owner_user_id).copied().unwrap_or("other"),
            "scope": row.scope,
            "team": row.team_id.map(|id| team_key.get(&id).copied().unwrap_or("other")),
            "filters": row.filters,
            "grouping": row.grouping,
            "sorting": row.sorting,
            "is_favorite": row.is_favorite,
            "sort_order": row.sort_order,
            "created_at": mysql_time(&row.created_at),
            "updated_at": mysql_time(&row.updated_at),
        });
        insert_keyed(&mut views, format!("{workspace}/{}", short(&row.name)), value);
    }

    let mut favourites = Rows::new();
    let view_href = Regex::new(r"^/views/(\d+)$").unwrap();
    let rows = UserFavourite::query()
        .filter(UserFavourite::workspace_id.is_in(workspace_key.keys().copied().collect::<Vec<_>>()))
        .order_by(UserFavourite::id)
        .get()
        .await?;
    for row in rows {
        let workspace = workspace_key[&row.workspace_id];
        let user = user_key.get(&row.user_id).copied().unwrap_or("other");
        let target = row.target_id.map(|id| match view_name.get(&id) {
            Some(name) if row.kind == "view" => json!(format!("@view.{name}")),
            _ => json!(id),
        });
        let href = match view_href.captures(&row.href) {
            Some(caps) => match view_name.get(&caps[1].parse::<u64>().unwrap()) {
                Some(name) => format!("/views/@view.{name}"),
                None => row.href.clone(),
            },
            None => row.href.clone(),
        };
        let key = format!(
            "{workspace}/{user}/{}/{}/{}",
            row.kind,
            target
                .as_ref()
                .map_or("-".to_owned(), |t| t.as_str().map_or(t.to_string(), str::to_owned)),
            short(&href)
        );
        let value = json!({
            "workspace": workspace,
            "user": user,
            "kind": row.kind,
            "target_type": row.target_type.as_deref().map(short),
            "target_id": target,
            "label": short(&row.label),
            "icon": row.icon,
            "color": row.color,
            "href": short(&href),
            "sort_order": row.sort_order,
            "created_at": mysql_time(&row.created_at),
            "updated_at": mysql_time(&row.updated_at),
        });
        insert_keyed(&mut favourites, key, value);
    }
    Ok((views, favourites))
}

fn insert_keyed(rows: &mut Rows, key: String, value: Value) {
    let mut name = key.clone();
    let mut n = 1;
    while rows.contains_key(&name) {
        n += 1;
        name = format!("{key}#{n}");
    }
    rows.insert(name, value);
}

/// Where the port answers differently from PHP, and why: the case's name, the status the port gives,
/// and the validation message when it is a `422` (field, text). PHP's own answer stays in the fixture.
fn deviation(name: &str) -> Option<(u16, Option<(&'static str, &'static str)>)> {
    const VIEW: &str = "View not found.";
    let beyond = || Some((404, None));
    match name {
        // Decision D37: an id no `i64` holds names nothing (PHP: a `TypeError`, 500).
        "show_id_beyond_i64" | "update_id_beyond_i64" | "favorite_id_beyond_i64" | "destroy_id_beyond_i64" => beyond(),
        // 500 in PHP (the column is `text` and `json NOT NULL`, `unsignedInteger`, `unsignedBigInteger`).
        "store_description_65536" | "update_description_65536" => Some((
            422,
            Some((
                "description",
                "The description field must not be greater than 65535 bytes.",
            )),
        )),
        "update_filters_null" => Some((422, Some(("filters", "The filters field must be an array.")))),
        "toggle_target_id_negative_is_a_500_in_php" => {
            Some((422, Some(("target_id", "The target id field must be at least 0."))))
        }
        "update_sort_order_beyond_the_column_is_a_500_in_php" => Some((
            422,
            Some((
                "sort_order",
                "The sort order field must not be greater than 4294967295.",
            )),
        )),
        // Decision D39: a view the caller cannot see answers 404 whatever the route, the toggle included
        // (PHP creates the favourite and flips the shared flag of another user's personal view, or
        // stores a favourite of a view that does not exist).
        "toggle_view_personal_of_another_member"
        | "toggle_view_personal_of_another_member_again"
        | "toggle_view_of_another_workspace"
        | "toggle_view_personal_of_another_workspace"
        | "toggle_view_unknown_id"
        | "toggle_view_unknown_id_again" => Some((404, Some(("", VIEW)))),
        _ => None,
    }
}

/// Cases where a field has a different list of messages, or the fields come in another order (a type
/// that does not decode is reported after the rules); every field's first message is PHP's.
const ERROR_LISTS: [&str; 2] = ["toggle_kind_an_array", "toggle_all_invalid_at_once"];

fn apply(rows: &mut Rows, diff: &Value) {
    for key in diff["removed"].as_array().unwrap() {
        rows.remove(key.as_str().unwrap());
    }
    for (key, row) in diff["changed"].as_object().unwrap() {
        rows.insert(key.clone(), row.clone());
    }
}

/// Everything the replay needs between cases: PHP's rows as the dump left them, and the keys where
/// the port deliberately differs (rows a deviating PHP case wrote that the port refused).
#[derive(Default)]
struct Replay {
    views: Rows,
    favourites: Rows,
    php_only: HashSet<String>,
}

impl Replay {
    /// Every way the answer and the rows afterwards differ from the dump's, for one case.
    async fn differences(&mut self, app: &Application, world: &World, case: &Value) -> laravel::Result<Vec<String>> {
        let name = case["name"].as_str().unwrap();
        // Where the port refuses what PHP did, it writes nothing: its rows are what they were.
        let before = if deviation(name).is_some() {
            Some(snapshot(world).await?)
        } else {
            None
        };
        let response = send(app, world, case).await;
        let status = case["status"].as_u64().unwrap();
        let mut found = Vec::new();

        let mut wrote_nothing = false;
        if let Some((port_status, message)) = deviation(name) {
            assert!(
                matches!(status, 200 | 302 | 500),
                "{name}: the fixture still records PHP's answer"
            );
            if response.status().as_u16() != port_status {
                found.push(format!(
                    "{name}: expected {port_status}, got {} {}",
                    response.status(),
                    response.text()
                ));
            } else if let Some((field, text)) = message {
                let body = response.json();
                if field.is_empty() {
                    if body["message"] != json!(text) {
                        found.push(format!("{name}: message {}", body["message"]));
                    }
                } else if body["errors"][field][0] != json!(text) {
                    found.push(format!("{name}: errors {}", body["errors"]));
                }
            }
            wrote_nothing = true;
        } else if u64::from(response.status().as_u16()) != status {
            found.push(format!(
                "{name}: status {} instead of {status}: {}",
                response.status(),
                response.text()
            ));
        } else if status == 302 || status == 303 {
            let location = path_of(response.header("location").unwrap_or_default());
            let expected = case["location"].as_str().unwrap();
            let got = if expected.starts_with("/views/@") {
                let id = location.trim_start_matches("/views/").parse::<u64>().unwrap_or(0);
                match world.views.iter().find(|(_, view)| **view == id) {
                    Some((view, _)) => format!("/views/@view.{view}"),
                    None => "/views/@new".to_owned(),
                }
            } else {
                location
            };
            if got != *expected {
                found.push(format!("{name}: redirects to {got} instead of {expected}"));
            }
            match (case["flash"].as_object(), response.session("favourite_starred")) {
                (Some(flash), Some(starred)) if flash["favourite_starred"] == *starred => {}
                (None, None) => {}
                (flash, starred) => found.push(format!("{name}: flash {starred:?} instead of {flash:?}")),
            }
            if let Some(errors) = case["session_errors"].as_object() {
                let messages = &errors["messages"];
                if response.session("errors.default") != Some(messages) && response.session("errors") != Some(messages)
                {
                    found.push(format!(
                        "{name}: session errors {:?} instead of {messages}",
                        response.session("errors")
                    ));
                }
            }
        } else {
            let expected = &case["response"];
            let actual = response.json();
            if ERROR_LISTS.contains(&name) {
                // The list of messages of a field differs (PHP also says the array is no valid kind);
                // the first message and the status are PHP's.
                for (field, messages) in expected["errors"].as_object().unwrap() {
                    if actual["errors"][field][0] != messages[0] {
                        found.push(format!("{name}: first message of {field}: {}", actual["errors"]));
                    }
                }
            } else if !expected["message"]
                .as_str()
                .is_some_and(|m| m.starts_with("The route "))
            {
                for key in ["message", "starred"] {
                    if actual.get(key) != expected.get(key) && !(actual[key].is_null() && expected[key].is_null()) {
                        found.push(format!("{name}: {key} {} instead of {}", actual[key], expected[key]));
                    }
                }
                if expected.get("errors").is_some()
                    && serde_json::to_string(&actual["errors"]).unwrap()
                        != serde_json::to_string(&expected["errors"]).unwrap()
                {
                    found.push(format!(
                        "{name}: errors {} instead of {}",
                        actual["errors"], expected["errors"]
                    ));
                }
            }
        }

        // The rows. PHP's own rows move along with the dump; where the port refused what PHP did, the
        // keys PHP touched are left out of the comparison from then on.
        if wrote_nothing {
            for list in ["views", "favourites"] {
                let diff = &case["rows"][list];
                self.php_only
                    .extend(diff["changed"].as_object().unwrap().keys().cloned());
                self.php_only.extend(
                    diff["removed"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|k| k.as_str().unwrap().to_owned()),
                );
            }
        }
        apply(&mut self.views, &case["rows"]["views"]);
        apply(&mut self.favourites, &case["rows"]["favourites"]);
        let (views, favourites) = snapshot(world).await?;
        if let Some(before) = before
            && before != (views.clone(), favourites.clone())
        {
            found.push(format!("{name}: the port's refusal wrote something"));
        }
        for (what, expected, actual) in [
            ("views", &self.views, &views),
            ("favourites", &self.favourites, &favourites),
        ] {
            let keys: HashSet<&String> = expected.keys().chain(actual.keys()).collect();
            for key in keys {
                if self.php_only.contains(key) {
                    continue;
                }
                let (expected, actual) = (expected.get(key), actual.get(key));
                let same = match (expected, actual) {
                    (Some(e), Some(a)) => serde_json::to_string(e).unwrap() == serde_json::to_string(a).unwrap(),
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    found.push(format!("{name}: {what} row {key}: {actual:?} instead of {expected:?}"));
                }
            }
        }
        Ok(found)
    }
}

/// Runs the cases of one fixture against the world, calling `before` first for the steps the dump
/// takes between cases (a team removed).
async fn replay(
    app: &Application,
    world: &mut World,
    replay: &mut Replay,
    file: &str,
    before: impl AsyncFn(&Application, &mut World, &Value) -> laravel::Result<()>,
) -> laravel::Result<Vec<String>> {
    let mut found = Vec::new();
    for case in fixture(file).as_array().unwrap() {
        before(app, world, case).await?;
        found.extend(replay.differences(app, world, case).await?);
    }
    Ok(found)
}

#[laravel::test(app = app_named_like_php)]
async fn the_write_routes_answer_and_write_like_php(app: Application) -> laravel::Result<()> {
    let mut world = world(&app).await?;
    left_owner_and_corrupt_team(&app, &mut world).await?;
    let mut state = Replay::default();
    // The first case's rows are the whole world: nothing came before it.
    let mut found = replay(&app, &mut world, &mut state, "views-calls.json", views_hooks).await?;
    // The favourites' world: the views the dump adds once its views cases are over.
    let last = fixture("views-calls.json").as_array().unwrap().last().unwrap()["at"]
        .as_str()
        .unwrap()
        .to_owned();
    app.travel_to(last.parse::<Timestamp>().unwrap());
    let (a, sam, mia, dan) = (
        world.ws["A"].clone(),
        world.users["sam"].clone(),
        world.users["mia"].clone(),
        world.users["dan"].clone(),
    );
    make_view(
        &mut world.views,
        &a,
        &sam,
        V::new("fav_personal", "personal", json!([])),
    )
    .await?;
    let mut v = V::new("fav_team", "team", json!([]));
    v.team = Some(&world.teams["VWC"]);
    make_view(&mut world.views, &a, &mia, v).await?;
    let mut v = V::new("fav_ws", "workspace", json!([]));
    v.favorite = true;
    make_view(&mut world.views, &a, &dan, v).await?;
    for name in ["fav_ws_two", "fav_ws_three", "fav_ws_four"] {
        make_view(&mut world.views, &a, &dan, V::new(name, "workspace", json!([]))).await?;
    }
    state.views.clear();
    state.favourites.clear();
    found.extend(
        replay(
            &app,
            &mut world,
            &mut state,
            "favourites-calls.json",
            async |_, _, _| Ok(()),
        )
        .await?,
    );
    assert!(
        found.is_empty(),
        "{} differences:\n{}",
        found.len(),
        found.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
    Ok(())
}

/// The steps the dump takes inside its views cases: a view on a team that is then removed.
async fn views_hooks(app: &Application, world: &mut World, case: &Value) -> laravel::Result<()> {
    match case["name"].as_str().unwrap() {
        "show_before_the_team_is_removed" => {
            let (a, sam) = (world.ws["A"].clone(), world.users["sam"].clone());
            let mut v = V::new("On a team that goes", "team", json!([]));
            v.team = Some(&world.teams["GON"]);
            let view = make_view(&mut world.views, &a, &sam, v).await?;
            world.views.remove("On a team that goes");
            world.views.insert("gone_team_view".to_owned(), view.id);
        }
        "show_after_the_team_is_removed" => {
            let door = CurrentWorkspace::for_member(world.ws["A"].clone(), world.users["sam"].id)
                .await?
                .expect("sam is a member");
            door.force_delete(&world.teams["GON"]).await?;
        }
        _ => {}
    }
    let _ = app;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Leaks: a member of A, with B's ids, other members' private views and other users' favourites

mod leaks {
    use app::models::User;
    use app::modules::favourites::models::UserFavourite;
    use app::modules::views::models::IssueView;
    use laravel::model::create;
    use laravel::testing::prelude::*;
    use serde_json::{Value, json};

    use crate::support::{WsFixture, join, two_workspaces};

    pub struct Rows {
        pub a: WsFixture,
        pub b: WsFixture,
        /// Another member of A, with a personal view and a favourite of their own.
        pub other: User,
        pub other_personal: IssueView,
        pub other_favourite: UserFavourite,
        pub b_workspace_view: IssueView,
        pub b_personal_view: IssueView,
        pub b_favourite: UserFavourite,
        pub a_workspace_view: IssueView,
        pub a_favourite: UserFavourite,
    }

    pub async fn view(ws: &WsFixture, owner: &User, name: &str, scope: &str) -> laravel::Result<IssueView> {
        create!(IssueView::factory() {
            workspace_id: ws.workspace.id,
            owner_user_id: owner.id,
            name: name,
            scope: scope,
        })
        .await
    }

    pub async fn favourite(
        ws: &WsFixture,
        user: &User,
        label: &str,
        view: Option<&IssueView>,
    ) -> laravel::Result<UserFavourite> {
        create!(UserFavourite::factory() {
            workspace: &ws.workspace,
            user: user,
            label: label,
            href: format!("/{label}"),
            kind: if view.is_some() { "view" } else { "page" },
            target_type: view.map(|_| "App\\Modules\\Views\\Models\\IssueView".to_owned()),
            target_id: view.map(|view| view.id),
        })
        .await
    }

    pub async fn rows(app: &Application) -> laravel::Result<Rows> {
        let (a, b) = two_workspaces(app).await?;
        let other = create!(User::factory() {}).await?;
        join(&a.workspace, &other, "member").await?;
        let other_personal = view(&a, &other, "Other personal", "personal").await?;
        let other_favourite = favourite(&a, &other, "other-page", None).await?;
        let b_workspace_view = view(&b, &b.user, "B workspace", "workspace").await?;
        let b_personal_view = view(&b, &b.user, "B personal", "personal").await?;
        let b_favourite = favourite(&b, &b.user, "b-page", Some(&b_workspace_view)).await?;
        let a_workspace_view = view(&a, &a.user, "A workspace", "workspace").await?;
        let a_favourite = favourite(&a, &a.user, "a-page", None).await?;
        Ok(Rows {
            a,
            b,
            other,
            other_personal,
            other_favourite,
            b_workspace_view,
            b_personal_view,
            b_favourite,
            a_workspace_view,
            a_favourite,
        })
    }

    /// Everything of the views and favourites tables, to see that a refused request wrote nothing.
    pub async fn everything() -> laravel::Result<Value> {
        let views = IssueView::query().order_by(IssueView::id).get().await?;
        let favourites = UserFavourite::query().order_by(UserFavourite::id).get().await?;
        Ok(json!({ "views": views, "favourites": favourites }))
    }

    pub async fn answer(request: laravel::testing::TestRequest, user: &User, body: Value) -> (u16, Value) {
        let response = request
            .acting_as(user)
            .header("accept", "application/json")
            .json(body)
            .await;
        (
            response.status().as_u16(),
            serde_json::from_str(&response.text()).unwrap_or(Value::Null),
        )
    }

    /// B's view, another member's personal view and a view nobody made, by one route: the same answer.
    #[laravel::test]
    async fn the_view_routes_answer_alike_for_b_another_members_and_missing_views(
        app: Application,
    ) -> laravel::Result<()> {
        let r = rows(&app).await?;
        let before = everything().await?;
        let ids = [
            ("B's workspace view", r.b_workspace_view.id),
            ("B's personal view", r.b_personal_view.id),
            ("another member's personal view", r.other_personal.id),
            ("a view nobody made", 987_654),
        ];
        for (route, method) in [
            ("/views/{}", "GET"),
            ("/views/{}", "PATCH"),
            ("/views/{}", "DELETE"),
            ("/views/{}/favorite", "POST"),
        ] {
            let mut answers = Vec::new();
            for (what, id) in ids {
                let uri = route.replace("{}", &id.to_string());
                let request = match method {
                    "GET" => app.get(uri),
                    "PATCH" => app.patch(uri),
                    "DELETE" => app.delete(uri),
                    _ => app.post(uri),
                };
                // An invalid body must not tell a view that exists from one that does not.
                answers.push((
                    what,
                    answer(request, &r.a.user, json!({ "name": "", "scope": "x" })).await,
                ));
            }
            let (_, first) = &answers[0];
            assert_eq!(first.0, 404, "{method} {route}");
            assert_eq!(first.1["message"], "View not found.", "{method} {route}");
            for (what, got) in &answers {
                assert_eq!(got, first, "{method} {route}: {what} answers like the others");
            }
        }
        assert_eq!(everything().await?, before, "nothing was written");
        Ok(())
    }

    /// Starring a view the caller cannot see: B's, another member's personal one, a missing one.
    #[laravel::test]
    async fn the_favourites_toggle_answers_alike_for_views_the_caller_cannot_see(
        app: Application,
    ) -> laravel::Result<()> {
        let r = rows(&app).await?;
        let before = everything().await?;
        let mut answers = Vec::new();
        for id in [
            r.b_workspace_view.id,
            r.b_personal_view.id,
            r.other_personal.id,
            987_654,
        ] {
            answers.push(
                answer(
                    app.post("/favourites/toggle"),
                    &r.a.user,
                    json!({ "kind": "view", "href": "/views/1", "label": "Nope", "target_id": id }),
                )
                .await,
            );
        }
        assert_eq!(answers[0].0, 404);
        assert_eq!(answers[0].1["message"], "View not found.");
        assert!(answers.iter().all(|answer| answer == &answers[0]), "{answers:?}");
        assert_eq!(everything().await?, before, "no favourite made, no flag flipped");

        // The same toggle on a view the caller can see works.
        let (status, body) = answer(
            app.post("/favourites/toggle"),
            &r.a.user,
            json!({ "kind": "view", "href": "/views/1", "label": "Mine", "target_id": r.a_workspace_view.id }),
        )
        .await;
        assert_eq!((status, &body["starred"]), (200, &json!(true)));
        Ok(())
    }

    /// A user's favourites are theirs: another user's, another workspace's and a missing one answer alike.
    #[laravel::test]
    async fn the_favourite_routes_answer_alike_for_other_peoples_and_missing_favourites(
        app: Application,
    ) -> laravel::Result<()> {
        let r = rows(&app).await?;
        let before = everything().await?;
        for method in ["PATCH", "DELETE"] {
            let mut answers = Vec::new();
            for id in [r.b_favourite.id, r.other_favourite.id, 987_654] {
                let request = if method == "PATCH" {
                    app.patch(format!("/favourites/{id}"))
                } else {
                    app.delete(format!("/favourites/{id}"))
                };
                answers.push(answer(request, &r.a.user, json!({ "sort_order": 9 })).await);
            }
            assert_eq!(answers[0].0, 404, "{method}");
            assert_eq!(answers[0].1["message"], "Favourite not found.", "{method}");
            assert!(
                answers.iter().all(|answer| answer == &answers[0]),
                "{method}: {answers:?}"
            );
        }
        assert_eq!(everything().await?, before, "nothing was written");

        // Their owners can.
        let (status, _) = answer(
            app.patch(format!("/favourites/{}", r.a_favourite.id)),
            &r.a.user,
            json!({ "sort_order": 4 }),
        )
        .await;
        assert_eq!(status, 302);
        let (status, _) = answer(
            app.delete(format!("/favourites/{}", r.other_favourite.id)),
            &r.other,
            json!({}),
        )
        .await;
        assert_eq!(status, 302);
        Ok(())
    }

    /// B's teams cannot be named from A: the key finds nothing, so the view has no team.
    #[laravel::test]
    async fn a_team_key_of_b_names_no_team_in_a(app: Application) -> laravel::Result<()> {
        let r = rows(&app).await?;
        let response = app
            .post("/views")
            .acting_as(&r.a.user)
            .json(json!({ "name": "Foreign", "scope": "team", "team_key": r.b.team.key }))
            .await;
        assert_eq!(response.status().as_u16(), 302);
        let made = IssueView::query()
            .filter(IssueView::name.eq("Foreign"))
            .first()
            .await?
            .unwrap();
        assert_eq!((made.workspace_id, made.team_id), (r.a.workspace.id, None));

        let response = app
            .patch(format!("/views/{}", r.a_workspace_view.id))
            .acting_as(&r.a.user)
            .json(json!({ "team_key": r.b.team.key }))
            .await;
        assert_eq!(response.status().as_u16(), 302);
        let edited = IssueView::query()
            .filter(IssueView::id.eq(r.a_workspace_view.id))
            .first()
            .await?
            .unwrap();
        assert_eq!(edited.team_id, None);
        Ok(())
    }

    /// The list and the sidebar show A's views and the caller's favourites, nothing of B or of other members.
    #[laravel::test]
    async fn the_views_page_shows_nothing_of_b_or_other_members(app: Application) -> laravel::Result<()> {
        let r = rows(&app).await?;
        let response = app.get("/views").acting_as(&r.a.user).await;
        response.assert_ok();
        let page = response.assert_inertia();
        let props = Value::Object(page.page().props.clone());
        let names: Vec<&str> = props["views"]
            .as_array()
            .unwrap()
            .iter()
            .map(|view| view["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["A workspace"], "A's own view only");
        let text = props.to_string();
        for secret in ["B workspace", "B personal", "Other personal", "b-page", "other-page"] {
            assert!(!text.contains(secret), "{secret} is on the page");
        }
        let favourites: Vec<&str> = props["workspace"]["favourites"]
            .as_array()
            .unwrap()
            .iter()
            .map(|favourite| favourite["label"].as_str().unwrap())
            .collect();
        assert_eq!(favourites, ["a-page"], "the caller's own favourites only");
        Ok(())
    }

    /// A view whose team belongs to B (a corrupt copy) shows no team and puts no B key in a redirect.
    #[laravel::test]
    async fn a_view_with_a_team_of_b_shows_no_team(app: Application) -> laravel::Result<()> {
        let r = rows(&app).await?;
        let corrupt = create!(IssueView::factory() {
            workspace_id: r.a.workspace.id,
            owner_user_id: r.a.user.id,
            name: "Corrupt",
            scope: "team",
            team_id: Some(r.b.team.id),
        })
        .await?;
        let response = app.get("/views").acting_as(&r.a.user).await;
        let page = response.assert_inertia();
        let props = Value::Object(page.page().props.clone());
        let row = props["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|view| view["name"] == "Corrupt")
            .unwrap();
        assert_eq!(row["team"], Value::Null);
        assert!(!props.to_string().contains(&r.b.team.key));

        let response = app.get(format!("/views/{}", corrupt.id)).acting_as(&r.a.user).await;
        let location = response.header("location").unwrap_or_default().to_owned();
        assert!(location.ends_with("/issues"), "{location}");
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// PHP's own tests (Favourites/ToggleTest, HandleInertiaPayloadTest, IssueDetailWithFavouriteStarTest),
// the role matrix, and what the port adds: bounds on the filters, a redirect that stays local.

mod behaviour {
    use app::models::User;
    use app::modules::favourites::models::UserFavourite;
    use app::modules::views::models::IssueView;
    use laravel::model::create;
    use laravel::testing::prelude::*;
    use serde_json::{Value, json};

    use crate::leaks::{answer, favourite, rows, view};
    use crate::support::{WsFixture, join, two_workspaces};

    const VIEW_TYPE: &str = "App\\Modules\\Views\\Models\\IssueView";

    async fn toggle(app: &Application, user: &User, body: Value) -> (u16, Value) {
        answer(app.post("/favourites/toggle"), user, body).await
    }

    async fn favourites_of(user: &User, a: &WsFixture) -> laravel::Result<Vec<UserFavourite>> {
        UserFavourite::query()
            .filter(UserFavourite::user_id.eq(user.id) & UserFavourite::workspace_id.eq(a.workspace.id))
            .order_by(UserFavourite::id)
            .get()
            .await
    }

    /// Final review m1: a view deleted after the request read it (the owner's other tab) is the
    /// route's `404 View not found.`, as task 3.12 made the same race for issues and projects; the
    /// door's `403` before. The stale read is the `IssueView` passed in.
    #[laravel::test]
    async fn a_view_deleted_since_it_was_read_is_not_found(app: Application) -> laravel::Result<()> {
        use app::modules::views::write::delete_view;
        let (a, _b) = two_workspaces(&app).await?;
        let ws = a.door().await?;
        let stale = view(&a, &a.user, "Twice", "personal").await?;
        delete_view(&ws, &stale).await?;
        let again = delete_view(&ws, &stale).await.expect_err("gone");
        assert_eq!(
            (again.status().as_u16(), again.to_string()),
            (404, "View not found.".to_owned())
        );
        Ok(())
    }

    // ---- ToggleTest ----

    #[laravel::test]
    async fn guests_are_sent_to_login(app: Application) -> laravel::Result<()> {
        let response = app
            .post("/favourites/toggle")
            .json(json!({ "kind": "inbox", "href": "/inbox", "label": "Inbox" }))
            .header("accept", "text/html")
            .await;
        response.assert_redirect_to("/login");
        Ok(())
    }

    #[laravel::test]
    async fn starring_a_page_makes_a_row_and_twice_removes_it(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let body = json!({ "kind": "inbox", "href": "/inbox", "label": "Inbox", "icon": "Inbox" });
        let page = |body: Value| {
            app.post("/favourites/toggle")
                .acting_as(&a.user)
                .json(body)
                .header("accept", "text/html")
        };
        let response = page(body.clone()).await;
        response.assert_redirect();
        response.assert_session_has("favourite_starred", true);
        let rows = favourites_of(&a.user, &a).await?;
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (
                rows[0].href.as_str(),
                rows[0].label.as_str(),
                rows[0].icon.as_deref(),
                rows[0].sort_order
            ),
            ("/inbox", "Inbox", Some("Inbox"), 0)
        );

        let response = page(body).await;
        response.assert_session_has("favourite_starred", false);
        assert!(favourites_of(&a.user, &a).await?.is_empty());
        Ok(())
    }

    #[laravel::test]
    async fn starring_an_issue_stores_its_target(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let issue = &a.issues[0];
        let target = "App\\Modules\\Issues\\Models\\Issue";
        let (status, body) = toggle(
            &app,
            &a.user,
            json!({ "kind": "issue", "href": "/issues/AAA-1", "label": "AAA-1 Test", "icon": "Circle",
                    "target_type": target, "target_id": issue.id }),
        )
        .await;
        assert_eq!((status, &body["starred"]), (200, &json!(true)));
        let row = &favourites_of(&a.user, &a).await?[0];
        assert_eq!(
            (row.kind.as_str(), row.target_type.as_deref(), row.target_id),
            ("issue", Some(target), Some(issue.id))
        );
        Ok(())
    }

    /// A favourite is its user's and its workspace's: another member does not see it, and the same user,
    /// working in another workspace, neither sees, renames, reorders nor deletes it from there.
    #[laravel::test]
    async fn a_star_is_the_users_and_the_workspaces(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let second = create!(User::factory() {}).await?;
        join(&a.workspace, &second, "member").await?;
        join(&b.workspace, &a.user, "member").await?;
        let in_workspace = |id: u64| json!({ "current_workspace_id": id });

        let response = app
            .post("/favourites/toggle")
            .acting_as(&a.user)
            .with_session(in_workspace(a.workspace.id))
            .json(json!({ "kind": "inbox", "href": "/inbox", "label": "Inbox" }))
            .await;
        response.assert_ok();
        let mine = favourites_of(&a.user, &a).await?;
        assert_eq!(mine.len(), 1);
        assert_eq!(favourites_of(&second, &a).await?.len(), 0, "not shown to another user");

        // From B the same user sees no favourite, and cannot touch the one of A.
        let from_b = |request: laravel::testing::TestRequest| {
            request
                .acting_as(&a.user)
                .with_session(in_workspace(b.workspace.id))
                .header("accept", "application/json")
        };
        let page = from_b(app.get("/inbox")).await;
        page.assert_ok();
        let props = serde_json::to_value(&page.assert_inertia().page().props).unwrap();
        assert_eq!(props["workspace"]["id"], json!(b.workspace.id));
        assert_eq!(
            props["workspace"]["favourites"],
            json!([]),
            "not listed in another workspace"
        );
        for request in [
            app.patch(format!("/favourites/{}", mine[0].id)),
            app.delete(format!("/favourites/{}", mine[0].id)),
        ] {
            let response = from_b(request).json(json!({ "sort_order": 3 })).await;
            assert_eq!(response.status().as_u16(), 404);
            assert_eq!(response.json()["message"], "Favourite not found.");
        }
        let still = favourites_of(&a.user, &a).await?;
        assert_eq!(
            (still.len(), still[0].sort_order),
            (1, 0),
            "neither renamed, reordered nor deleted"
        );

        // From A they can.
        let response = app
            .patch(format!("/favourites/{}", mine[0].id))
            .acting_as(&a.user)
            .with_session(in_workspace(a.workspace.id))
            .json(json!({ "sort_order": 3 }))
            .await;
        assert_eq!(response.status().as_u16(), 302);
        assert_eq!(favourites_of(&a.user, &a).await?[0].sort_order, 3);
        Ok(())
    }

    #[laravel::test]
    async fn an_unknown_kind_is_refused(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let response = app
            .post("/favourites/toggle")
            .acting_as(&a.user)
            .json(json!({ "kind": "random_kind", "href": "/x", "label": "X" }))
            .await;
        response.assert_invalid(&["kind"]);
        Ok(())
    }

    #[laravel::test]
    async fn removing_a_favourite_deletes_the_row_and_not_anothers(app: Application) -> laravel::Result<()> {
        let r = rows(&app).await?;
        let response = app
            .delete(format!("/favourites/{}", r.a_favourite.id))
            .acting_as(&r.a.user)
            .await;
        response.assert_redirect();
        assert!(favourites_of(&r.a.user, &r.a).await?.is_empty());

        let response = app
            .delete(format!("/favourites/{}", r.other_favourite.id))
            .acting_as(&r.a.user)
            .await;
        response.assert_not_found();
        assert_eq!(favourites_of(&r.other, &r.a).await?.len(), 1, "the row was not deleted");
        Ok(())
    }

    // ---- HandleInertiaPayloadTest ----

    async fn sidebar(app: &Application, user: &User) -> Value {
        let response = app.get("/inbox").acting_as(user).await;
        response.assert_ok();
        let page = response.assert_inertia();
        serde_json::to_value(&page.page().props).unwrap()["workspace"]["favourites"].clone()
    }

    #[laravel::test]
    async fn the_sidebar_lists_the_users_favourites_by_sort_order_then_id(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        assert_eq!(sidebar(&app, &a.user).await, json!([]));
        create!(UserFavourite::factory() {
            workspace: &a.workspace, user: &a.user, label: "Inbox", href: "/inbox", sort_order: 1u32,
        })
        .await?;
        create!(UserFavourite::factory() {
            workspace: &a.workspace, user: &a.user, kind: "page", label: "Projects", icon: "FolderKanban",
            href: "/projects", sort_order: 0u32,
        })
        .await?;
        let other = create!(User::factory() {}).await?;
        join(&a.workspace, &other, "member").await?;
        create!(UserFavourite::factory() { workspace: &a.workspace, user: &other, label: "Other inbox" }).await?;

        let list = sidebar(&app, &a.user).await;
        let labels: Vec<&str> = list
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["Projects", "Inbox"]);
        assert_eq!(list[0]["kind"], "page");
        assert_eq!(list[0]["href"], "/projects");
        assert_eq!(list[0]["icon"], "FolderKanban");
        Ok(())
    }

    // ---- IssueDetailWithFavouriteStarTest ----

    #[laravel::test]
    async fn a_starred_issue_is_in_the_sidebar_of_the_next_request(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let issue = &a.issues[0];
        let target = "App\\Modules\\Issues\\Models\\Issue";
        toggle(
            &app,
            &a.user,
            json!({ "kind": "issue", "href": "/issues/AAA-1", "label": "AAA-1 Star me", "icon": "Circle",
                    "target_type": target, "target_id": issue.id }),
        )
        .await;
        let response = app.get("/issues/AAA-1").acting_as(&a.user).await;
        response.assert_ok();
        let page = response.assert_inertia();
        let props = serde_json::to_value(&page.page().props).unwrap();
        let favourites = props["workspace"]["favourites"].as_array().unwrap();
        assert_eq!(favourites.len(), 1);
        assert_eq!(
            (
                &favourites[0]["kind"],
                &favourites[0]["label"],
                &favourites[0]["href"],
                &favourites[0]["icon"],
                &favourites[0]["target_id"]
            ),
            (
                &json!("issue"),
                &json!("AAA-1 Star me"),
                &json!("/issues/AAA-1"),
                &json!("Circle"),
                &json!(issue.id)
            )
        );
        Ok(())
    }

    async fn flag(id: u64) -> laravel::Result<bool> {
        Ok(IssueView::query()
            .filter(IssueView::id.eq(id))
            .first()
            .await?
            .unwrap()
            .is_favorite)
    }

    #[laravel::test]
    async fn starring_a_view_flips_its_flag_both_ways(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let mine = view(&a, &a.user, "My in-progress", "personal").await?;
        let body = json!({ "kind": "view", "href": format!("/views/{}", mine.id), "label": "My in-progress",
                           "icon": "Eye", "target_type": VIEW_TYPE, "target_id": mine.id });
        toggle(&app, &a.user, body.clone()).await;
        assert!(flag(mine.id).await?);
        toggle(&app, &a.user, body).await;
        assert!(!flag(mine.id).await?);
        Ok(())
    }

    // ---- D39: the flag is one shared flag ----

    #[laravel::test]
    async fn the_favourite_flag_is_shared_by_everyone_who_sees_the_view(app: Application) -> laravel::Result<()> {
        let r = rows(&app).await?;
        // `a_workspace_view` is a workspace view of A: another member flips it for everyone.
        let response = app
            .post(format!("/views/{}/favorite", r.a_workspace_view.id))
            .acting_as(&r.other)
            .await;
        response.assert_redirect();
        assert!(flag(r.a_workspace_view.id).await?);
        // Their own toggle, then, clears the one flag the owner sees too.
        toggle(
            &app,
            &r.a.user,
            json!({ "kind": "view", "href": "/v", "label": "V", "target_id": r.a_workspace_view.id }),
        )
        .await;
        assert!(
            flag(r.a_workspace_view.id).await?,
            "starring sets it (it was already set)"
        );
        toggle(
            &app,
            &r.a.user,
            json!({ "kind": "view", "href": "/v", "label": "V", "target_id": r.a_workspace_view.id }),
        )
        .await;
        assert!(
            !flag(r.a_workspace_view.id).await?,
            "unstarring clears it for the other member too"
        );
        Ok(())
    }

    #[laravel::test]
    async fn another_kind_with_a_views_id_does_not_touch_the_view(app: Application) -> laravel::Result<()> {
        let r = rows(&app).await?;
        toggle(
            &app,
            &r.a.user,
            json!({ "kind": "issue", "href": "/issues/x", "label": "x", "target_type": "T", "target_id": r.a_workspace_view.id }),
        )
        .await;
        assert!(!flag(r.a_workspace_view.id).await?);
        Ok(())
    }

    /// A favourite row that points at a view the caller cannot see (copied data) is still theirs to
    /// remove, and removing it leaves that view's flag alone.
    #[laravel::test]
    async fn removing_a_favourite_of_a_view_one_cannot_see_leaves_the_view_alone(
        app: Application,
    ) -> laravel::Result<()> {
        let r = rows(&app).await?;
        let private = create!(IssueView::factory() {
            workspace_id: r.a.workspace.id,
            owner_user_id: r.other.id,
            name: "Private and starred",
            scope: "personal",
            is_favorite: true,
        })
        .await?;
        let row = favourite(&r.a, &r.a.user, "stale", Some(&private)).await?;
        let response = app.delete(format!("/favourites/{}", row.id)).acting_as(&r.a.user).await;
        response.assert_redirect();
        assert!(flag(private.id).await?, "the other member's flag is untouched");
        assert!(
            UserFavourite::query()
                .filter(UserFavourite::id.eq(row.id))
                .first()
                .await?
                .is_none()
        );
        Ok(())
    }

    // ---- roles (decision D21: no policy, a guest writes too) ----

    #[laravel::test]
    async fn every_role_can_write_views_and_favourites(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        for role in ["owner", "admin", "member", "guest"] {
            let user = if role == "owner" {
                a.user.clone()
            } else {
                let user = create!(User::factory() {}).await?;
                join(&a.workspace, &user, role).await?;
                user
            };
            let (status, _) = answer(
                app.post("/views"),
                &user,
                json!({ "name": format!("{role} view"), "scope": "workspace" }),
            )
            .await;
            assert_eq!(status, 302, "{role} creates a view");
            let mine = IssueView::query()
                .filter(IssueView::name.eq(format!("{role} view")))
                .first()
                .await?
                .unwrap();
            assert_eq!(mine.owner_user_id, user.id);
            let (status, _) = answer(
                app.patch(format!("/views/{}", mine.id)),
                &user,
                json!({ "name": format!("{role} renamed") }),
            )
            .await;
            assert_eq!(status, 302, "{role} edits their view");
            let (status, _) = answer(app.post(format!("/views/{}/favorite", mine.id)), &user, json!({})).await;
            assert_eq!(status, 302, "{role} flips the flag");
            let (status, body) = toggle(
                &app,
                &user,
                json!({ "kind": "inbox", "href": "/inbox", "label": "Inbox" }),
            )
            .await;
            assert_eq!((status, &body["starred"]), (200, &json!(true)), "{role} stars a page");
            let (status, _) = answer(app.delete(format!("/views/{}", mine.id)), &user, json!({})).await;
            assert_eq!(status, 302, "{role} deletes their view");
        }
        Ok(())
    }

    // ---- the filters: bounded when stored, a local redirect when read ----

    async fn stored(app: &Application, a: &WsFixture, filters: Value) -> (u16, Value) {
        answer(
            app.post("/views"),
            &a.user,
            json!({ "name": "Bounded", "scope": "personal", "filters": filters }),
        )
        .await
    }

    #[laravel::test]
    async fn filters_must_be_an_array_or_an_object_of_a_bounded_size(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let nest = |levels: usize| (0..levels).fold(json!(1), |inner, _| json!({ "k": inner }));
        // Ten levels of nesting (the filter bar writes one) and a few kilobytes are fine.
        assert_eq!(stored(&app, &a, nest(9)).await.0, 302);
        assert_eq!(
            stored(&app, &a, nest(10)).await.0,
            302,
            "ten containers deep is the limit"
        );
        assert_eq!(
            stored(&app, &a, json!({ "labels": (0..500).collect::<Vec<_>>() }))
                .await
                .0,
            302
        );

        // The bound is on the JSON that is stored, escapes included: a control character takes six bytes.
        let escaped = stored(&app, &a, json!({ "state": "\u{1}".repeat(3_000) })).await;
        assert_eq!(escaped.0, 422, "18000 bytes once escaped: {escaped:?}");
        assert_eq!(stored(&app, &a, json!({ "state": "x".repeat(16_000) })).await.0, 302);

        let too_deep = stored(&app, &a, nest(11)).await;
        assert_eq!(too_deep.0, 422);
        assert!(
            too_deep.1["errors"]["filters"][0].as_str().unwrap().contains("nested"),
            "{too_deep:?}"
        );
        let too_big = stored(&app, &a, json!({ "state": "x".repeat(20_000) })).await;
        assert_eq!(too_big.0, 422);
        assert!(
            too_big.1["errors"]["filters"][0]
                .as_str()
                .unwrap()
                .contains("must not be greater"),
            "{too_big:?}"
        );
        assert_eq!(
            stored(&app, &a, json!("priority=1")).await.1["errors"]["filters"][0],
            "The filters field must be an array."
        );

        // Edits are held to the same bounds, and `null` is not a way to clear the column.
        let mine = view(&a, &a.user, "Mine", "personal").await?;
        for filters in [json!("x"), json!(null), nest(11)] {
            let (status, body) = answer(
                app.patch(format!("/views/{}", mine.id)),
                &a.user,
                json!({ "filters": filters }),
            )
            .await;
            assert_eq!(status, 422, "{body}");
            assert!(body["errors"]["filters"].is_array());
        }
        Ok(())
    }

    /// PHP decodes the stored JSON into arrays: whatever object has the keys 0, 1, ... in order is a list,
    /// at every level, when the list page shows it (MySQL sorts the keys of a stored object).
    #[laravel::test]
    async fn the_list_page_shows_filters_as_php_arrays(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let (status, _) = stored(
            &app,
            &a,
            json!({ "1": "b", "0": "a", "n": { "2": "x", "1": "y", "0": "z" }, "e": {}, "mixed": { "0": 1, "k": 2 } }),
        )
        .await;
        assert_eq!(status, 302);
        let response = app.get("/views").acting_as(&a.user).await;
        let props = serde_json::to_value(&response.assert_inertia().page().props).unwrap();
        let row = &props["views"][0];
        let doc = crate::fixture("inertia-views-index-filters-normalised.json");
        let php_row = doc["props"]["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|view| view["name"] == "zz_order")
            .unwrap();
        assert_eq!(
            serde_json::to_string(&row["filters"]).unwrap(),
            serde_json::to_string(&php_row["filters"]).unwrap(),
            "as PHP renders the same input"
        );
        assert_eq!(row["filters"]["n"], json!(["z", "y", "x"]));
        assert_eq!(row["filters"]["e"], json!([]));
        Ok(())
    }

    #[laravel::test]
    async fn an_empty_object_is_stored_and_shown_as_an_empty_list(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        assert_eq!(stored(&app, &a, json!({})).await.0, 302);
        let made = IssueView::query()
            .filter(IssueView::name.eq("Bounded"))
            .first()
            .await?
            .unwrap();
        assert_eq!(made.filters, json!([]));
        // And an object whose keys are 0, 1, ... is the list PHP would store.
        let (status, _) = stored(&app, &a, json!({ "0": "a", "1": "b" })).await;
        assert_eq!(status, 302);
        let listed = IssueView::query()
            .filter(IssueView::name.eq("Bounded"))
            .order_by(IssueView::id)
            .get()
            .await?;
        assert_eq!(listed[1].filters, json!(["a", "b"]));
        Ok(())
    }

    #[laravel::test]
    async fn a_text_column_stops_at_its_size(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let mine = view(&a, &a.user, "Mine", "personal").await?;
        // The column holds bytes: 40000 two-byte characters are refused, and the message says bytes.
        let (status, body) = answer(
            app.patch(format!("/views/{}", mine.id)),
            &a.user,
            json!({ "description": "\u{f1}".repeat(40_000) }),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body["errors"]["description"][0],
            "The description field must not be greater than 65535 bytes."
        );
        for (len, status) in [(65_535, 302), (65_536, 422)] {
            let (got, body) = answer(
                app.patch(format!("/views/{}", mine.id)),
                &a.user,
                json!({ "description": "d".repeat(len) }),
            )
            .await;
            assert_eq!(got, status, "{len} bytes: {body}");
        }
        Ok(())
    }

    /// Whatever a view stores, the redirect starts with `/issues` and every stored piece is encoded:
    /// no value can turn it into another URL.
    #[laravel::test]
    async fn the_redirect_of_a_view_is_always_a_local_path(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let hostile = [
            "//evil.example/x",
            "https://evil.example",
            "\\\\evil.example",
            "javascript:alert(1)",
            "/\\evil.example",
            "?x=1#frag",
            "a&b=c#d",
            "%0d%0aLocation: https://evil.example",
            "\r\nLocation: https://evil.example",
            "é ü \u{1F600}",
        ];
        for text in hostile {
            let made = create!(IssueView::factory() {
                workspace_id: a.workspace.id,
                owner_user_id: a.user.id,
                name: "Hostile",
                scope: "workspace",
                filters: json!({ "team": text, "assignee": text, "state": text, "labels": [text, 5], "priority": text }),
                grouping: text,
                sorting: text,
            })
            .await?;
            let response = app.get(format!("/views/{}", made.id)).acting_as(&a.user).await;
            assert_eq!(response.status().as_u16(), 302);
            let location = response.header("location").unwrap_or_default().to_owned();
            let path = location
                .split_once("://")
                .map_or(location.as_str(), |(_, rest)| &rest[rest.find('/').unwrap_or(0)..]);
            assert!(
                path == "/issues" || path.starts_with("/issues?"),
                "{text:?} made the redirect {location:?}"
            );
            let query = path.strip_prefix("/issues?").unwrap_or_default();
            assert!(
                query
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_.%+=&".contains(&byte)),
                "{text:?}: the query holds a raw byte: {query}"
            );
            assert!(!query.contains("//") && !query.contains('#'), "{query}");
        }
        Ok(())
    }

    /// A numeric `{view}` beyond the id range names nothing (decision D37; PHP: a 500).
    #[laravel::test]
    async fn an_id_beyond_the_range_is_a_not_found(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        for uri in [
            "/views/99999999999999999999999",
            "/views/99999999999999999999999/favorite",
        ] {
            let response = if uri.ends_with("favorite") {
                app.post(uri)
            } else {
                app.get(uri)
            }
            .acting_as(&a.user)
            .await;
            assert_eq!(response.status().as_u16(), 404, "{uri}");
        }
        Ok(())
    }

    /// A team view with no team, or a deleted team's view, still redirects: the filters' own team.
    #[laravel::test]
    async fn the_team_scope_beats_the_filters_team(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let made = create!(IssueView::factory() {
            workspace_id: a.workspace.id,
            owner_user_id: a.user.id,
            name: "Team view",
            scope: "team",
            team_id: Some(a.team.id),
            filters: json!({ "team": "ELSE" }),
        })
        .await?;
        let response = app.get(format!("/views/{}", made.id)).acting_as(&a.user).await;
        assert!(
            response
                .header("location")
                .unwrap()
                .ends_with(&format!("/issues?team={}", a.team.key))
        );
        Ok(())
    }
}
