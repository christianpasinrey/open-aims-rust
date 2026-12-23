//! Task 1.6: teams, their members, and `TeamProvisioner`. The routes are replayed against the PHP
//! app's own answers (`teams-write.json`, `teams-json.json`, `inertia-teams-*.json`,
//! `inertia-workspace-teams*.json`), in the order the dump made them on one dataset.

mod support;

use std::collections::HashMap;

use app::core::workspace::WorkspaceViolation;
use app::models::User;
use app::modules::teams::models::{Team, TeamMember, WorkflowState};
use app::modules::teams::provisioner::{DefaultState, NewTeam, create_team, create_team_with};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Map, Value, json};
use support::join;
use support::php_dump::{DumpWorkspace, php_dump_dataset};

fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

struct World {
    a: DumpWorkspace,
    b: DumpWorkspace,
    users: HashMap<&'static str, User>,
}

impl World {
    /// The dump's dataset plus the four users `dump-contract.php` adds for the teams cases.
    async fn new(app: &Application) -> laravel::Result<Self> {
        let (a, b) = php_dump_dataset(app).await?;
        let mut users = HashMap::new();
        users.insert("ada", a.user.clone());
        users.insert("ben", b.user.clone());
        for (who, name, role) in [
            ("cleo", "Cleo Example", Some("member")),
            ("dan", "Dan Example", Some("admin")),
            ("eve", "Eve Example", None),
            ("gus", "Gus Example", Some("guest")),
        ] {
            let user = create!(User::factory() {
                name: name,
                email: format!("{who}@example.test"),
                email_verified_at: laravel::now(),
            })
            .await?;
            if let Some(role) = role {
                join(&a.workspace, &user, role).await?;
            }
            users.insert(who, user);
        }
        Ok(Self { a, b, users })
    }

    fn user(&self, who: &str) -> &User {
        &self.users[who]
    }

    fn workspace_id(&self, which: &str) -> u64 {
        if which == "a" {
            self.a.workspace.id
        } else {
            self.b.workspace.id
        }
    }

    /// `@cleo` in a fixture is that user's id here.
    fn resolve(&self, value: &Value) -> Value {
        match value.as_str().and_then(|text| text.strip_prefix('@')) {
            Some(who) => json!(self.user(who).id),
            None => value.clone(),
        }
    }
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

/// The case's request as `dump-contract.php` sent it: JSON, with a Referer.
async fn send(app: &Application, world: &World, case: &Value) -> TestResponse {
    let mut uri = case["uri"].as_str().unwrap().to_owned();
    if let Some((head, tail)) = uri.clone().rsplit_once("/@") {
        uri = format!("{head}/{}", world.user(tail).id);
    }
    // PHP's `json_encode([])` is `[]`: an empty object here.
    let body = match &case["body"] {
        Value::Null => None,
        Value::Array(items) if items.is_empty() => Some(json!({})),
        Value::Object(map) => Some(Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), world.resolve(v)))
                .collect::<Map<_, _>>(),
        )),
        other => Some(other.clone()),
    };

    let request = match case["method"].as_str().unwrap() {
        "GET" => app.get(&uri),
        "POST" => app.post(&uri),
        "PATCH" => app.patch(&uri),
        "DELETE" => app.delete(&uri),
        other => panic!("no {other}"),
    }
    .acting_as(world.user(case["as"].as_str().unwrap()))
    .header("accept", "application/json")
    .from("/workspace/teams");
    match body {
        Some(body) => request.json(body).await,
        None => request.await,
    }
}

/// A team as `snapTeam` of `dump-contract.php` reads it back: columns, states and members.
async fn snapshot(world: &World, which: &str, key: &str) -> laravel::Result<Value> {
    let team = Team::query()
        .filter(Team::workspace_id.eq(world.workspace_id(which)) & Team::key.eq(key))
        .first()
        .await?;
    let Some(team) = team else { return Ok(Value::Null) };
    let states = WorkflowState::query()
        .filter(WorkflowState::team_id.eq(team.id))
        .order_by(WorkflowState::position)
        .order_by(WorkflowState::id)
        .get()
        .await?;
    let rows = TeamMember::query()
        .filter(TeamMember::team_id.eq(team.id))
        .order_by(TeamMember::user_id)
        .get()
        .await?;
    let mut members = Vec::new();
    for row in rows {
        let user = User::find_or_fail(row.user_id).await?;
        members.push(json!({ "email": user.email, "role": row.role }));
    }
    Ok(json!({
        "name": team.name,
        "key": team.key,
        "description": team.description,
        "icon": team.icon,
        "color": team.color,
        "private": team.private,
        "github_repo_full_name": team.github_repo_full_name,
        "issue_counter": team.issue_counter,
        "states": states.iter().map(|s| json!({
            "name": s.name, "type": s.kind, "color": s.color, "position": s.position, "description": s.description,
        })).collect::<Vec<_>>(),
        "members": members,
    }))
}

