//! Task 3.6: the cycles routes (`GET /cycles`, `GET /cycles/{number}`, `POST /cycles`,
//! `PATCH /cycles/{number}`) compared with the fixtures of `tools/reference/sections/p3-6-cycles.php`.
//!
//! [`world`] is that section's data, step by step and minute by minute: keep the two in sync. The
//! pages are requested at the section's clock (2026-03-04 12:00 UTC); the writes replay the dump's
//! cases in file order, each at the minute the dump ran it.

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::cycles::models::{Cycle, CycleResource};
use app::modules::issues::models::Issue;
use app::modules::media::models::{CYCLE_RESOURCE_MEDIA, Media};
use app::modules::projects::models::Project;
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use app::modules::workspaces::models::Workspace;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use regex::Regex;
use serde_json::{Map, Value, json};
use support::join;
use support::normalize::normalize;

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

const DEFAULT_STATES: [(&str, &str, &str); 6] = [
    ("Triage", "triage", "#94a3b8"),
    ("Backlog", "backlog", "#64748b"),
    ("Todo", "unstarted", "#475569"),
    ("In Progress", "started", "#facc15"),
    ("Done", "completed", "#10b981"),
    ("Canceled", "canceled", "#ef4444"),
];

pub struct World {
    pub users: HashMap<&'static str, User>,
    pub workspace: Workspace,
    pub other: Workspace,
    pub teams: HashMap<&'static str, Team>,
    pub states: HashMap<&'static str, Vec<WorkflowState>>,
}

impl World {
    fn state(&self, team: &str, name: &str) -> &WorkflowState {
        self.states[team].iter().find(|state| state.name == name).unwrap()
    }
}

#[derive(Default)]
struct Spec {
    priority: u8,
    cycle: Option<u64>,
    assignee: Option<u64>,
    project: Option<u64>,
    started: Option<&'static str>,
    completed: Option<&'static str>,
    canceled: Option<&'static str>,
    archived: Option<&'static str>,
}

