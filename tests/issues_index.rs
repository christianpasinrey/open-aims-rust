//! `GET /issues`: PHP's `IssueListController::index` plus the shared props of `HandleInertiaRequests`.

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::favourites::models::UserFavourite;
use app::modules::issues::models::Issue;
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Map, Value};
use support::join;
use support::php_dump::php_dump_dataset;

/// The Inertia `name` prop is the app name; the PHP fixtures were captured with `APP_NAME=Dermolinear`.
fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

#[laravel::test(app = app_named_like_php)]
async fn issues_index_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let expected = fixture("inertia-issues-index.json");

    let response = app.get("/issues").acting_as(&a.user).await;

    response.assert_ok();
    let actual = normalize(&page_document(&response));
    assert_eq!(
        actual, expected,
        "GET /issues differs from tests/fixtures/php/inertia-issues-index.json"
    );
    assert_eq!(
        serde_json::to_string_pretty(&actual).unwrap(),
        serde_json::to_string_pretty(&expected).unwrap(),
        "same values, but the keys are not in PHP's order"
    );

    Ok(())
}

#[laravel::test]
async fn shared_props_have_the_php_shape(app: Application) -> laravel::Result<()> {
    let (a, b) = php_dump_dataset(&app).await?;
    let now: Timestamp = laravel::now().timestamp();
    let design = create!(Team::factory() {
        workspace: &a.workspace,
        name: "Design",
        key: "DES",
        icon: "pen",
        color: "#ec4899",
    })
    .await?;
    for (number, starts, ends, completed) in [
        (7_u32, now - 48.hours(), now + 24.hours(), false),
        (8_u32, now + 72.hours(), now + 400.hours(), false),
        (9_u32, now + 24.hours(), now + 72.hours(), true),
    ] {
        create!(Cycle::factory() {
            team: &design,
            number: number,
            starts_at: starts,
            ends_at: ends,
            completed_at: completed.then_some(now),
        })
        .await?;
    }
    let favourite = create!(UserFavourite::factory() {
        workspace: &a.workspace,
        user: &a.user,
        kind: "issue",
        target_type: "App\\Modules\\Issues\\Models\\Issue",
        target_id: a.issues[0].id,
        label: "ENG-1",
        icon: Option::<String>::None,
        color: "#facc15",
        href: "/issues/ENG-1",
        sort_order: 2_u32,
    })
    .await?;
    let inbox = create!(UserFavourite::factory() {
        workspace: &a.workspace,
        user: &a.user,
        sort_order: 1_u32,
    })
    .await?;
    create!(UserFavourite::factory() { workspace: &b.workspace, user: &b.user }).await?;
    let mut beta = b.workspace.clone();
    update!(beta {
        settings: json!({ "color": "#ff0000" })
    })
    .await?;
    join(&b.workspace, &a.user, "member").await?;

    let page = app
        .get("/issues")
        .acting_as(&a.user)
        .cookie("sidebar_state", "false")
        .await
        .assert_inertia();

    page.equals("sidebarOpen", false)
        .scope("auth", |auth| auth.equals("user.id", a.user.id).equals("user.email", "ada@example.test"))
        .equals(
            "workspace",
            json!({
                "id": a.workspace.id,
                "name": "Alpha Lab",
                "slug": "alpha-lab",
                "color": "#6366f1",
                "logo_url": null,
                "teams": [
                    {
                        "id": design.id, "name": "Design", "key": "DES", "icon": "pen", "color": "#ec4899",
                        "current_cycle_number": 7, "upcoming_cycle_number": 8,
                    },
                    {
                        "id": a.team.id, "name": "Engineering", "key": "ENG", "icon": null, "color": "#6366f1",
                        "current_cycle_number": 1, "upcoming_cycle_number": null,
                    },
                ],
                "favourites": [
                    {
                        "id": inbox.id, "kind": "page", "label": "Inbox", "icon": "inbox", "color": null,
                        "href": "/inbox", "target_id": null, "target_type": null,
                    },
                    {
                        "id": favourite.id, "kind": "issue", "label": "ENG-1", "icon": null, "color": "#facc15",
                        "href": "/issues/ENG-1", "target_id": a.issues[0].id,
                        "target_type": "App\\Modules\\Issues\\Models\\Issue",
                    },
                ],
            }),
        )
        .equals(
            "user_workspaces",
            json!([
                { "id": a.workspace.id, "name": "Alpha Lab", "slug": "alpha-lab", "color": "#6366f1", "logo_url": null, "role": "owner" },
                { "id": b.workspace.id, "name": "Beta Works", "slug": "beta-works", "color": "#ff0000", "logo_url": null, "role": "member" },
            ]),
        )
        .has("name");

    // PHP shares `workspace` and `user_workspaces` as closures: a partial reload leaves them out...
    page.reload_only(&["issues"])
        .await
        .has("issues")
        .missing("workspace")
        .missing("user_workspaces");

    app.get("/issues")
        .acting_as(&a.user)
        .cookie("sidebar_state", "true")
        .await
        .assert_inertia()
        .equals("sidebarOpen", true);
    app.get("/issues")
        .acting_as(&a.user)
        .await
        .assert_inertia()
        .equals("sidebarOpen", true);

    Ok(())
}

