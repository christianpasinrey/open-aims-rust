//! Team labels: PHP's `LabelWriteController` and `LabelPreviewController`.
//!
//! `labels-calls.json` and `inertia-team-labels.json` are PHP's answers, replayed here on the same
//! state. `handwritten/label-preview.json` is NOT from PHP (its endpoint is a `500` there): see the
//! file for what it pins. Two recorded PHP answers are overridden on purpose, see
//! `RENAMED_ONTO_A_TAKEN_NAME`.

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::teams::models::{IssueLabel, Label, Team};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Map, Value, json};
use support::join;
use support::php_dump::{DumpWorkspace, php_dump_dataset};

/// The Inertia `name` prop is the app name; the PHP fixtures were captured with `APP_NAME=Dermolinear`.
fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

/// The state `dump-contract.php` section 11 builds before its label requests: the dump's dataset
/// plus a fourth issue of ENG carrying `backend` (the dump's `issues-create` call made it), the
/// labels `frontend` and `Bug` (on all four issues), and the third issue soft-deleted.
struct Labelled {
    a: DumpWorkspace,
    b: DumpWorkspace,
    frontend: Label,
    bug: Label,
    fourth: Issue,
}

async fn labelled(app: &Application) -> laravel::Result<Labelled> {
    let (a, b) = php_dump_dataset(app).await?;
    let ws = a.door().await?;
    let fourth = Issue::factory()
        .in_team(&a.team, a.state("Todo"), &a.user)
        .create()
        .number(4)
        .title("Created through MCP")
        .await?;
    let frontend = ws
        .create(NewLabel {
            team_id: a.team.id,
            name: "frontend".into(),
            color: "#3b82f6".into(),
            description: Some("UI work".into()),
        })
        .await?;
    let bug = ws
        .create(NewLabel {
            team_id: a.team.id,
            name: "Bug".into(),
            color: "#ef4444".into(),
            description: None,
        })
        .await?;
    create!(IssueLabel::factory() { issue_id: fourth.id, label_id: a.label.id }).await?;
    let all = [a.issues[0].id, a.issues[1].id, a.issues[2].id, fourth.id];
    ws.pivot(IssueLabel::label_id, bug.id, IssueLabel::issue_id)
        .attach(&all)
        .await?;
    ws.trash(&a.issues[2]).await?;

    Ok(Labelled {
        a,
        b,
        frontend,
        bug,
        fourth,
    })
}

#[derive(laravel::model::Fill)]
#[fills(Label)]
struct NewLabel {
    team_id: u64,
    name: String,
    color: String,
    description: Option<String>,
}

#[laravel::test(app = app_named_like_php)]
async fn the_labels_page_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let expected = fixture("inertia-team-labels.json");

    let response = app.get("/teams/ENG/labels").acting_as(&state.a.user).await;

    response.assert_ok();
    let mut actual = normalize(&page_document(&response));
    // The dump switched two-factor on and off for this user before this capture, which touched the
    // row's `updated_at`; nothing of the labels page depends on it.
    actual["props"]["auth"]["user"]["updated_at"] = expected["props"]["auth"]["user"]["updated_at"].clone();
    assert_eq!(actual, expected, "GET /teams/ENG/labels differs from the PHP fixture");
    assert_eq!(
        serde_json::to_string_pretty(&actual).unwrap(),
        serde_json::to_string_pretty(&expected).unwrap(),
        "same values, but the keys are not in PHP's order"
    );

    Ok(())
}

/// PHP answers these two recorded requests with a `500` (the unique index fails; no validation).
/// The port answers a validation error on `name` instead (deliberate deviation, `framework-notes.md`).
const RENAMED_ONTO_A_TAKEN_NAME: [&str; 2] = [
    "update_to_a_taken_name_is_a_server_error",
    "update_to_a_name_differing_in_case_only_is_a_server_error",
];