/// A refused or failed request must answer as PHP did. Messages are compared for every answer the
/// controllers write themselves; the framework's own "route not found" text is not PHP's.
fn assert_same_answer(name: &str, response: &TestResponse, case: &Value) {
    // Deliberate deviation (docs/framework-notes.md): PHP's 500 for `color: null` is a 422 on `color` here.
    if name == "update_null_color_fails" {
        assert_eq!(case["status"], 500, "the fixture still records PHP's 500");
        assert_eq!(response.status().as_u16(), 422, "{name}: status");
        assert_eq!(response.json()["errors"]["color"][0], "The color field is required.");
        return;
    }
    let status = case["status"].as_u64().unwrap();
    assert_eq!(u64::from(response.status().as_u16()), status, "{name}: status");
    if status == 302 {
        let location = response.header("location").unwrap_or_default();
        assert!(
            location.ends_with("/workspace/teams"),
            "{name}: redirects back, not to {location}"
        );
        return;
    }
    if status == 500 || name.ends_with("_is_no_route") || name.ends_with("non_numeric_user") {
        return;
    }
    let expected = &case["response"];
    let actual = response.json();
    assert_eq!(actual["message"], expected["message"], "{name}: message");
    if expected.get("errors").is_some() {
        assert_eq!(
            serde_json::to_string(&actual["errors"]).unwrap(),
            serde_json::to_string(&expected["errors"]).unwrap(),
            "{name}: errors, in PHP's order"
        );
    }
}

/// Sends a write case. PHP lets any member edit a team; the port refuses (ruling D121), and an owner
/// then sends the same edit, so the later cases see the rows PHP left.
async fn send_write(app: &Application, world: &World, case: &Value) -> TestResponse {
    let response = send(app, world, case).await;
    if case["name"] != "update_as_plain_member" {
        return response;
    }
    response.assert_status(403);
    let mut as_owner = case.clone();
    as_owner["as"] = json!("ada");
    send(app, world, &as_owner).await
}

#[laravel::test(app = app_named_like_php)]
async fn the_write_routes_answer_like_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;

    for case in fixture("teams-write.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let response = send_write(&app, &world, case).await;
        assert_same_answer(name, &response, case);
        if let Some(of) = case.get("snapshot_of") {
            let actual = snapshot(&world, of[0].as_str().unwrap(), of[1].as_str().unwrap()).await?;
            assert_eq!(
                support::normalize::with_php_colors(&actual),
                case["snapshot"],
                "{name}: the team afterwards"
            );
        }
    }

    Ok(())
}

/// The state the pages are captured in (`dump-contract.php`, after the write cases).
async fn prepare_pages(app: &Application, world: &World) -> laravel::Result<()> {
    for (who, user, role) in [
        ("ada", "cleo", "lead"),
        ("ada", "dan", "member"),
        ("ada", "ada", "member"),
    ] {
        app.post("/teams/ENG/members")
            .acting_as(world.user(who))
            .header("accept", "application/json")
            .json(json!({ "user_id": world.user(user).id, "role": role }))
            .await
            .assert_redirect();
    }
    let mut eng = Team::query()
        .filter(Team::workspace_id.eq(world.a.workspace.id) & Team::key.eq("ENG"))
        .first()
        .await?
        .expect("ENG exists");
    update!(eng { private: true }).await?;
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_json_list_and_the_pages_match_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for case in fixture("teams-write.json").as_array().unwrap() {
        send_write(&app, &world, case).await;
    }
    prepare_pages(&app, &world).await?;

    for case in fixture("teams-json.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let response = send(&app, &world, case).await;
        assert_eq!(
            support::normalize::with_php_colors(&response.json()),
            case["response"],
            "{name}"
        );
    }

    for (file, who) in [
        ("inertia-teams-settings.json", "ada"),
        ("inertia-teams-members.json", "ada"),
        ("inertia-teams-members-as-member.json", "cleo"),
        ("inertia-workspace-teams.json", "ada"),
        ("inertia-workspace-teams-as-guest.json", "gus"),
    ] {
        let expected = fixture(file);
        let uri = expected["url"].as_str().unwrap().to_owned();
        let uri = uri.as_str();
        let response = app.get(uri).acting_as(world.user(who)).await;
        response.assert_ok();
        let mut actual = normalize(&page_document(&response));
        if file == "inertia-teams-settings.json" {
            // Ours, not PHP's: the sprint cadence (`tests/sprints.rs`).
            let team = actual["props"]["team"].as_object_mut().unwrap();
            for key in ["sprint_length_weeks", "sprint_start_weekday"] {
                assert!(team.remove(key).is_some(), "{key}");
            }
        }
        let mut differences = Vec::new();
        differences_between("", &actual, &expected, &mut differences);
        assert!(
            differences.is_empty(),
            "GET {uri} as {who} differs from tests/fixtures/php/{file}:\n{}",
            differences.join("\n")
        );
        assert_eq!(
            serde_json::to_string_pretty(&actual).unwrap(),
            serde_json::to_string_pretty(&expected).unwrap(),
            "{file}: same values, but the keys are not in PHP's order"
        );
    }

    Ok(())
}