async fn team(
    workspace: &Workspace,
    name: &str,
    key: &str,
    color: &str,
) -> laravel::Result<(Team, Vec<WorkflowState>)> {
    let team = create!(Team::factory() { workspace: workspace, name: name, key: key, color: color }).await?;
    let mut states = Vec::new();
    for (position, (name, kind, color)) in (0_u16..).zip(DEFAULT_STATES) {
        states.push(
            create!(WorkflowState::factory() {
                team: &team,
                name: name,
                kind: kind,
                color: color,
                position: position,
            })
            .await?,
        );
    }
    Ok((team, states))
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

async fn cycle(
    team: &Team,
    number: u32,
    name: &str,
    from: &str,
    to: &str,
    completed: Option<&str>,
    description: Option<&str>,
) -> laravel::Result<Cycle> {
    let mut cycle = create!(Cycle::factory() {
        team: team,
        name: name,
        number: number,
        description: description.map(str::to_owned),
        starts_at: ts(from),
        ends_at: ts(to),
    })
    .await?;
    if let Some(completed) = completed {
        update!(cycle {
            completed_at: ts(completed)
        })
        .await?;
    }
    Ok(cycle)
}

/// The dump section's data. Returns the world with the clock left at the end of the seeding.
pub async fn world(app: &Application) -> laravel::Result<World> {
    at(app, "2026-03-02 09:00:00");
    let sam = user("Sam Owner", "sam@cycles.test").await?;
    let dan = user("Dan Admin", "dan@cycles.test").await?;
    let mia = user("Mia Member", "mia@cycles.test").await?;
    let gus = user("Gus Guest", "gus@cycles.test").await?;
    let ben = user("Ben Other", "ben@cycles.test").await?;
    let lone = user("Lone Owner", "lone@cycles.test").await?;
    let ws = workspace("Cycle Lab", "cycle-lab", &sam).await?;
    join(&ws, &dan, "admin").await?;
    join(&ws, &mia, "member").await?;
    join(&ws, &gus, "guest").await?;
    let other = workspace("Other Lab", "other-lab", &ben).await?;
    let _lone_ws = workspace("Lone Lab", "lone-lab", &lone).await?;

    at(app, "2026-03-02 09:01:00");
    let (core, core_states) = team(&ws, "Core", "CYC", "#6366f1").await?;
    let (design, design_states) = team(&ws, "Design", "DSG", "#ec4899").await?;
    let (empty, empty_states) = team(&ws, "Empty", "EMP", "#14b8a6").await?;
    let (other_team, other_states) = team(&other, "Elsewhere", "OTH", "#f59e0b").await?;

    at(app, "2026-03-02 09:02:00");
    let mut labels = HashMap::new();
    for (name, color) in [("bug", "#ef4444"), ("feature", "#22c55e"), ("docs", "#3b82f6")] {
        labels.insert(
            name,
            create!(Label::factory() { team: &core, name: name, color: color }).await?,
        );
    }
    let ux = create!(Label::factory() { team: &design, name: "ux", color: "#a855f7" }).await?;
    let project = |workspace: &Workspace,
                   creator: &User,
                   name: &'static str,
                   slug: &'static str,
                   color: &'static str,
                   icon: &'static str| {
        let (workspace, creator_id) = (workspace.clone(), creator.id);
        async move {
            create!(Project::factory() {
                workspace: &workspace,
                name: name,
                slug: slug,
                creator_user_id: creator_id,
                color: color,
                icon: icon,
            })
            .await
        }
    };
    let platform = project(&ws, &sam, "Platform", "platform", "#0ea5e9", "rocket").await?;
    let website = project(&ws, &sam, "Website", "website", "#f97316", "globe").await?;
    let mut old = project(&ws, &sam, "Old", "old", "#111111", "box").await?;
    project(&other, &ben, "Elsewhere project", "elsewhere", "#222222", "cube").await?;

    at(app, "2026-03-02 09:10:00");
    let cycle1 = cycle(
        &core,
        1,
        "Sprint 1",
        "2026-02-02 00:00:00",
        "2026-02-16 00:00:00",
        None,
        None,
    )
    .await?;
    let cycle2 = cycle(
        &core,
        2,
        "Sprint 2",
        "2026-02-16 00:00:00",
        "2026-03-09 00:00:00",
        Some("2026-03-01 10:30:00"),
        Some("Finished early, nothing left"),
    )
    .await?;
    let cycle3 = cycle(
        &core,
        3,
        "Sprint 3",
        "2026-03-02 00:00:00",
        "2026-03-16 00:00:00",
        None,
        Some("The current one\n\nWith **markdown**"),
    )
    .await?;
    let cycle4 = cycle(
        &core,
        4,
        "Sprint 4",
        "2026-03-16 00:00:00",
        "2026-03-30 00:00:00",
        None,
        None,
    )
    .await?;
    cycle(
        &core,
        5,
        "Sprint 5",
        "2026-03-30 00:00:00",
        "2026-04-13 00:00:00",
        None,
        None,
    )
    .await?;
    let design_cycle = cycle(
        &design,
        1,
        "Design Sprint",
        "2026-03-02 00:00:00",
        "2026-03-16 00:00:00",
        None,
        None,
    )
    .await?;
    let other_cycle = cycle(
        &other_team,
        1,
        "Elsewhere Sprint",
        "2026-03-02 00:00:00",
        "2026-03-16 00:00:00",
        None,
        None,
    )
    .await?;

    let mut teams = HashMap::new();
    teams.insert("CYC", core.clone());
    teams.insert("DSG", design.clone());
    teams.insert("EMP", empty.clone());
    teams.insert("OTH", other_team.clone());
    let mut states = HashMap::new();
    states.insert("CYC", core_states);
    states.insert("DSG", design_states);
    states.insert("EMP", empty_states);
    states.insert("OTH", other_states);
    let users = HashMap::from([
        ("sam", sam),
        ("dan", dan),
        ("mia", mia),
        ("gus", gus),
        ("ben", ben),
        ("lone", lone),
    ]);
    let world = World {
        users,
        workspace: ws.clone(),
        other,
        teams,
        states,
    };

    let sam_id = world.users["sam"].id;
    let mia_id = world.users["mia"].id;
    let make =
        |when: &'static str, key: &'static str, number: u64, title: &'static str, state: &'static str, spec: Spec| {
            let world = &world;
            async move {
                at(app, when);
                let team = &world.teams[key];
                let creator = if key == "OTH" {
                    &world.users["ben"]
                } else {
                    &world.users["sam"]
                };
                let mut draft = Issue::factory()
                    .in_team(team, world.state(key, state), creator)
                    .create()
                    .number(number)
                    .title(title)
                    .priority(spec.priority);
                if let Some(id) = spec.cycle {
                    draft = draft.cycle_id(id);
                }
                if let Some(id) = spec.assignee {
                    draft = draft.assignee_user_id(id);
                }
                if let Some(id) = spec.project {
                    draft = draft.project_id(id);
                }
                for (value, set) in [
                    (spec.started, 0),
                    (spec.completed, 1),
                    (spec.canceled, 2),
                    (spec.archived, 3),
                ] {
                    if let Some(when) = value {
                        draft = match set {
                            0 => draft.started_at(ts(when)),
                            1 => draft.completed_at(ts(when)),
                            2 => draft.canceled_at(ts(when)),
                            _ => draft.archived_at(ts(when)),
                        };
                    }
                }
                draft.await
            }
        };
    let attach = |issue: &Issue, label: &Label| {
        let (issue_id, label_id) = (issue.id, label.id);
        async move { create!(IssueLabel::factory() { issue_id: issue_id, label_id: label_id }).await }
    };

    make(
        "2026-02-03 10:00:00",
        "CYC",
        9,
        "Past done",
        "Done",
        Spec {
            priority: 3,
            cycle: Some(cycle1.id),
            completed: Some("2026-02-10 10:00:00"),
            ..Spec::default()
        },
    )
    .await?;
    make(
        "2026-02-04 10:00:00",
        "CYC",
        10,
        "Past started",
        "In Progress",
        Spec {
            cycle: Some(cycle1.id),
            started: Some("2026-02-05 10:00:00"),
            ..Spec::default()
        },
    )
    .await?;
    make(
        "2026-02-17 10:00:00",
        "CYC",
        11,
        "Early done",
        "Done",
        Spec {
            priority: 2,
            cycle: Some(cycle2.id),
            assignee: Some(mia_id),
            completed: Some("2026-02-25 10:00:00"),
            ..Spec::default()
        },
    )
    .await?;

    let i1 = make(
        "2026-03-02 10:00:00",
        "CYC",
        1,
        "Plan sprint",
        "Done",
        Spec {
            priority: 1,
            cycle: Some(cycle3.id),
            assignee: Some(mia_id),
            project: Some(platform.id),
            started: Some("2026-03-02 11:00:00"),
            completed: Some("2026-03-03 15:00:00"),
            ..Spec::default()
        },
    )
    .await?;
    attach(&i1, &labels["bug"]).await?;
    attach(&i1, &labels["feature"]).await?;
    make(
        "2026-03-02 12:00:00",
        "CYC",
        6,
        "Archived work",
        "Todo",
        Spec {
            priority: 2,
            cycle: Some(cycle3.id),
            archived: Some("2026-03-04 08:00:00"),
            ..Spec::default()
        },
    )
    .await?;
    let mut i7 = make(
        "2026-03-02 13:00:00",
        "CYC",
        7,
        "Trashed work",
        "Todo",
        Spec {
            priority: 3,
            cycle: Some(cycle3.id),
            ..Spec::default()
        },
    )
    .await?;
    let i2 = make(
        "2026-03-03 10:00:00",
        "CYC",
        2,
        "Build login",
        "In Progress",
        Spec {
            priority: 2,
            cycle: Some(cycle3.id),
            assignee: Some(sam_id),
            project: Some(platform.id),
            started: Some("2026-03-03 11:00:00"),
            ..Spec::default()
        },
    )
    .await?;
    attach(&i2, &labels["bug"]).await?;
    make(
        "2026-03-03 12:00:00",
        "CYC",
        8,
        "Old project work",
        "Backlog",
        Spec {
            priority: 2,
            cycle: Some(cycle3.id),
            project: Some(old.id),
            ..Spec::default()
        },
    )
    .await?;
    at(app, "2026-03-03 12:30:00");
    update!(old {
        deleted_at: laravel::now()
    })
    .await?;
    let d1 = make(
        "2026-03-03 13:00:00",
        "DSG",
        1,
        "Design review",
        "Backlog",
        Spec {
            priority: 1,
            cycle: Some(cycle3.id),
            assignee: Some(sam_id),
            ..Spec::default()
        },
    )
    .await?;
    attach(&d1, &ux).await?;
    let i3 = make(
        "2026-03-04 09:00:00",
        "CYC",
        3,
        "Write docs",
        "Todo",
        Spec {
            cycle: Some(cycle3.id),
            ..Spec::default()
        },
    )
    .await?;
    attach(&i3, &labels["docs"]).await?;
    make(
        "2026-03-04 09:30:00",
        "CYC",
        4,
        "Ship hotfix",
        "Done",
        Spec {
            priority: 3,
            cycle: Some(cycle3.id),
            assignee: Some(mia_id),
            project: Some(website.id),
            ..Spec::default()
        },
    )
    .await?;
    make(
        "2026-03-04 10:00:00",
        "CYC",
        5,
        "Dropped idea",
        "Canceled",
        Spec {
            priority: 4,
            cycle: Some(cycle3.id),
            assignee: Some(mia_id),
            canceled: Some("2026-03-04 10:30:00"),
            ..Spec::default()
        },
    )
    .await?;
    make(
        "2026-03-04 11:00:00",
        "CYC",
        12,
        "Next up",
        "Todo",
        Spec {
            priority: 2,
            cycle: Some(cycle4.id),
            ..Spec::default()
        },
    )
    .await?;
    make(
        "2026-03-04 11:10:00",
        "DSG",
        2,
        "Design polish",
        "Todo",
        Spec {
            priority: 3,
            cycle: Some(design_cycle.id),
            ..Spec::default()
        },
    )
    .await?;
    make(
        "2026-03-04 11:20:00",
        "OTH",
        1,
        "Elsewhere issue",
        "Todo",
        Spec {
            priority: 1,
            cycle: Some(other_cycle.id),
            ..Spec::default()
        },
    )
    .await?;
    at(app, "2026-03-04 11:30:00");
    update!(i7 {
        deleted_at: laravel::now()
    })
    .await?;
    let (mut core, mut design, mut other_team) = (core, design, other_team);
    update!(core { issue_counter: 12_u64 }).await?;
    update!(design { issue_counter: 2_u64 }).await?;
    update!(other_team { issue_counter: 1_u64 }).await?;

    // The resources of the completed cycle: the dump posted them through the routes.
    at(app, "2026-03-02 10:00:00");
    create!(CycleResource::factory() {
        cycle_id: cycle2.id,
        kind: "link",
        name: "Retro notes",
        url: "https://example.com/retro",
        created_by_user_id: sam_id,
    })
    .await?;
    at(app, "2026-03-02 10:05:00");
    let file = create!(CycleResource::factory() {
        cycle_id: cycle2.id,
        kind: "file",
        name: "report.pdf",
        url: Option::<String>::None,
        created_by_user_id: mia_id,
    })
    .await?;
    create!(Media::factory() {
        model_type: CYCLE_RESOURCE_MEDIA,
        model_id: file.id,
        name: "report",
        file_name: "hashed-name.pdf",
        mime_type: "application/x-empty",
        size: 0_u64,
    })
    .await?;

    at(app, "2026-03-04 12:00:00");
    Ok(world)
}