/// Every request of `labels-calls.json`, in PHP's order on one state: status, redirect target and
/// body. The three cases PHP cannot answer the way the port does are checked by their own tests.
#[laravel::test(app = app_named_like_php)]
async fn the_label_requests_answer_like_php(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let php_ids: HashMap<&str, u64> =
        HashMap::from([("2", state.b.label.id), ("3", state.frontend.id), ("4", state.bug.id)]);
    let calls = fixture("labels-calls.json");

    for case in calls.as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        if matches!(case["mode"].as_str().unwrap(), "db") || name == "preview_is_a_server_error_in_php" {
            continue;
        }
        let request = &case["request"];
        let uri = request["uri"]
            .as_str()
            .unwrap()
            .split('/')
            .map(|part| php_ids.get(part).map_or(part.to_owned(), u64::to_string))
            .collect::<Vec<_>>()
            .join("/");
        let referer = (!name.ends_with("without_referer")).then_some("/teams/ENG/labels");
        let response = send_from(
            &app,
            &state.a.user,
            referer,
            case["mode"].as_str().unwrap(),
            request["method"].as_str().unwrap(),
            &uri,
            &request["body"],
        )
        .await;

        let taken = RENAMED_ONTO_A_TAKEN_NAME.contains(&name);
        let wanted_status = if taken { 422 } else { case["status"].as_i64().unwrap() };
        assert_eq!(i64::from(response.status().as_u16()), wanted_status, "{name}: status");
        let location = response.header("location").map(path_of);
        let expected = case["location"].as_str().map(path_of);
        assert_eq!(location, expected, "{name}: redirect target");
        if case["errors"].is_object() {
            assert_eq!(
                response
                    .session("errors")
                    .map_or(Value::Null, |bags| bags["default"].clone()),
                case["errors"],
                "{name}: flashed validation errors"
            );
        }
        if name == "update_non_numeric_id" {
            continue; // the framework words its route 404 differently
        }
        let actual = if case["body"].is_object() {
            normalize_as(
                &serde_json::from_str::<Value>(&response.text()).expect("a JSON body"),
                "label",
            )
        } else {
            Value::String(response.text())
        };
        let wanted = if taken {
            json!({
                "message": "The name has already been taken.",
                "errors": { "name": ["The name has already been taken."] },
            })
        } else {
            case["body"].clone()
        };
        assert_eq!(actual, wanted, "{name}: body");
    }

    Ok(())
}

/// PHP answers `500` (it counts from the table `issue_label`); the port answers what the endpoint
/// was meant to. `handwritten/label-preview.json` is written by hand, not dumped from PHP.
#[laravel::test(app = app_named_like_php)]
async fn the_preview_answers_the_handwritten_contract(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let doc = handwritten("label-preview.json");
    let ids: HashMap<&str, &Label> = HashMap::from([("Bug", &state.bug), ("frontend", &state.frontend)]);

    for case in doc["cases"].as_array().unwrap() {
        let label = ids[case["label"].as_str().unwrap()];
        let response = app
            .get(format!("/labels/{}/preview", label.id))
            .acting_as(&state.a.user)
            .await;
        response.assert_ok();
        let body: Value = serde_json::from_str(&response.text()).unwrap();
        assert_eq!(normalize_as(&body, "label"), case["response"], "{}", case["name"]);
        assert_eq!(
            serde_json::to_string(&normalize_as(&body, "label")).unwrap(),
            serde_json::to_string(&case["response"]).unwrap(),
            "{}: key order",
            case["name"]
        );
    }

    Ok(())
}

#[laravel::test]
async fn the_preview_counts_live_issues_of_the_workspace(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let ws = state.a.door().await?;

    // Bug is on four issues, one of them trashed.
    let response = app
        .get(format!("/labels/{}/preview", state.bug.id))
        .acting_as(&state.a.user)
        .await;
    response.assert_ok().assert_json_path("issues.total", 3);

    ws.trash(&state.fourth).await?;
    let response = app
        .get(format!("/labels/{}/preview", state.bug.id))
        .acting_as(&state.a.user)
        .await;
    response.assert_json_path("issues.total", 2);

    let response = app
        .get(format!("/labels/{}/preview", state.frontend.id))
        .acting_as(&state.a.user)
        .await;
    response.assert_json_path("issues.total", 0);

    Ok(())
}

/// PHP resolves the team or label first: a body that would fail validation changes nothing about a
/// `404`.
#[laravel::test]
async fn a_missing_team_or_label_is_a_404_before_the_body_is_validated(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let nothing = 9_999_999;
    let invalid = json!({ "name": "", "color": null });

    for (method, uri) in [
        ("POST", "/teams/ZZZ/labels".to_owned()),
        ("POST", "/teams/OPS/labels".to_owned()),
        ("PATCH", format!("/labels/{nothing}")),
        ("PATCH", format!("/labels/{}", state.b.label.id)),
    ] {
        for mode in ["json", "inertia"] {
            send(&app, &state.a.user, mode, method, &uri, &invalid)
                .await
                .assert_status(404);
        }
    }

    Ok(())
}