/// The paths where two documents differ, so a failing page names the prop instead of dumping both.
fn differences_between(path: &str, actual: &Value, expected: &Value, out: &mut Vec<String>) {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            for key in a.keys().chain(e.keys().filter(|k| !a.contains_key(*k))) {
                let (a, e) = (a.get(key).unwrap_or(&Value::Null), e.get(key).unwrap_or(&Value::Null));
                differences_between(&format!("{path}.{key}"), a, e, out);
            }
        }
        (Value::Array(a), Value::Array(e)) if a.len() == e.len() => {
            for (index, (a, e)) in a.iter().zip(e).enumerate() {
                differences_between(&format!("{path}[{index}]"), a, e, out);
            }
        }
        _ if actual != expected => out.push(format!("{path}: actual {actual}, PHP {expected}")),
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

/// `normalize_document` of `tools/reference/dump-contract.php` (see `tools/reference/README.md`).
fn normalize(document: &Value) -> Value {
    let mut ids = HashMap::new();
    walk(&support::normalize::with_php_colors(document), None, "root", &mut ids)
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

// ---------------------------------------------------------------------------------------------
// Beyond PHP's own tests.

#[laravel::test]
async fn create_team_provisions_exactly_the_php_default_states(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ws = world.a.door().await?;

    let team = create_team(
        &ws,
        NewTeam {
            name: "Design".into(),
            key: None,
            color: None,
            icon: None,
        },
    )
    .await?;

    let expected = fixture("teams-write.json")
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "store_name_only")
        .unwrap()["snapshot"]
        .clone();
    let actual = snapshot(&world, "a", &team.key).await?;
    assert_eq!(support::normalize::with_php_colors(&actual), expected);
    assert_eq!(team.workspace_id, world.a.workspace.id);
    assert_eq!(team.issue_counter, 0);

    Ok(())
}

#[laravel::test]
async fn a_failure_while_provisioning_rolls_the_team_back(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ws = world.a.door().await?;
    let teams_before = Team::query()
        .filter(Team::workspace_id.eq(world.a.workspace.id))
        .count()
        .await?;
    let bad = [
        DefaultState {
            name: "Fine",
            kind: "backlog",
            color: "#000000",
        },
        DefaultState {
            name: "Broken",
            kind: "not-a-state-type",
            color: "#000000",
        },
    ];

    let result = create_team_with(
        &ws,
        NewTeam {
            name: "Doomed".into(),
            key: Some("DOOM".into()),
            color: None,
            icon: None,
        },
        &bad,
    )
    .await;

    assert!(result.is_err());
    assert_eq!(
        Team::query()
            .filter(Team::workspace_id.eq(world.a.workspace.id))
            .count()
            .await?,
        teams_before
    );
    assert_eq!(snapshot(&world, "a", "DOOM").await?, Value::Null);
    app.assert_database_missing("workflow_states", json!({ "name": "Fine", "color": "#000000" }))
        .await;

    Ok(())
}