// ---------------------------------------------------------------------------------------------
// The pages

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

fn scrub_media(value: &mut Value) {
    match value {
        Value::Object(map) => map.values_mut().for_each(scrub_media),
        Value::Array(items) => items.iter_mut().for_each(scrub_media),
        Value::String(text) => {
            let re = Regex::new(r"^(https?://<host>)(:\d+)?/(storage/\d+/[^/]+|files/cycle/\d+)$").unwrap();
            *text = re.replace(text, "$1/storage/<n>/<file>").into_owned();
        }
        _ => {}
    }
}

fn page_document(response: &TestResponse) -> Value {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    json!({ "component": page.component, "props": props, "url": page.url })
}

fn assert_same(actual: &Value, expected: &Value, what: &str) {
    assert_eq!(actual, expected, "{what}: differs from the PHP fixture");
    assert_eq!(
        serde_json::to_string_pretty(actual).unwrap(),
        serde_json::to_string_pretty(expected).unwrap(),
        "{what}: same values, but the keys are not in PHP's order"
    );
}

async fn page(app: &Application, user: &User, uri: &str) -> Value {
    let response = app.get(uri).acting_as(user).await;
    response.assert_ok();
    let mut document = normalize(&page_document(&response));
    scrub_media(&mut document);
    document
}

fn expected(name: &str) -> Value {
    let mut document = fixture(name);
    scrub_media(&mut document);
    document
}