/// A rename onto a name the team already has is a validation error on `name` (PHP: a 500 from the
/// unique index), and nothing changes.
#[laravel::test]
async fn renaming_onto_a_taken_name_is_a_validation_error(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let ws = state.a.door().await?;
    let design = create!(Team::factory() { workspace: &state.a.workspace, key: "DSG", name: "Design" }).await?;
    let elsewhere = ws
        .create(NewLabel {
            team_id: design.id,
            name: "Taken".into(),
            color: "#000000".into(),
            description: None,
        })
        .await?;
    let uri = format!("/labels/{}", state.frontend.id);
    let message = "The name has already been taken.";

    for taken in ["backend", "BACKEND", "bug"] {
        let response = send(&app, &state.a.user, "json", "PATCH", &uri, &json!({ "name": taken })).await;
        response
            .assert_status(422)
            .assert_json_path("errors.name", json!([message]));
        let page = send(&app, &state.a.user, "inertia", "PATCH", &uri, &json!({ "name": taken })).await;
        page.assert_redirect_back_with_errors(&["name"]);
    }
    let unchanged = ws
        .query::<Label>()
        .filter(Label::id.eq(state.frontend.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(unchanged.name, "frontend");

    // Its own name (any case), another team's name and a free name are fine.
    for allowed in ["FRONTEND", "Taken", "fresh"] {
        send(&app, &state.a.user, "json", "PATCH", &uri, &json!({ "name": allowed }))
            .await
            .assert_redirect();
        let now = ws
            .query::<Label>()
            .filter(Label::id.eq(state.frontend.id))
            .first()
            .await?
            .unwrap();
        assert_eq!(now.name, allowed);
    }
    // The other team's label is untouched by all of it.
    let other = ws
        .query::<Label>()
        .filter(Label::id.eq(elsewhere.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(other.name, "Taken");

    Ok(())
}

#[laravel::test]
async fn duplicate_names_follow_the_unique_index(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let ws = state.a.door().await?;
    let design = create!(Team::factory() { workspace: &state.a.workspace, key: "DSG", name: "Design" }).await?;

    let first = send(
        &app,
        &state.a.user,
        "json",
        "POST",
        "/teams/ENG/labels",
        &json!({ "name": "Spike" }),
    )
    .await;
    first.assert_status(201);
    let id = first.json()["id"].as_u64().unwrap();
    for name in ["Spike", "SPIKE", "spike"] {
        let again = send(
            &app,
            &state.a.user,
            "json",
            "POST",
            "/teams/ENG/labels",
            &json!({ "name": name, "color": "#000000" }),
        )
        .await;
        again.assert_status(201).assert_json_path("id", id);
        again.assert_json_path("color", "#64748b");
    }
    let spikes = ws.query::<Label>().filter(Label::name.eq("spike")).get().await?;
    assert_eq!(spikes.len(), 1);

    // The same name in another team is another label.
    let elsewhere = send(
        &app,
        &state.a.user,
        "json",
        "POST",
        "/teams/DSG/labels",
        &json!({ "name": "Spike" }),
    )
    .await;
    elsewhere.assert_status(201);
    assert_ne!(elsewhere.json()["id"].as_u64().unwrap(), id);
    assert_eq!(elsewhere.json()["team_id"].as_u64().unwrap(), design.id);

    // Renaming onto a taken name is a validation error (see renaming_onto_a_taken_name_is_a_validation_error).
    let taken = send(
        &app,
        &state.a.user,
        "json",
        "PATCH",
        &format!("/labels/{}", state.frontend.id),
        &json!({ "name": "BACKEND" }),
    )
    .await;
    taken.assert_status(422);
    let unchanged = ws
        .query::<Label>()
        .filter(Label::id.eq(state.frontend.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(unchanged.name, "frontend");

    Ok(())
}

#[laravel::test]
async fn deleting_a_label_removes_its_issue_labels_and_nothing_else(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let ws = state.a.door().await?;

    send(
        &app,
        &state.a.user,
        "inertia",
        "DELETE",
        &format!("/labels/{}", state.bug.id),
        &Value::Null,
    )
    .await
    .assert_redirect();

    assert!(
        ws.query::<Label>()
            .filter(Label::id.eq(state.bug.id))
            .first()
            .await?
            .is_none()
    );
    let left = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::label_id.eq(state.bug.id))
        .count()
        .await?;
    assert_eq!(left, 0);
    // The other label's rows and the issues themselves stay.
    let backend = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::label_id.eq(state.a.label.id))
        .count()
        .await?;
    assert_eq!(backend, 2);
    assert_eq!(ws.query_with_trashed::<Issue>().count().await?, 4);
    assert!(
        ws.query::<Label>()
            .filter(Label::id.eq(state.frontend.id))
            .first()
            .await?
            .is_some()
    );

    Ok(())
}

/// PHP deletes the label and `project_labels.label_id` cascades: the project stays, its link goes.
#[laravel::test]
async fn deleting_a_label_a_project_uses_cascades_its_project_labels(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let ws = state.a.door().await?;
    let (project, label, other) = (state.a.project.id, state.frontend.id, state.bug.id);
    db::query!("INSERT INTO project_labels (project_id, label_id) VALUES ({project}, {label}), ({project}, {other})")
        .update()
        .await?;

    send(
        &app,
        &state.a.user,
        "inertia",
        "DELETE",
        &format!("/labels/{label}"),
        &Value::Null,
    )
    .await
    .assert_redirect();

    assert!(ws.query::<Label>().filter(Label::id.eq(label)).first().await?.is_none());
    let left: Option<i64> = db::query!("SELECT COUNT(*) FROM project_labels WHERE label_id = {label}")
        .scalar()
        .await?;
    assert_eq!(left, Some(0), "the cascade removed the link");
    let kept: Option<i64> = db::query!("SELECT COUNT(*) FROM project_labels WHERE label_id = {other}")
        .scalar()
        .await?;
    assert_eq!(kept, Some(1), "another label's link stays");
    assert!(
        ws.query::<app::modules::projects::models::Project>()
            .filter(app::modules::projects::models::Project::id.eq(project))
            .first()
            .await?
            .is_some()
    );

    Ok(())
}

/// PHP has no role check on labels: a guest member can write them. Kept as is (a recorded quirk).
#[laravel::test]
async fn a_guest_member_can_write_labels_as_in_php(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let guest = User::factory().create().await?;
    join(&state.a.workspace, &guest, "guest").await?;

    let created = send(
        &app,
        &guest,
        "json",
        "POST",
        "/teams/ENG/labels",
        &json!({ "name": "By a guest" }),
    )
    .await;
    created.assert_status(201);
    let id = created.json()["id"].as_u64().unwrap();
    send(
        &app,
        &guest,
        "json",
        "PATCH",
        &format!("/labels/{id}"),
        &json!({ "color": "#123456" }),
    )
    .await
    .assert_redirect();
    send(&app, &guest, "json", "DELETE", &format!("/labels/{id}"), &Value::Null)
        .await
        .assert_redirect();

    Ok(())
}

#[laravel::test]
async fn guests_are_sent_to_login(app: Application) -> laravel::Result<()> {
    let state = labelled(&app).await?;
    let label = state.bug.id;

    app.get("/teams/ENG/labels").await.assert_redirect_to("/login");
    app.get(format!("/labels/{label}/preview"))
        .await
        .assert_redirect_to("/login");
    app.patch(format!("/labels/{label}")).await.assert_redirect_to("/login");
    app.delete(format!("/labels/{label}"))
        .await
        .assert_redirect_to("/login");
    app.post("/teams/ENG/labels").await.assert_redirect_to("/login");

    Ok(())
}

async fn send(app: &Application, user: &User, mode: &str, method: &str, uri: &str, body: &Value) -> TestResponse {
    send_from(app, user, Some("/teams/ENG/labels"), mode, method, uri, body).await
}

async fn send_from(
    app: &Application,
    user: &User,
    referer: Option<&str>,
    mode: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> TestResponse {
    let mut request = match method {
        "GET" => app.get(uri),
        "POST" => app.post(uri),
        "PATCH" => app.patch(uri),
        "DELETE" => app.delete(uri),
        other => panic!("unexpected method {other}"),
    }
    .acting_as(user);
    if let Some(page) = referer {
        request = request.from(page);
    }
    request = match mode {
        "json" => request.header("accept", "application/json"),
        _ => request
            .header("accept", "text/html, application/xhtml+xml")
            .header("x-inertia", "true")
            .header("x-requested-with", "XMLHttpRequest"),
    };
    if !body.is_null() {
        request = request
            .header("content-type", "application/json")
            .body(serde_json::to_vec(body).unwrap());
    }
    request.await
}

/// A redirect target without its origin (the dump ran on `http://localhost`, the test app does not).
fn path_of(url: &str) -> String {
    let path = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest.find('/').map_or("", |at| &rest[at..]));
    if path.is_empty() { "/" } else { path }.to_owned()
}

fn page_document(response: &TestResponse) -> Value {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    json!({ "component": page.component, "props": props, "url": page.url })
}

fn fixture(name: &str) -> Value {
    read_json(&format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR")))
}

fn handwritten(name: &str) -> Value {
    read_json(&format!(
        "{}/tests/fixtures/handwritten/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
}

fn read_json(path: &str) -> Value {
    let json = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

fn normalize(document: &Value) -> Value {
    normalize_as(document, "root")
}

/// `normalize_document` of `tools/reference/dump-contract.php`: integer `id`/`*_id` values become
/// `<id:{kind}:{n}>`; a bare `id` at the root is of kind `root_kind`.
fn normalize_as(document: &Value, root_kind: &str) -> Value {
    walk(document, None, root_kind, &mut HashMap::new())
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