/// PHP binds `now()` as `Y-m-d H:i:s`: a cycle ending at 12:00:00 is still current at 12:00:00.5.
#[laravel::test]
async fn cycle_bounds_compare_in_whole_seconds_like_php(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let noon: Timestamp = "2026-01-20T12:00:00Z".parse().unwrap();
    let ops = create!(Team::factory() { workspace: &a.workspace, name: "Ops", key: "OPZ" }).await?;
    create!(Cycle::factory() {
        team: &ops,
        number: 4_u32,
        starts_at: noon - 24.hours(),
        ends_at: noon,
    })
    .await?;
    create!(Cycle::factory() {
        team: &ops,
        number: 5_u32,
        starts_at: noon,
        ends_at: noon + 24.hours(),
    })
    .await?;

    app.travel_to(noon - 500.milliseconds());
    app.get("/issues")
        .acting_as(&a.user)
        .await
        .assert_inertia()
        .equals("workspace.teams.1.key", "OPZ")
        .equals("workspace.teams.1.current_cycle_number", 4)
        .equals("workspace.teams.1.upcoming_cycle_number", 5);
    // At 12:00:00.5 PHP compares with 12:00:00: cycle 4 still ends "now", and it starts first...
    app.travel_to(noon + 500.milliseconds());
    app.get("/issues")
        .acting_as(&a.user)
        .await
        .assert_inertia()
        .equals("workspace.teams.1.current_cycle_number", 4)
        .equals("workspace.teams.1.upcoming_cycle_number", Value::Null);

    Ok(())
}