#[laravel::test(app = app_named_like_php)]
async fn the_index_pages_match_php(app: Application) -> laravel::Result<()> {
    let world = world(&app).await?;
    let sam = &world.users["sam"];
    for (file, uri, who) in [
        ("inertia-cycles-index.json", "/cycles", "sam"),
        ("inertia-cycles-index-design.json", "/cycles?team=dsg", "sam"),
        ("inertia-cycles-index-view-current.json", "/cycles?view=current", "sam"),
        (
            "inertia-cycles-index-view-upcoming.json",
            "/cycles?view=upcoming",
            "sam",
        ),
        (
            "inertia-cycles-index-view-completed.json",
            "/cycles?view=completed",
            "sam",
        ),
        ("inertia-cycles-index-view-bogus.json", "/cycles?view=whatever", "sam"),
        (
            "inertia-cycles-index-sort-number-desc.json",
            "/cycles?sort=number_desc&team=CYC",
            "sam",
        ),
        ("inertia-cycles-index-sort-bogus.json", "/cycles?sort=name", "sam"),
        ("inertia-cycles-index-unknown-team.json", "/cycles?team=nope", "sam"),
        ("inertia-cycles-index-empty-team.json", "/cycles?team=EMP", "sam"),
        ("inertia-cycles-index-no-team.json", "/cycles", "lone"),
    ] {
        let user = if who == "sam" { sam } else { &world.users[who] };
        assert_same(&page(&app, user, uri).await, &expected(file), file);
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_show_pages_match_php(app: Application) -> laravel::Result<()> {
    let world = world(&app).await?;
    for (file, uri, who) in [
        ("inertia-cycles-show.json", "/cycles/3?team=CYC", "sam"),
        ("inertia-cycles-show-past.json", "/cycles/1?team=cyc", "mia"),
        ("inertia-cycles-show-completed.json", "/cycles/2?team=CYC", "sam"),
        ("inertia-cycles-show-upcoming.json", "/cycles/4?team=CYC", "sam"),
        ("inertia-cycles-show-empty.json", "/cycles/5?team=CYC", "sam"),
        ("inertia-cycles-show-design.json", "/cycles/1?team=DSG", "sam"),
    ] {
        assert_same(&page(&app, &world.users[who], uri).await, &expected(file), file);
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_show_errors_match_php(app: Application) -> laravel::Result<()> {
    let world = world(&app).await?;
    let sam = &world.users["sam"];
    for case in fixture("cycles-show-errors.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let response = app
            .get(case["uri"].as_str().unwrap())
            .acting_as(sam)
            .header("accept", "application/json")
            .await;
        let mut status = case["status"].as_u64().unwrap();
        // D37: a number no `u32` holds is a 404 (PHP: a `TypeError` once it overflows an `i64`).
        if name == "show_number_beyond_i64" {
            assert_eq!(status, 500, "PHP's answer");
            status = 404;
        }
        assert_eq!(u64::from(response.status().as_u16()), status, "{name}: status");
        if status == 404 && !case["body"]["message"].as_str().unwrap_or("").starts_with("The route") {
            let expected = case["body"]["message"].as_str().unwrap_or("Cycle not found.");
            let expected = if name == "show_number_beyond_i64" {
                "Cycle not found."
            } else {
                expected
            };
            assert_eq!(response.json()["message"], json!(expected), "{name}: message");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The writes

async fn snapshot(team: &Team) -> laravel::Result<Value> {
    let rows = Cycle::query()
        .filter(Cycle::team_id.eq(team.id))
        .order_by(Cycle::number)
        .get()
        .await?;
    let text = |at: &Timestamp| at.strftime("%Y-%m-%d %H:%M:%S").to_string();
    Ok(Value::Array(
        rows.iter()
            .map(|cycle| {
                json!({
                    "number": cycle.number,
                    "name": cycle.name,
                    "description": cycle.description,
                    "starts_at": text(&cycle.starts_at),
                    "ends_at": text(&cycle.ends_at),
                    "completed_at": cycle.completed_at.as_ref().map(text),
                    "created_at": cycle.created_at.as_ref().map(text),
                    "updated_at": cycle.updated_at.as_ref().map(text),
                })
            })
            .collect(),
    ))
}

async fn every_cycle(world: &World) -> laravel::Result<Value> {
    let mut all = Map::new();
    for (key, team) in &world.teams {
        all.insert((*key).to_owned(), snapshot(team).await?);
    }
    Ok(Value::Object(all))
}

fn path_of(location: &str) -> String {
    match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]).to_owned(),
        None => location.to_owned(),
    }
}

async fn send(app: &Application, world: &World, case: &Value) -> TestResponse {
    app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
    let uri = case["uri"].as_str().unwrap();
    let request = match case["method"].as_str().unwrap() {
        "POST" => app.post(uri),
        "PATCH" => app.patch(uri),
        other => panic!("no {other}"),
    }
    .acting_as(&world.users[case["as"].as_str().unwrap()])
    .from("/cycles?team=CYC");
    let request = match &case["body"] {
        Value::Null => request,
        Value::Array(items) if items.is_empty() => request.json(json!({})),
        body @ Value::Object(_) => request.json(body.clone()),
        other => panic!("unexpected body {other}"),
    };
    if case["inertia"].as_bool().unwrap() {
        request
            .header("x-inertia", "true")
            .header("accept", "application/json")
            .await
    } else {
        request.header("accept", "application/json").await
    }
}

/// Where the port refuses what PHP accepts or fails on (decisions D33, the web `date` rule, the
/// ranges of the columns): the answer is a 422 on this field, and nothing is written.
fn deviation(name: &str) -> Option<(&'static str, &'static str)> {
    const STARTS: (&str, &str) = ("starts_at", "The starts at field must be a valid date.");
    match name {
        "store_duplicate_number_is_a_500_in_php" => Some(("number", "The number has already been taken.")),
        "store_number_beyond_u32_is_a_500_in_php" => {
            Some(("number", "The number field must not be greater than 4294967295."))
        }
        "store_date_with_a_time_is_accepted_by_php"
        | "store_date_beyond_the_column_is_a_500_in_php"
        | "store_other_date_spellings_are_accepted_by_php"
        | "update_date_with_a_time_is_accepted_by_php" => Some(STARTS),
        "update_date_beyond_the_column_is_a_500_in_php" => Some(("ends_at", "The ends at field must be a valid date.")),
        _ => None,
    }
}

const ERROR_LISTS: [&str; 3] = [
    "store_starts_ok_ends_not_a_date",
    "store_impossible_day",
    "store_dates_arrays",
];

/// The cycles a PHP-only write made: the port refused them.
const PHP_ONLY: [u64; 2] = [43, 44];

/// PHP's rows without [`PHP_ONLY`], and with our default name (`Sprint 7`, PHP's `Cycle 7`).
fn without_php_only(snapshot: &Value) -> Value {
    let snapshot: Value =
        serde_json::from_str(&snapshot.to_string().replace("\"name\":\"Cycle ", "\"name\":\"Sprint ")).unwrap();
    Value::Array(
        snapshot
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| !PHP_ONLY.contains(&row["number"].as_u64().unwrap()))
            .cloned()
            .collect(),
    )
}

/// PHP refuses them for having no dates; here the team's cadence gives them (`tests/sprints.rs`).
const WITHOUT_DATES: [&str; 2] = ["store_missing_dates", "store_dates_null"];

/// Every way the answer and the cycles afterwards differ from the dump's, for one case.
async fn differences(app: &Application, world: &World, case: &Value) -> laravel::Result<Vec<String>> {
    let name = case["name"].as_str().unwrap();
    if WITHOUT_DATES.contains(&name) {
        assert_eq!(case["status"], 422, "{name}: the fixture still records PHP's answer");
        return Ok(Vec::new());
    }
    let before = every_cycle(world).await?;
    let response = send(app, world, case).await;
    let status = case["status"].as_u64().unwrap();
    let mut found = Vec::new();
    if let Some((field, message)) = deviation(name) {
        assert!(
            matches!(status, 302 | 500),
            "{name}: the fixture still records PHP's answer"
        );
        if response.status().as_u16() != 422 || response.json()["errors"][field][0] != json!(message) {
            found.push(format!(
                "{name}: expected a 422 on {field}, got {} {}",
                response.status(),
                response.text()
            ));
        }
        if every_cycle(world).await? != before {
            found.push(format!("{name}: a refused request wrote something"));
        }
        return Ok(found);
    }
    // The framework's `after_or_equal` compares only dates it can read, Laravel's reads whatever
    // `strtotime` does: with an unreadable date the list of messages of a field differs (an extra or a
    // missing "must be a date after or equal"), never the first one nor the status.
    if ERROR_LISTS.contains(&name) {
        if response.status().as_u16() != 422 {
            found.push(format!("{name}: status {}", response.status()));
        }
        for (field, messages) in case["response"]["errors"].as_object().unwrap() {
            if response.json()["errors"][field][0] != messages[0] {
                found.push(format!(
                    "{name}: first message of {field}: {}",
                    response.json()["errors"]
                ));
            }
        }
        return Ok(found);
    }
    if name == "update_number_beyond_i64" {
        assert_eq!(status, 500, "PHP's answer");
        if response.status().as_u16() != 404 {
            found.push(format!("{name}: D37 wants a 404, got {}", response.status()));
        }
        return Ok(found);
    }
    if u64::from(response.status().as_u16()) != status {
        found.push(format!(
            "{name}: status {} instead of {status}: {}",
            response.status(),
            response.text()
        ));
        return Ok(found);
    }
    if status == 302 || status == 303 {
        let (got, want) = (
            path_of(response.header("location").unwrap_or_default()),
            path_of(case["location"].as_str().unwrap()),
        );
        if got != want {
            found.push(format!("{name}: redirects to {got} instead of {want}"));
        }
    } else {
        let expected = &case["response"];
        if !expected["message"]
            .as_str()
            .is_some_and(|m| m.starts_with("The route "))
        {
            let actual = response.json();
            if actual["message"] != expected["message"] {
                found.push(format!(
                    "{name}: message {} instead of {}",
                    actual["message"], expected["message"]
                ));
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
    for (key, rows) in case["snapshots"].as_object().into_iter().flatten() {
        let actual = snapshot(&world.teams[key.as_str()]).await?;
        let expected = without_php_only(rows);
        if actual != expected {
            found.push(format!(
                "{name}: the cycles of {key} afterwards: {actual} instead of {expected}"
            ));
        }
    }
    Ok(found)
}

#[laravel::test(app = app_named_like_php)]
async fn the_write_routes_answer_and_write_like_php(app: Application) -> laravel::Result<()> {
    let world = world(&app).await?;
    let mut found = Vec::new();
    for case in fixture("cycles-write.json").as_array().unwrap() {
        found.extend(differences(&app, &world, case).await?);
    }
    assert!(found.is_empty(), "{} differences:\n{}", found.len(), found.join("\n"));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// PHP's own tests (CycleListControllerTest, CycleDetailControllerTest, CycleWriteControllerTest)

mod php_cases {
    use app::models::User;
    use app::modules::cycles::models::Cycle;
    use app::modules::issues::models::Issue;
    use app::modules::projects::models::Project;
    use app::modules::teams::models::{IssueLabel, Label};
    use laravel::model::create;
    use laravel::testing::prelude::*;
    use laravel::time::ToSpan;
    use serde_json::{Value, json};

    use crate::support::{WsFixture, two_workspaces};

    async fn cycle(a: &WsFixture, number: u32, from_days: i64, to_days: i64) -> laravel::Result<Cycle> {
        let now = laravel::now().timestamp();
        create!(Cycle::factory() {
            team: &a.team,
            number: number,
            starts_at: now + (from_days * 24).hours(),
            ends_at: now + (to_days * 24).hours(),
        })
        .await
    }

    fn props(response: &laravel::testing::TestResponse) -> Value {
        let page = response.assert_inertia();
        serde_json::to_value(&page.page().props).unwrap()
    }

    async fn cycles_of(app: &Application, user: &User, query: &str) -> Vec<Value> {
        let response = app.get(format!("/cycles?team=AAA{query}")).acting_as(user).await;
        response.assert_ok();
        props(&response)["cycles"].as_array().unwrap().clone()
    }

    #[laravel::test]
    async fn list_all_cycles_by_default(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        cycle(&a, 1, -7, 7).await?;
        cycle(&a, 2, -30, -20).await?;
        let response = app.get("/cycles").acting_as(&a.user).await;
        response.assert_ok();
        assert_eq!(response.assert_inertia().page().component, "cycles/Index");
        assert_eq!(props(&response)["cycles"].as_array().unwrap().len(), 2);
        Ok(())
    }

    #[laravel::test]
    async fn list_filters_by_view(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        cycle(&a, 1, -20, -10).await?;
        cycle(&a, 2, -2, 5).await?;
        cycle(&a, 3, 5, 15).await?;
        let numbers = |rows: &[Value]| {
            rows.iter()
                .map(|row| row["number"].as_u64().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(numbers(&cycles_of(&app, &a.user, "&view=current").await), [2]);
        assert_eq!(numbers(&cycles_of(&app, &a.user, "&view=upcoming").await), [3]);
        assert_eq!(numbers(&cycles_of(&app, &a.user, "&view=completed").await), [1]);
        assert_eq!(
            numbers(&cycles_of(&app, &a.user, "&view=all").await),
            [3, 2, 1],
            "newest first"
        );
        Ok(())
    }

    #[laravel::test]
    async fn list_sorts_by_number_descending(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        cycle(&a, 1, -1, 1).await?;
        cycle(&a, 2, -10, -5).await?;
        let rows = cycles_of(&app, &a.user, "&sort=number_desc").await;
        assert_eq!(
            (rows[0]["number"].as_u64(), rows[1]["number"].as_u64()),
            (Some(2), Some(1))
        );
        Ok(())
    }

    async fn show(app: &Application, user: &User, uri: &str) -> laravel::testing::TestResponse {
        app.get(uri).acting_as(user).header("accept", "application/json").await
    }

    #[laravel::test]
    async fn show_is_a_404_without_a_known_team_or_cycle(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        cycle(&a, 1, -1, 1).await?;
        assert_eq!(show(&app, &a.user, "/cycles/1").await.status().as_u16(), 404);
        assert_eq!(show(&app, &a.user, "/cycles/1?team=NOPE").await.status().as_u16(), 404);
        assert_eq!(show(&app, &a.user, "/cycles/999?team=AAA").await.status().as_u16(), 404);
        assert_eq!(show(&app, &a.user, "/cycles/1?team=AAA").await.status().as_u16(), 200);
        Ok(())
    }

    #[laravel::test]
    async fn show_computes_the_progress_totals(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let cycle = cycle(&a, 1, -2, 5).await?;
        // The fixture's states: 1 Backlog, 3 In Progress, 4 Done.
        for (number, state) in [(10_u64, 4), (11, 3), (12, 1), (13, 1)] {
            Issue::factory()
                .in_team(&a.team, &a.states[state], &a.user)
                .create()
                .number(number)
                .cycle_id(cycle.id)
                .await?;
        }
        let response = app.get("/cycles/1?team=AAA").acting_as(&a.user).await;
        let props = props(&response);
        assert_eq!(
            props["progress"],
            json!({ "total": 4, "completed": 1, "started": 1, "percent": 25, "scope_change_percent": null })
        );
        assert_eq!(props["cycle"]["status"], "current");
        assert!(props["cycle"]["weekdays_left"].is_number());
        Ok(())
    }

    #[laravel::test]
    async fn show_breaks_the_progress_down(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let cycle = cycle(&a, 1, -1, 5).await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let bug = create!(Label::factory() { team: &a.team }).await?;
        for (number, state, priority) in [(10_u64, 4, 1_u8), (11, 1, 2)] {
            let issue = Issue::factory()
                .in_team(&a.team, &a.states[state], &a.user)
                .create()
                .number(number)
                .cycle_id(cycle.id)
                .priority(priority)
                .assignee_user_id(a.user.id)
                .project_id(project.id)
                .await?;
            create!(IssueLabel::factory() { issue_id: issue.id, label_id: bug.id }).await?;
        }
        let props = props(&app.get("/cycles/1?team=AAA").acting_as(&a.user).await);
        assert_eq!(props["assignees"].as_array().unwrap().len(), 1);
        assert_eq!(props["labels_breakdown"].as_array().unwrap().len(), 1);
        assert_eq!(props["labels_breakdown"][0]["total"], 2);
        assert_eq!(props["priority_breakdown"].as_array().unwrap().len(), 2);
        assert_eq!(props["projects_breakdown"].as_array().unwrap().len(), 1);
        Ok(())
    }

    #[laravel::test]
    async fn show_reports_upcoming_and_completed(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        cycle(&a, 1, 5, 15).await?;
        let mut done = cycle(&a, 2, -20, -10).await?;
        let completed_at = laravel::now().timestamp() - 240.hours();
        laravel::model::update!(done {
            completed_at: completed_at
        })
        .await?;
        let status = |uri: &'static str| {
            let (app, user) = (&app, &a.user);
            async move { props(&app.get(uri).acting_as(user).await)["cycle"]["status"].clone() }
        };
        assert_eq!(status("/cycles/1?team=AAA").await, "upcoming");
        assert_eq!(status("/cycles/2?team=AAA").await, "completed");
        Ok(())
    }

    fn body(starts: &str, ends: &str) -> Value {
        json!({ "starts_at": starts, "ends_at": ends })
    }

    #[laravel::test]
    async fn store_numbers_the_cycles_of_a_team_from_1_and_then_after_the_highest(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let numbers = || async {
            Cycle::query()
                .filter(Cycle::team_id.eq(a.team.id))
                .order_by(Cycle::number)
                .pluck(Cycle::number)
                .await
        };
        let response = app
            .post("/cycles?team=AAA")
            .acting_as(&a.user)
            .json(body("2026-05-01", "2026-05-08"))
            .await;
        assert_eq!(response.status().as_u16(), 302);
        assert_eq!(numbers().await?, [1]);
        cycle(&a, 5, -1, 1).await?;
        app.post("/cycles?team=AAA")
            .acting_as(&a.user)
            .json(body("2026-05-01", "2026-05-08"))
            .await;
        assert_eq!(numbers().await?, [1, 5, 6]);
        Ok(())
    }

    #[laravel::test]
    async fn store_is_a_404_without_a_team(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let response = app
            .post("/cycles")
            .acting_as(&a.user)
            .json(body("2026-05-01", "2026-05-08"))
            .await;
        assert_eq!(response.status().as_u16(), 404);
        Ok(())
    }

    #[laravel::test]
    async fn store_rejects_ends_before_starts(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let response = app
            .post("/cycles?team=AAA")
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(body("2026-05-15", "2026-05-01"))
            .await;
        assert_eq!(response.status().as_u16(), 422);
        assert!(response.json()["errors"]["ends_at"].is_array());
        Ok(())
    }

    #[laravel::test]
    async fn update_changes_only_what_the_body_carries(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let cycle = cycle(&a, 1, -1, 1).await?;
        let response = app
            .patch("/cycles/1?team=AAA")
            .acting_as(&a.user)
            .from("/cycles/1?team=AAA")
            .json(json!({ "name": "New" }))
            .await;
        assert_eq!(response.status().as_u16(), 302);
        let stored = Cycle::find_or_fail(cycle.id).await?;
        assert_eq!((stored.name.as_str(), stored.starts_at), ("New", cycle.starts_at));
        Ok(())
    }

    #[laravel::test]
    async fn update_is_a_404_for_an_unknown_number_even_with_an_invalid_body(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let response = app
            .patch("/cycles/999?team=AAA")
            .acting_as(&a.user)
            .json(json!({ "name": "" }))
            .await;
        assert_eq!(response.status().as_u16(), 404);
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Roles, numbering and the users the pages show

mod more {
    use app::models::User;
    use app::modules::cycles::models::Cycle;
    use app::modules::cycles::write::{NewCycleError, NewCycleInput, create_cycle};
    use app::modules::issues::models::Issue;
    use laravel::db;
    use laravel::model::create;
    use laravel::testing::prelude::*;
    use laravel::time::Timestamp;
    use serde_json::json;

    use crate::support::{join, two_workspaces};

    fn input(number: Option<u32>) -> NewCycleInput {
        NewCycleInput {
            name: None,
            number,
            dates: Some((
                "2026-05-01T00:00:00Z".parse::<Timestamp>().unwrap(),
                "2026-05-08T00:00:00Z".parse::<Timestamp>().unwrap(),
            )),
            description: None,
        }
    }

    /// PHP has no policy: an owner, an admin, a member and a guest all create and edit cycles.
    #[laravel::test]
    async fn every_role_writes_cycles_as_in_php(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let mut expected = 0;
        for role in ["owner", "admin", "member", "guest"] {
            let user = if role == "owner" {
                a.user.clone()
            } else {
                let user = create!(User::factory() {}).await?;
                join(&a.workspace, &user, role).await?;
                user
            };
            let stored = app
                .post("/cycles?team=AAA")
                .acting_as(&user)
                .json(json!({ "starts_at": "2026-05-01", "ends_at": "2026-05-08" }))
                .await;
            expected += 1;
            assert_eq!(stored.status().as_u16(), 302, "{role}: store");
            let edited = app
                .patch(format!("/cycles/{expected}?team=AAA"))
                .acting_as(&user)
                .json(json!({ "name": format!("by {role}") }))
                .await;
            assert_eq!(edited.status().as_u16(), 302, "{role}: update");
            assert_eq!(
                Cycle::query()
                    .filter(Cycle::number.eq(expected))
                    .first()
                    .await?
                    .map(|cycle| cycle.name),
                Some(format!("by {role}"))
            );
        }
        // Someone who is in no workspace of this team's gets the answer for a key that names nothing.
        let outsider = support::user_in_workspace().await?;
        let denied = app
            .post("/cycles?team=AAA")
            .acting_as(&outsider)
            .header("accept", "application/json")
            .json(json!({ "starts_at": "2026-05-01", "ends_at": "2026-05-08" }))
            .await;
        assert_eq!(denied.status().as_u16(), 404);
        Ok(())
    }

    use crate::support;

    #[laravel::test]
    async fn an_explicit_number_in_use_is_refused_and_writes_nothing(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws = a.door().await?;
        assert!(create_cycle(&ws, &a.team, input(Some(5))).await?.is_ok());
        assert_eq!(
            create_cycle(&ws, &a.team, input(Some(5))).await?.err(),
            Some(NewCycleError::NumberTaken)
        );
        // 0 is "not given", as PHP's `$number === 0` check.
        assert_eq!(create_cycle(&ws, &a.team, input(Some(0))).await?.unwrap().number, 6);
        assert_eq!(create_cycle(&ws, &a.team, input(None)).await?.unwrap().name, "Sprint 7");
        // The same number in another team is free.
        let ws_b = b.door().await?;
        assert!(create_cycle(&ws_b, &b.team, input(Some(5))).await?.is_ok());
        // And a team of B through A's door is not reachable at all.
        assert!(create_cycle(&ws, &b.team, input(None)).await.is_err());
        let numbers = Cycle::query()
            .filter(Cycle::team_id.eq(a.team.id))
            .order_by(Cycle::number)
            .pluck(Cycle::number)
            .await?;
        assert_eq!(numbers, [5, 6, 7]);
        Ok(())
    }

    /// Sequential creates on one door number consecutively. The race itself (PHP: two creates at once
    /// meet the unique key and one gets a 500) cannot be shown in this harness, whose calls do not
    /// interleave; it is task 3.12's probe against a real server.
    #[laravel::test]
    async fn creates_on_one_door_get_consecutive_numbers(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws = a.door().await?;
        let mut numbers = Vec::new();
        for _ in 0..4 {
            numbers.push(create_cycle(&ws, &a.team, input(None)).await?.unwrap().number);
        }
        assert_eq!(numbers, [1, 2, 3, 4]);
        Ok(())
    }

    /// PHP's insert past the last number is a 500. The answer is a refusal on `team`, not on a
    /// `number` the client never sent.
    #[laravel::test]
    async fn a_team_with_the_last_number_has_none_left(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws = a.door().await?;
        assert!(create_cycle(&ws, &a.team, input(Some(u32::MAX))).await?.is_ok());
        assert_eq!(
            create_cycle(&ws, &a.team, input(None)).await?.err(),
            Some(NewCycleError::NoNumberLeft)
        );
        let response = app
            .post("/cycles?team=AAA")
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(json!({ "starts_at": "2026-05-01", "ends_at": "2026-05-08" }))
            .await;
        assert_eq!(response.status().as_u16(), 422);
        assert_eq!(
            response.json()["errors"],
            json!({ "team": ["No cycle number is left for this team."] })
        );
        Ok(())
    }

    /// An empty `view` or `sort` is not sent (Laravel turns it into null): `all` and `null`.
    #[laravel::test]
    async fn empty_view_and_sort_are_not_echoed(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let response = app.get("/cycles?team=AAA&view=&sort=").acting_as(&a.user).await;
        let page = response.assert_inertia();
        assert_eq!(
            page.page().props["filters"],
            json!({ "team": "AAA", "view": "all", "sort": null })
        );
        Ok(())
    }

    /// D46: a user is shown only while a member of the workspace; the issue still counts. The issues
    /// of every leaver and the unassigned ones are one `user: null` bucket (the rule of the project
    /// pages), not a row of "Unassigned" each.
    #[laravel::test]
    async fn assignees_who_left_join_the_unassigned_bucket(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let now = laravel::now().timestamp();
        let cycle = create!(Cycle::factory() {
            team: &a.team,
            number: 1_u32,
            starts_at: now - laravel::time::ToSpan::hours(24),
            ends_at: now + laravel::time::ToSpan::hours(24),
        })
        .await?;
        let mut leavers = Vec::new();
        for number in [60_u64, 61] {
            let leaver = create!(User::factory() {}).await?;
            join(&a.workspace, &leaver, "member").await?;
            Issue::factory()
                .in_team(&a.team, &a.states[4], &a.user)
                .create()
                .number(number)
                .cycle_id(cycle.id)
                .assignee_user_id(leaver.id)
                .await?;
            leavers.push(leaver);
        }
        Issue::factory()
            .in_team(&a.team, &a.states[1], &a.user)
            .create()
            .number(62)
            .cycle_id(cycle.id)
            .await?;
        for leaver in &leavers {
            db::query!("DELETE FROM workspace_members WHERE user_id = {leaver.id}")
                .statement()
                .await?;
        }

        let response = app.get("/cycles/1?team=AAA").acting_as(&a.user).await;
        response.assert_ok();
        let page = response.assert_inertia();
        let props = &page.page().props;
        assert_eq!(
            props["assignees"],
            json!([{ "user": null, "completed": 2, "total": 3, "percent": 67 }])
        );
        assert!(
            props["issues"]
                .as_array()
                .unwrap()
                .iter()
                .all(|issue| issue["assignee"].is_null())
        );
        let text = serde_json::to_string(props).unwrap();
        assert!(leavers.iter().all(|leaver| !text.contains(&leaver.email)));
        Ok(())
    }

    /// D3: the issues of a cycle may belong to another team of the workspace; each is named by its
    /// own team's key.
    #[laravel::test]
    async fn an_issue_of_another_team_in_the_cycle_is_listed_under_its_own_key(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let other =
            create!(app::modules::teams::models::Team::factory() { workspace: &a.workspace, key: "ZZZ" }).await?;
        let state = create!(app::modules::teams::models::WorkflowState::factory() { team: &other }).await?;
        let now = laravel::now().timestamp();
        let cycle = create!(Cycle::factory() {
            team: &a.team,
            number: 1_u32,
            starts_at: now - laravel::time::ToSpan::hours(24),
            ends_at: now + laravel::time::ToSpan::hours(24),
        })
        .await?;
        Issue::factory()
            .in_team(&other, &state, &a.user)
            .create()
            .number(3)
            .cycle_id(cycle.id)
            .await?;
        let response = app.get("/cycles/1?team=AAA").acting_as(&a.user).await;
        let page = response.assert_inertia();
        assert_eq!(page.page().props["issues"][0]["identifier"], "ZZZ-3");
        Ok(())
    }

    /// Task 4.2: the D46 leaver rule is one rule. One dataset (issues in one project and one cycle:
    /// a member's, the caller's, a leaver's and unassigned ones, some completed) gives the same
    /// groups on the project page, the cycle page and `cycles-get`: the leaver is not named and their
    /// issues join the single unassigned group. The pages order the groups biggest first, the tool by
    /// first appearance (PHP's `groupBy`), so the groups are compared as sets, and each order is
    /// pinned on its own.
    #[laravel::test]
    async fn the_leaver_rule_groups_alike_on_the_project_page_the_cycle_page_and_cycles_get(
        app: Application,
    ) -> laravel::Result<()> {
        use app::modules::projects::models::Project;

        use crate::support::mcp::{call_tool, payload};

        let (a, _b) = two_workspaces(&app).await?;
        let member = create!(User::factory() { name: "Mia Member" }).await?;
        join(&a.workspace, &member, "member").await?;
        let leaver = create!(User::factory() { name: "Leo Leaver" }).await?;
        join(&a.workspace, &leaver, "member").await?;
        let project = create!(Project::factory() { workspace: &a.workspace, slug: "leavers" }).await?;
        let now = laravel::now().timestamp();
        let cycle = create!(Cycle::factory() {
            team: &a.team,
            number: 7_u32,
            starts_at: now - laravel::time::ToSpan::hours(24),
            ends_at: now + laravel::time::ToSpan::hours(24),
        })
        .await?;
        let (todo, done) = (&a.states[2], &a.states[4]);
        // In list order (sort_order, number): who, completed.
        let rows: [(Option<u64>, bool); 9] = [
            (Some(member.id), false),
            (None, true),
            (Some(leaver.id), true),
            (Some(a.user.id), false),
            (Some(member.id), true),
            (Some(a.user.id), true),
            (Some(leaver.id), false),
            (Some(a.user.id), false),
            (None, false),
        ];
        for (n, (assignee, completed)) in rows.into_iter().enumerate() {
            let state = if completed { done } else { todo };
            let issue = Issue::factory()
                .in_team(&a.team, state, &a.user)
                .create()
                .number(100 + n as u64)
                .sort_order(n as u64)
                .cycle_id(cycle.id)
                .project_id(project.id);
            match assignee {
                Some(id) => issue.assignee_user_id(id).await?,
                None => issue.await?,
            };
        }
        db::query!("DELETE FROM workspace_members WHERE workspace_id = {a.workspace.id} AND user_id = {leaver.id}")
            .statement()
            .await?;

        let groups_of = |list: &serde_json::Value, name: &dyn Fn(&serde_json::Value) -> String| {
            list.as_array()
                .unwrap()
                .iter()
                .map(|group| {
                    (
                        name(group),
                        group["total"].as_u64().unwrap(),
                        group["completed"].as_u64().unwrap(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let user_name = |group: &serde_json::Value| group["user"]["name"].as_str().unwrap_or("Unassigned").to_owned();
        let project_page = app.get("/projects/leavers").acting_as(&a.user).await;
        let project_groups = groups_of(&project_page.assert_inertia().page().props["assignees"], &user_name);
        let cycle_page = app.get("/cycles/7?team=AAA").acting_as(&a.user).await;
        let cycle_groups = groups_of(&cycle_page.assert_inertia().page().props["assignees"], &user_name);
        let tool = payload(&call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 7 })).await);
        let tool_groups = groups_of(&tool["assignees"], &|group| group["name"].as_str().unwrap().to_owned());

        let me = a.user.name.clone();
        assert_eq!(
            tool_groups,
            [
                ("Mia Member".to_owned(), 2, 1),
                ("Unassigned".to_owned(), 4, 2),
                (me.clone(), 3, 1),
            ],
            "cycles-get: first appearance"
        );
        let biggest_first = [
            ("Unassigned".to_owned(), 4, 2),
            (me, 3, 1),
            ("Mia Member".to_owned(), 2, 1),
        ];
        assert_eq!(project_groups, biggest_first, "the project page");
        assert_eq!(cycle_groups, biggest_first, "the cycle page");
        let sorted = |mut groups: Vec<(String, u64, u64)>| {
            groups.sort();
            groups
        };
        assert_eq!(sorted(tool_groups), sorted(project_groups), "one rule");
        Ok(())
    }

    /// Task 4.2 (security review M3): the cycle page's label breakdown, pinned on a page whose
    /// issues carry several labels each, before its tally moved from a linear search to a map: the
    /// groups, their counts and their order (biggest first, ties in order of first appearance) stay.
    #[laravel::test]
    async fn the_label_breakdown_of_a_cycle_with_many_labels_per_issue(app: Application) -> laravel::Result<()> {
        use app::modules::teams::models::{IssueLabel, Label};

        // The page lists the last changed first: all of them in the same second.
        app.travel_to("2026-12-16T10:00:00Z".parse::<Timestamp>().unwrap());
        let (a, _b) = two_workspaces(&app).await?;
        let ws = a.door().await?;
        let now = laravel::now().timestamp();
        let cycle = create!(Cycle::factory() {
            team: &a.team,
            number: 9_u32,
            starts_at: now - laravel::time::ToSpan::hours(24),
            ends_at: now + laravel::time::ToSpan::hours(24),
        })
        .await?;
        let mut labels = Vec::new();
        for name in ["l0", "l1", "l2", "l3", "l4", "l5"] {
            labels.push(create!(Label::factory() { team: &a.team, name: name }).await?);
        }
        let (todo, done) = (&a.states[2], &a.states[4]);
        // (labels by index, completed), in the list's order.
        let rows: [(&[usize], bool); 5] = [
            (&[0, 1, 2], true),
            (&[1, 2, 3], false),
            (&[2, 5], true),
            (&[5, 0, 4], false),
            (&[4, 5, 1, 2], true),
        ];
        for (n, (on, completed)) in rows.into_iter().enumerate() {
            let issue = Issue::factory()
                .in_team(&a.team, if completed { done } else { todo }, &a.user)
                .create()
                .number(200 + n as u64)
                .sort_order(n as u64)
                .cycle_id(cycle.id)
                .await?;
            let ids: Vec<u64> = on.iter().map(|index| labels[*index].id).collect();
            ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                .attach(&ids)
                .await?;
        }
        let page = app.get("/cycles/9?team=AAA").acting_as(&a.user).await;
        let breakdown: Vec<(String, u64, u64, u64)> = page.assert_inertia().page().props["labels_breakdown"]
            .as_array()
            .unwrap()
            .iter()
            .map(|group| {
                (
                    group["label"]["name"].as_str().unwrap().to_owned(),
                    group["total"].as_u64().unwrap(),
                    group["completed"].as_u64().unwrap(),
                    group["percent"].as_u64().unwrap(),
                )
            })
            .collect();
        let expected: Vec<(String, u64, u64, u64)> = [
            ("l2", 4, 3, 75),
            ("l1", 3, 2, 67),
            ("l5", 3, 2, 67),
            ("l0", 2, 1, 50),
            ("l4", 2, 1, 50),
            ("l3", 1, 0, 0),
        ]
        .into_iter()
        .map(|(name, total, completed, percent)| (name.to_owned(), total, completed, percent))
        .collect();
        assert_eq!(breakdown, expected);
        Ok(())
    }
}