/// `create_team` re-runs its whole transaction after a deadlock, which is only sound as the outermost
/// transaction: nested, it refuses to run (final review m4; it used to join the caller's transaction,
/// where a deadlock would have re-run it on a connection InnoDB had already rolled back).
#[laravel::test]
async fn create_team_refuses_to_run_inside_another_transaction(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ws = world.a.door().await?;
    let input = || NewTeam {
        name: "Later".into(),
        key: Some("LATER".into()),
        color: None,
        icon: None,
    };

    let nested: laravel::Result<String> = db::transaction(async |_| match create_team(&ws, input()).await {
        Ok(_) => Ok("made".to_owned()),
        Err(error) => Ok(error.to_string()),
    })
    .await;
    assert_eq!(
        nested?,
        "a root that retries deadlocks must be the outermost transaction"
    );
    assert_eq!(snapshot(&world, "a", "LATER").await?, Value::Null);

    create_team(&ws, input()).await?;
    assert_ne!(snapshot(&world, "a", "LATER").await?, Value::Null, "outermost, it runs");
    Ok(())
}

#[laravel::test]
async fn the_same_key_is_free_in_another_workspace_but_not_in_the_same_one(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ws_b = world.b.door().await?;
    let new_team = |key: &str| NewTeam {
        name: "Engineering".into(),
        key: Some(key.into()),
        color: None,
        icon: None,
    };

    // ENG is workspace A's: B may use it.
    create_team(&ws_b, new_team("ENG")).await?;
    // The unique index refuses a duplicate that got past the form's check (PHP: a 500).
    assert!(create_team(&ws_b, new_team("ENG")).await.is_err());
    assert_eq!(
        Team::query()
            .filter(Team::workspace_id.eq(world.b.workspace.id) & Team::key.eq("ENG"))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn adding_a_member_who_is_not_in_the_workspace_is_refused_by_the_door_too(
    app: Application,
) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ws = world.a.door().await?;

    let attach = ws
        .pivot(TeamMember::team_id, world.a.team.id, TeamMember::user_id)
        .attach(&[world.user("eve").id])
        .await
        .unwrap_err();
    assert_eq!(
        attach.downcast_ref::<WorkspaceViolation>(),
        Some(&WorkspaceViolation::NotAMember { column: "user_id" })
    );

    Ok(())
}

/// Who may do what, per role: creating a team, managing its members and editing it are owner/admin
/// only (PHP had no role check on the edit; ruling D121).
#[laravel::test]
async fn the_write_routes_by_role(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let target = create!(User::factory() { email_verified_at: laravel::now() }).await?;
    join(&world.a.workspace, &target, "member").await?;

    // (role, who, may create a team, may manage members)
    for (role, who, manages) in [
        ("owner", "ada", true),
        ("admin", "dan", true),
        ("member", "cleo", false),
        ("guest", "gus", false),
    ] {
        let user = world.user(who);
        let expect = |allowed: bool| if allowed { 302 } else { 403 };
        let key = format!("R{role}").to_uppercase();

        app.post("/teams")
            .acting_as(user)
            .json(json!({ "name": format!("Team of {role}"), "key": key }))
            .await
            .assert_status(expect(manages));
        assert_eq!(
            snapshot(&world, "a", &key).await? != Value::Null,
            manages,
            "{role}: team created"
        );

        app.post("/teams/ENG/members")
            .acting_as(user)
            .json(json!({ "user_id": target.id, "role": "member" }))
            .await
            .assert_status(expect(manages));
        let joined = TeamMember::query()
            .filter(TeamMember::team_id.eq(world.a.team.id) & TeamMember::user_id.eq(target.id))
            .exists()
            .await?;
        assert_eq!(joined, manages, "{role}: member added");

        if !joined {
            create!(TeamMember::factory() { team_id: world.a.team.id, user_id: target.id, role: "member" }).await?;
        }
        app.delete(format!("/teams/ENG/members/{}", target.id))
            .acting_as(user)
            .await
            .assert_status(expect(manages));
        let still_joined = TeamMember::query()
            .filter(TeamMember::team_id.eq(world.a.team.id) & TeamMember::user_id.eq(target.id))
            .exists()
            .await?;
        assert_eq!(still_joined, !manages, "{role}: member removed");
        if still_joined {
            TeamMember::query()
                .filter(TeamMember::user_id.eq(target.id))
                .delete()
                .await?;
        }

        let before = Team::find_or_fail(world.a.team.id).await?;
        app.patch("/teams/ENG")
            .acting_as(user)
            .json(json!({ "name": format!("Edited by {role}"), "github_repo_full_name": format!("acme/{role}") }))
            .await
            .assert_status(expect(manages));
        let team = Team::find_or_fail(world.a.team.id).await?;
        let (name, repo) = if manages {
            (format!("Edited by {role}"), Some(format!("acme/{role}")))
        } else {
            (before.name, before.github_repo_full_name)
        };
        assert_eq!(
            (team.name, team.github_repo_full_name),
            (name, repo),
            "{role}: team edited"
        );
    }

    Ok(())
}

/// Deliberate deviation: PHP answers `color: null` with a 500 (the rule is `nullable`, the column is
/// not); here it is a validation error on `color` and nothing is saved.
#[laravel::test]
async fn a_null_color_is_a_validation_error_not_a_500(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;

    app.patch("/teams/ENG")
        .acting_as(world.user("ada"))
        .header("accept", "application/json")
        .json(json!({ "color": null, "name": "Not saved" }))
        .await
        .assert_status(422)
        .assert_json_path("errors.color.0", "The color field is required.");

    let team = Team::find_or_fail(world.a.team.id).await?;
    assert_eq!(team.name, "Engineering");
    assert_eq!(team.color, "#6366f1");

    Ok(())
}

/// Deliberate deviation: PHP checks the typed key but stores the normalised one, so `my-key!` could
/// pass the form and then hit the unique index (a 500). The normalised key is what is checked.
#[laravel::test]
async fn a_key_that_normalises_onto_an_existing_one_is_a_validation_error(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let teams = || {
        Team::query()
            .filter(Team::workspace_id.eq(world.a.workspace.id))
            .count()
    };
    app.post("/teams")
        .acting_as(world.user("ada"))
        .json(json!({ "name": "First", "key": "my-key" }))
        .await
        .assert_redirect();
    let before = teams().await?;

    for (typed, name) in [("my-key!", "Second"), ("MY_KEY", "Third"), ("e-n-g", "Fourth")] {
        app.post("/teams")
            .acting_as(world.user("ada"))
            .header("accept", "application/json")
            .json(json!({ "name": name, "key": typed }))
            .await
            .assert_status(422)
            .assert_json_path("errors.key.0", "The key has already been taken.");
    }
    assert_eq!(teams().await?, before, "nothing was created");

    Ok(())
}

/// The unique index stays as the backstop and answers like the form does.
#[laravel::test]
async fn create_team_answers_a_duplicate_key_with_a_validation_error(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ws = world.a.door().await?;

    let error = create_team(
        &ws,
        NewTeam {
            name: "Again".into(),
            key: Some("ENG".into()),
            color: None,
            icon: None,
        },
    )
    .await
    .unwrap_err();

    let invalid = error
        .downcast_ref::<laravel::validation::InvalidInput>()
        .expect("a validation error");
    assert_eq!(
        invalid.errors().get("key").map(Vec::as_slice),
        Some(["The key has already been taken.".to_owned()].as_slice())
    );
    assert_eq!(snapshot(&world, "a", "ENG").await?["name"], "Engineering");

    Ok(())
}

/// PHP's `firstOrCreate` when the pair is already there (a concurrent add, as far as one connection
/// can show it): one row, the first role, and the same redirect.
#[laravel::test]
async fn adding_a_member_who_is_already_on_the_team_is_what_first_or_create_answers(
    app: Application,
) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    create!(TeamMember::factory() {
        team_id: world.a.team.id,
        user_id: world.user("cleo").id,
        role: "member",
    })
    .await?;

    app.post("/teams/ENG/members")
        .acting_as(world.user("ada"))
        .json(json!({ "user_id": world.user("cleo").id, "role": "lead" }))
        .await
        .assert_redirect();

    let rows = TeamMember::query()
        .filter(TeamMember::team_id.eq(world.a.team.id))
        .get()
        .await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].role, "member");

    Ok(())
}

#[laravel::test]
async fn adding_a_member_twice_keeps_one_row_and_the_first_role(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for role in ["lead", "member"] {
        app.post("/teams/ENG/members")
            .acting_as(world.user("ada"))
            .json(json!({ "user_id": world.user("cleo").id, "role": role }))
            .await
            .assert_redirect();
    }

    let rows = TeamMember::query()
        .filter(TeamMember::team_id.eq(world.a.team.id))
        .get()
        .await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].role, "lead");

    Ok(())
}