#[laravel::test]
async fn issues_index_honours_each_filter(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let other = User::factory().create().await?;
    join(&a.workspace, &other, "member").await?;
    let zeta = create!(Team::factory() { workspace: &a.workspace, name: "Zeta", key: "ZET" }).await?;
    let zeta_state = create!(WorkflowState::factory() { team: &zeta, name: "Backlog", kind: "backlog" }).await?;
    Issue::factory()
        .in_team(&zeta, &zeta_state, &a.user)
        .create()
        .number(1_u64)
        .title("Zeta issue")
        .await?;
    app.travel(1.minutes());
    Issue::factory()
        .in_team(&a.team, a.state("Done"), &a.user)
        .create()
        .number(4_u64)
        .title("Ship release")
        .priority(2_u8)
        .assignee_user_id(other.id)
        .await?;
    Issue::factory()
        .in_team(&a.team, a.state("Todo"), &a.user)
        .create()
        .number(5_u64)
        .title("Archived one")
        .archived_at(laravel::now())
        .await?;
    let frontend = create!(Label::factory() { team: &a.team, name: "frontend" }).await?;
    for issue in [&a.issues[0], &a.issues[1]] {
        create!(IssueLabel::factory() { issue_id: issue.id, label_id: frontend.id }).await?;
    }

    let ci = "Set up CI pipeline";
    let guide = "Write onboarding guide";
    let login = "Fix login redirect";
    let ship = "Ship release";
    let (backend, project) = (a.label.id, a.project.id);
    let cases: Vec<(String, Vec<&str>, Value)> = vec![
        ("".into(), vec![ci, ship, guide, login], json!({})),
        // team
        ("team=zet".into(), vec!["Zeta issue"], json!({ "team": "ZET" })),
        ("team=".into(), vec![ci, ship, guide, login], json!({ "team": "ENG" })),
        // assignee
        ("assignee=ME".into(), vec![ci], json!({ "assignee": "me" })),
        (
            "assignee=unassigned".into(),
            vec![guide, login],
            json!({ "assignee": "unassigned" }),
        ),
        (
            format!("assignee={}", other.id),
            vec![ship],
            json!({ "assignee": other.id.to_string() }),
        ),
        (
            "assignee=Bob".into(),
            vec![ci, ship, guide, login],
            json!({ "assignee": "bob" }),
        ),
        // state
        ("state=Completed".into(), vec![ship], json!({ "state": "completed" })),
        ("state=started".into(), vec![ci], json!({ "state": "started" })),
        // priority
        ("priority=3".into(), vec![guide], json!({ "priority": 3 })),
        ("priority=0".into(), vec![login], json!({ "priority": 0 })),
        ("priority=2.0".into(), vec![ship], json!({ "priority": 2 })),
        (
            "priority=7".into(),
            vec![ci, ship, guide, login],
            json!({ "priority": null }),
        ),
        (
            "priority=high".into(),
            vec![ci, ship, guide, login],
            json!({ "priority": null }),
        ),
        // project
        (format!("project={project}"), vec![ci], json!({ "project": project })),
        ("project=-1".into(), vec![], json!({ "project": -1 })),
        (
            "project=platform".into(),
            vec![ci, ship, guide, login],
            json!({ "project": null }),
        ),
        // labels (AND)
        (format!("labels={backend}"), vec![ci], json!({ "labels": [backend] })),
        (
            format!("labels={}", frontend.id),
            vec![ci, guide],
            json!({ "labels": [frontend.id] }),
        ),
        (
            format!("labels={backend},{},x,,{backend}", frontend.id),
            vec![ci],
            json!({ "labels": [backend, frontend.id] }),
        ),
        ("labels=x".into(), vec![ci, ship, guide, login], json!({ "labels": [] })),
        // group
        (
            "group=assignee".into(),
            vec![ci, ship, guide, login],
            json!({ "group": "assignee" }),
        ),
        (
            "group=label".into(),
            vec![ci, ship, guide, login],
            json!({ "group": "status" }),
        ),
        // sort
        (
            "sort=updated".into(),
            vec![ship, login, guide, ci],
            json!({ "sort": "updated" }),
        ),
        (
            "sort=priority".into(),
            vec![ci, ship, guide, login],
            json!({ "sort": "priority" }),
        ),
        (
            "sort=title".into(),
            vec![ci, ship, guide, login],
            json!({ "sort": "priority" }),
        ),
        // PHP's `TrimStrings` trims every query value before the controller reads it...
        ("team=%20zet%09".into(), vec!["Zeta issue"], json!({ "team": "ZET" })),
        (
            "team=%20".into(),
            vec![ci, ship, guide, login],
            json!({ "team": "ENG" }),
        ),
        ("assignee=%20me%0A".into(), vec![ci], json!({ "assignee": "me" })),
        ("state=%0Dstarted%20".into(), vec![ci], json!({ "state": "started" })),
        (
            "group=%20priority".into(),
            vec![ci, ship, guide, login],
            json!({ "group": "priority" }),
        ),
        (
            "sort=updated%20".into(),
            vec![ship, login, guide, ci],
            json!({ "sort": "updated" }),
        ),
        // ...and the controller's own `trim()` of each label piece strips only " \t\n\r\0\x0B", not NBSP.
        (
            format!("labels={}%2C%20%0B{backend}%09", frontend.id),
            vec![ci],
            json!({ "labels": [frontend.id, backend] }),
        ),
        (
            format!("labels={}%2C%C2%A0{backend}", frontend.id),
            vec![ci, guide],
            json!({ "labels": [frontend.id] }),
        ),
        // A repeated key: PHP keeps the last value...
        (
            "team=zet&team=eng".into(),
            vec![ci, ship, guide, login],
            json!({ "team": "ENG" }),
        ),
        ("priority=3&priority=0".into(), vec![login], json!({ "priority": 0 })),
    ];
    for (query, titles, filters) in &cases {
        check(&app, &a.user, query, titles, filters).await;
    }

    // `updated` and `created` differ once an old issue is touched...
    app.travel(1.minutes());
    let mut ci_issue = a.issues[0].clone();
    update!(ci_issue { description: "touched" }).await?;
    check(
        &app,
        &a.user,
        "sort=updated",
        &[ci, ship, login, guide],
        &json!({ "sort": "updated" }),
    )
    .await;
    check(
        &app,
        &a.user,
        "sort=created",
        &[ship, login, guide, ci],
        &json!({ "sort": "created" }),
    )
    .await;

    // An unknown team key renders PHP's empty page, echoing the key...
    app.get("/issues?team=nope&priority=1")
        .acting_as(&a.user)
        .await
        .assert_inertia()
        .equals("team", Value::Null)
        .equals("issues", json!([]))
        .equals("states", json!([]))
        .equals("labels", json!([]))
        .equals("projects", json!([]))
        .equals("filters", filters_with(&json!({ "team": "NOPE", "priority": 1 })));

    Ok(())
}

#[laravel::test]
async fn issues_index_requires_membership(app: Application) -> laravel::Result<()> {
    let (a, b) = php_dump_dataset(&app).await?;

    app.get("/issues").await.assert_redirect_to("/login");
    app.get("/issues")
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": b.workspace.id }))
        .await
        .assert_status(403)
        .assert_dont_see("Beta Works")
        .assert_dont_see("beta-works")
        .assert_dont_see("Operations");
    let loner = User::factory().create().await?;
    app.get("/issues")
        .acting_as(&loner)
        .await
        .assert_redirect_to("/onboarding");

    Ok(())
}

/// PHP `IssueListControllerTest`: "redirects to onboarding when no workspace context exists".
#[laravel::test]
async fn redirects_to_onboarding_when_no_workspace_context_exists(app: Application) -> laravel::Result<()> {
    let orphan = User::factory().create().await?;

    app.get("/issues")
        .acting_as(&orphan)
        .await
        .assert_status(302)
        .assert_redirect_to("/onboarding");

    Ok(())
}

#[laravel::test]
async fn login_redirect_chain_lands_on_the_issues_page(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;

    let login = app
        .post("/login")
        .form([("email", "ada@example.test"), ("password", "password")])
        .await;
    login.assert_redirect_to("/dashboard");
    let dashboard = app.get("/dashboard").with_cookies_from(&login).await;
    dashboard.assert_redirect_to("/issues");
    app.get("/issues")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_inertia()
        .component("issues/Index")
        .equals("auth.user.id", a.user.id)
        .has_count("issues", 3);

    Ok(())
}

async fn check(app: &Application, user: &User, query: &str, titles: &[&str], filters: &Value) {
    let response = app.get(format!("/issues?{query}")).acting_as(user).await;
    response.assert_ok();
    let page = response.assert_inertia();
    let props = &page.page().props;
    let actual = props["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|issue| issue["title"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(actual, titles, "issues for ?{query}");
    assert_eq!(props["filters"], filters_with(filters), "filters for ?{query}");
}

/// PHP's `filters` prop for the default team (`ENG`) with `overrides` applied.
fn filters_with(overrides: &Value) -> Value {
    let mut filters = json!({
        "team": "ENG", "assignee": null, "state": null, "priority": null,
        "project": null, "labels": [], "group": "status", "sort": "priority",
    });
    for (key, value) in overrides.as_object().unwrap() {
        filters[key] = value.clone();
    }
    filters
}

/// `{component, props, url}` as the dump stores it. The framework adds a `head` prop (the page's
/// `<head>` tags, which PHP renders in Blade): it is not part of PHP's contract and the page ignores it.
fn page_document(response: &TestResponse) -> Value {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    json!({ "component": page.component, "props": props, "url": page.url })
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

/// `normalize_document` of `tools/reference/dump-contract.php`: integer `id`/`*_id` values become
/// `<id:{kind}:{n}>` (see `tools/reference/README.md`). Nothing else in an Inertia page is normalised.
fn normalize(document: &Value) -> Value {
    let mut ids = HashMap::new();
    walk(document, None, "root", &mut ids)
}

fn walk(value: &Value, key: Option<&str>, parent_name: &str, ids: &mut HashMap<String, Vec<i64>>) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    let name = if v.is_object() || v.is_array() {
                        k.as_str()
                    } else {
                        parent_name
                    };
                    (k.clone(), walk(v, Some(k), name, ids))
                })
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|v| walk(v, None, parent_name, ids)).collect()),
        Value::Number(number) if number.is_i64() || number.is_u64() => match key {
            Some(key) if key == "id" || key.ends_with("_id") => {
                let kind = singular(if key == "id" {
                    parent_name
                } else {
                    &key[..key.len() - 3]
                });
                let raw = number.as_i64().unwrap();
                let seen = ids.entry(kind.clone()).or_default();
                let ordinal = match seen.iter().position(|id| *id == raw) {
                    Some(index) => index + 1,
                    None => {
                        seen.push(raw);
                        seen.len()
                    }
                };
                Value::String(format!("<id:{kind}:{ordinal}>"))
            }
            _ => value.clone(),
        },
        _ => value.clone(),
    }
}

fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies") {
        format!("{stem}y")
    } else if word.ends_with('s') && !word.ends_with("ss") {
        word[..word.len() - 1].to_owned()
    } else {
        word.to_owned()
    }
}
