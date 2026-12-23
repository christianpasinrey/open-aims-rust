//! Task 2.2: the web writes of issues, replayed against what the PHP app answered and left behind
//! (`issues-write.json`, from `tools/reference/sections/p2-2-issues-write.php`): the HTTP answer of
//! every case, the issue row and its `issue_activities` rows afterwards. The dump ran on its own
//! world, rebuilt here by [`World::new`].

mod support;

use std::collections::HashMap;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::{Issue, IssueActivity};
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use app::modules::teams::provisioner::{NewTeam, create_team};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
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
    des: Team,
    users: HashMap<&'static str, User>,
}

impl World {
    /// The dump's dataset plus what the section adds: four users, a second team, labels, a second
    /// project (and a deleted one), a second cycle, a team without states.
    async fn new(app: &Application) -> laravel::Result<Self> {
        let (a, b) = php_dump_dataset(app).await?;
        let mut users = HashMap::new();
        users.insert("ada", a.user.clone());
        users.insert("ben", b.user.clone());
        for (who, role) in [
            ("cleo", Some("member")),
            ("dan", Some("admin")),
            ("gus", Some("guest")),
            ("eve", None),
        ] {
            let user = create!(User::factory() {
                name: format!("{} Example", who[..1].to_uppercase() + &who[1..]),
                email: format!("p22-{who}@example.test"),
                email_verified_at: laravel::now(),
            })
            .await?;
            if let Some(role) = role {
                join(&a.workspace, &user, role).await?;
            }
            users.insert(who, user);
        }

        let door = CurrentWorkspace::for_member(a.workspace.clone(), a.user.id)
            .await?
            .expect("ada is a member");
        let des = create_team(
            &door,
            NewTeam {
                name: "Design".to_owned(),
                key: Some("DES".to_owned()),
                color: None,
                icon: None,
            },
        )
        .await?;
        for (team, name, color) in [
            (&a.team, "frontend", "#ef4444"),
            (&a.team, "bug", "#ef4444"),
            (&des, "design", "#ef4444"),
        ] {
            create!(Label::factory() { team: team, name: name, color: color }).await?;
        }
        let mobile = create!(Project::factory() {
            workspace: &a.workspace,
            name: "Mobile",
            slug: "mobile",
            creator_user_id: a.user.id,
            color: "#a855f7",
            icon: "phone",
        })
        .await?;
        create!(ProjectMilestone::factory() { project: &mobile, name: "Beta", sort_order: 0_u32 }).await?;
        let mut old = create!(Project::factory() {
            workspace: &a.workspace,
            name: "Old",
            slug: "old",
            creator_user_id: a.user.id,
            color: "#111111",
            icon: "box",
        })
        .await?;
        update!(old {
            deleted_at: laravel::now()
        })
        .await?;
        create!(Team::factory() {
            workspace: &a.workspace,
            name: "Empty",
            key: "EMP",
            color: "#6366f1",
            issue_counter: 0_u64,
        })
        .await?;
        create!(Cycle::factory() {
            team: &a.team,
            name: "Cycle 2",
            number: 2_u32,
            starts_at: "2026-01-26T00:00:00Z".parse::<Timestamp>().unwrap(),
            ends_at: "2026-02-09T00:00:00Z".parse::<Timestamp>().unwrap(),
        })
        .await?;

        Ok(Self { a, b, des, users })
    }

    /// `@kind.where.name` of a request body, as the dump wrote them.
    async fn resolve(&self, value: &Value) -> laravel::Result<Value> {
        match value {
            Value::Array(items) => {
                let mut out = Vec::new();
                for item in items {
                    out.push(Box::pin(self.resolve(item)).await?);
                }
                Ok(Value::Array(out))
            }
            Value::String(text) if text.starts_with('@') => {
                let mut parts = text[1..].splitn(3, '.');
                let (kind, place, name) = (parts.next().unwrap(), parts.next().unwrap(), parts.next());
                let team = match place {
                    "A" => Some(&self.a.team),
                    "B" => Some(&self.b.team),
                    "DES" => Some(&self.des),
                    _ => None,
                };
                let id = match kind {
                    "user" => self.users[place].id,
                    "state" => {
                        WorkflowState::query()
                            .filter(WorkflowState::team_id.eq(team.unwrap().id) & WorkflowState::name.eq(name.unwrap()))
                            .first()
                            .await?
                            .unwrap()
                            .id
                    }
                    "label" => {
                        Label::query()
                            .filter(Label::team_id.eq(team.unwrap().id) & Label::name.eq(name.unwrap()))
                            .first()
                            .await?
                            .unwrap()
                            .id
                    }
                    "project" => {
                        let workspace = if place == "rollout" { &self.b } else { &self.a };
                        Project::query()
                            .filter(Project::workspace_id.eq(workspace.workspace.id) & Project::slug.eq(place))
                            .first()
                            .await?
                            .unwrap()
                            .id
                    }
                    "cycle" => {
                        Cycle::query()
                            .filter(
                                Cycle::team_id.eq(team.unwrap().id)
                                    & Cycle::number.eq(name.unwrap().parse::<u32>().unwrap()),
                            )
                            .first()
                            .await?
                            .unwrap()
                            .id
                    }
                    other => panic!("unknown reference kind {other}"),
                };
                Ok(json!(id))
            }
            other => Ok(other.clone()),
        }
    }
}

fn fixture() -> Vec<Value> {
    let path = format!("{}/tests/fixtures/php/issues-write.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture exists")).expect("valid JSON")
}

async fn send(app: &Application, world: &World, case: &Value) -> TestResponse {
    app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
    let who = case["as"].as_str().unwrap();
    let uri = case["uri"].as_str().unwrap();
    let request = match case["method"].as_str().unwrap() {
        "POST" => app.post(uri),
        "PATCH" => app.patch(uri),
        "DELETE" => app.delete(uri),
        other => panic!("no {other}"),
    }
    .acting_as(&world.users[who])
    .from("/issues?team=ENG");
    // `json()` asks for JSON too, so the headers of a page visit come after the body.
    let request = match &case["body"] {
        Value::Null => request,
        // PHP's `json_encode([])` is `[]`: an empty object here.
        Value::Array(items) if items.is_empty() => request.json(json!({})),
        Value::Object(body) => {
            let mut resolved = Map::new();
            for (key, value) in body {
                resolved.insert(key.clone(), world.resolve(value).await.unwrap());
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

/// An id inside a payload (`<id>`) or a timestamp the dump's own clock made.
fn blind(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| {
                    let hide = item.is_u64() && (key == "id" || key.ends_with("_id"));
                    (key.clone(), if hide { json!("<id>") } else { blind(item) })
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The dump's `$p22_snap`: the issue by names, its team counter and its activities in order.
async fn snapshot(world: &World, identifier: &str) -> laravel::Result<Value> {
    let (key, number) = identifier.split_once('-').unwrap();
    let team = Team::query()
        .filter(Team::workspace_id.eq(world.a.workspace.id) & Team::key.eq(key))
        .first()
        .await?
        .unwrap();
    let Some(issue) = Issue::query()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number.parse::<u64>().unwrap()))
        .first()
        .await?
    else {
        return Ok(Value::Null);
    };
    let email = |id: Option<u64>| async move {
        match id {
            None => Ok::<_, laravel::Error>(Value::Null),
            Some(id) => {
                let email = User::find_or_fail(id).await?.email;
                // The dump's own users carry a `p22-` prefix: Ada of the shared dataset is the same person.
                Ok(json!(if email == "ada@example.test" {
                    "p22-ada@example.test".to_owned()
                } else {
                    email
                }))
            }
        }
    };
    let ts = |at: Option<Timestamp>| at.map_or(Value::Null, |at| json!(at.to_string()));

    let state = WorkflowState::find_or_fail(issue.workflow_state_id).await?.name;
    let project = match issue.project_id {
        Some(id) => json!(Project::find_or_fail(id).await?.slug),
        None => Value::Null,
    };
    let milestone = match issue.project_milestone_id {
        Some(id) => json!(ProjectMilestone::find_or_fail(id).await?.name),
        None => Value::Null,
    };
    let cycle = match issue.cycle_id {
        Some(id) => json!(Cycle::find_or_fail(id).await?.number),
        None => Value::Null,
    };
    let mut label_names = Vec::new();
    for row in IssueLabel::query()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .get()
        .await?
    {
        label_names.push(Label::find_or_fail(row.label_id).await?.name);
    }
    label_names.sort();

    let mut activities = Vec::new();
    for row in IssueActivity::query()
        .filter(IssueActivity::issue_id.eq(issue.id))
        .order_by(IssueActivity::id)
        .get()
        .await?
    {
        activities.push(json!({
            "kind": row.kind,
            "payload": row.payload.as_ref().map_or(Value::Null, blind),
            "actor": email(row.actor_user_id).await?,
            "occurred_at": row.occurred_at.to_string(),
        }));
    }
    let team = Team::find_or_fail(team.id).await?;

    Ok(json!({
        "identifier": identifier,
        "issue": {
            "title": issue.title,
            "description": issue.description,
            "state": state,
            "priority": issue.priority,
            "assignee": email(issue.assignee_user_id).await?,
            "creator": email(Some(issue.creator_user_id)).await?,
            "project": project,
            "milestone": milestone,
            "cycle": cycle,
            "estimate": issue.estimate,
            "due_date": issue.due_date.map(|day| day.to_string()),
            "started_at": ts(issue.started_at),
            "completed_at": ts(issue.completed_at),
            "canceled_at": ts(issue.canceled_at),
            "archived_at": ts(issue.archived_at),
            "deleted_at": ts(issue.deleted_at),
            "updated_at": ts(issue.updated_at),
            "sort_order": issue.sort_order,
            "parent": issue.parent_issue_id,
            "labels": label_names,
        },
        "team_counter": team.issue_counter,
        "activities": activities,
    }))
}

/// Where the port is deliberately stricter than PHP: PHP's own answer is pinned in the fixture, the
/// port's is a 422 with this field and message (docs/framework-notes.md: decisions D2 and D4, and the
/// team without states).
fn deviation(name: &str) -> Option<(&'static str, String)> {
    let invalid = |field: &'static str, label: &str| Some((field, format!("The selected {label} is invalid.")));
    match name {
        "store_foreign_state_is_accepted_by_php" => invalid("state_id", "state id"),
        "store_foreign_project_is_accepted_by_php" | "store_deleted_project_is_accepted_by_php" => {
            invalid("project_id", "project id")
        }
        "store_foreign_cycle_is_accepted_by_php" => invalid("cycle_id", "cycle id"),
        "store_foreign_assignee_is_accepted_by_php" | "store_non_member_assignee_is_accepted_by_php" => {
            invalid("assignee_user_id", "assignee user id")
        }
        "update_foreign_state_aborts_in_php" => invalid("workflow_state_id", "workflow state id"),
        "update_foreign_project_is_accepted_by_php" | "update_deleted_project_is_accepted_by_php" => {
            invalid("project_id", "project id")
        }
        "update_foreign_cycle_is_accepted_by_php" => invalid("cycle_id", "cycle id"),
        "update_foreign_assignee_is_accepted_by_php" | "update_non_member_assignee_is_accepted_by_php" => {
            invalid("assignee_user_id", "assignee user id")
        }
        "update_foreign_label_is_accepted_by_php" => invalid("labels.0", "labels.0"),
        "store_title_256_is_a_500_in_php"
        | "update_title_256_is_a_500_in_php"
        | "store_title_501_is_refused"
        | "update_title_501_is_refused" => Some((
            "title",
            "The title field must not be greater than 255 characters.".to_owned(),
        )),
        // PHP reports the title and the unknown project together; the ids are checked only once
        // the typed validation passes, so here the title alone.
        "store_blank_title_and_unknown_project_report_both_in_php" => {
            Some(("title", "The title field is required.".to_owned()))
        }
        // PHP's `date` rule takes anything `strtotime` reads; the port takes `YYYY-MM-DD`.
        "update_due_date_with_a_time_is_accepted_by_php" => {
            Some(("due_date", "The due date field must be a valid date.".to_owned()))
        }
        "store_in_a_team_without_states_is_a_500_in_php" => {
            Some(("state_id", "This team has no workflow states.".to_owned()))
        }
        _ => None,
    }
}

fn assert_same_answer(name: &str, response: &TestResponse, case: &Value) {
    let status = case["status"].as_u64().unwrap();
    if let Some((field, message)) = deviation(name) {
        assert!(
            matches!(status, 302 | 422 | 500),
            "{name}: the fixture still records PHP's answer"
        );
        assert_eq!(response.status().as_u16(), 422, "{name}: status");
        let body = response.json();
        assert_eq!(body["errors"][field][0], json!(message), "{name}: the error on {field}");
        return;
    }
    assert_eq!(u64::from(response.status().as_u16()), status, "{name}: status");
    if status == 302 || status == 303 {
        let expected = path_of(case["location"].as_str().unwrap());
        let location = response.header("location").unwrap_or_default();
        let location = path_of(location);
        assert_eq!(location, expected, "{name}: where it redirects");
        return;
    }
    let expected = &case["response"];
    let actual = response.json();
    // The framework's own "route not found" text is not PHP's.
    if expected["message"]
        .as_str()
        .is_some_and(|m| m.starts_with("The route "))
    {
        return;
    }
    assert_eq!(actual["message"], expected["message"], "{name}: message");
    if expected.get("errors").is_some() {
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

    for case in fixture() {
        let name = case["name"].as_str().unwrap();
        let before = written_rows(&world).await?;
        let response = send(&app, &world, &case).await;
        if name == "destroy_as_guest" {
            assert_eq!(case["status"], 302, "{name}: PHP lets a guest (ruling D121)");
            assert_eq!(response.status().as_u16(), 403, "{name}");
            assert_eq!(written_rows(&world).await?, before, "{name}: nothing changes");
            continue;
        }
        assert_same_answer(name, &response, &case);
        if deviation(name).is_some() {
            assert_eq!(
                written_rows(&world).await?,
                before,
                "{name}: a refused request writes nothing"
            );
            continue;
        }
        for expected in case.get("snapshots").and_then(Value::as_array).into_iter().flatten() {
            let mut actual = snapshot(&world, expected["identifier"].as_str().unwrap()).await?;
            let mut expected = expected.clone();
            // The dump seeded on its own clock: an issue nothing has changed yet keeps that seeding time.
            for document in [&mut actual, &mut expected] {
                if let Some(issue) = document["issue"].as_object_mut() {
                    issue.remove("created_at");
                    if issue["updated_at"]
                        .as_str()
                        .is_some_and(|at| at.starts_with("2026-01-15"))
                    {
                        issue.remove("updated_at");
                    }
                }
            }
            if let Some(difference) = first_difference("", &actual, &expected) {
                panic!("{name}: the issue and its activities afterwards differ from PHP's at {difference}");
            }
        }
    }
    Ok(())
}

/// A `Location` without its scheme and host: the dump ran on `http://localhost`, the test app does not.
fn path_of(location: &str) -> String {
    match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]).to_owned(),
        None => location.to_owned(),
    }
}

/// Where two documents differ. PHP writes a whole float as `5` (no `JSON_PRESERVE_ZERO_FRACTION`), so
/// numbers compare by value.
fn first_difference(path: &str, actual: &Value, expected: &Value) -> Option<String> {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            a.keys()
                .chain(e.keys().filter(|key| !a.contains_key(*key)))
                .find_map(|key| {
                    first_difference(
                        &format!("{path}.{key}"),
                        a.get(key).unwrap_or(&Value::Null),
                        e.get(key).unwrap_or(&Value::Null),
                    )
                })
        }
        (Value::Array(a), Value::Array(e)) if a.len() == e.len() => a
            .iter()
            .zip(e)
            .enumerate()
            .find_map(|(index, (a, e))| first_difference(&format!("{path}[{index}]"), a, e)),
        (Value::Number(a), Value::Number(e)) if a.as_f64() == e.as_f64() => None,
        _ if actual == expected => None,
        _ => Some(format!("{path}: actual {actual}, PHP {expected}")),
    }
}

// ---- Beyond PHP's fixture ----

async fn member_of(ws: &support::WsFixture, role: &str) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    join(&ws.workspace, &user, role).await?;
    Ok(user)
}

/// Decision D1: PHP checks no role on these routes, so every member writes, a guest too. Deleting is
/// the exception (ruling D121).
#[laravel::test]
async fn the_issue_write_routes_by_role(app: Application) -> laravel::Result<()> {
    let (a, _b) = consistent_workspaces(&app).await?;
    for role in ["owner", "admin", "member", "guest"] {
        let user = if role == "owner" {
            a.user.clone()
        } else {
            member_of(&a, role).await?
        };
        let stored = app
            .post("/issues")
            .acting_as(&user)
            .json(json!({ "team_key": "AAA", "title": format!("by {role}") }))
            .await;
        assert_eq!(stored.status().as_u16(), 302, "{role}: store");
        let edited = app
            .patch("/issues/AAA-1")
            .acting_as(&user)
            .json(json!({ "priority": 2 }))
            .await;
        assert_eq!(edited.status().as_u16(), 302, "{role}: update");
        for uri in ["/issues/AAA-2/archive", "/issues/AAA-2/unarchive"] {
            let response = app
                .post(uri)
                .acting_as(&user)
                .header("accept", "application/json")
                .from("/issues?team=AAA")
                .await;
            assert_eq!(response.status().as_u16(), 302, "{role}: POST {uri}");
        }
    }
    let trashed = app
        .delete("/issues/AAA-3")
        .acting_as(&member_of(&a, "guest").await?)
        .header("accept", "application/json")
        .await;
    assert_eq!(trashed.status().as_u16(), 403, "a guest may not delete");
    Ok(())
}

/// The number is the team counter's next value, whatever the body says; the team, workspace and
/// creator are the request's, never the body's.
#[laravel::test]
async fn issue_number_comes_only_from_the_counter(app: Application) -> laravel::Result<()> {
    let (a, b) = consistent_workspaces(&app).await?;
    let response = app
        .post("/issues")
        .acting_as(&a.user)
        .json(json!({
            "team_key": "AAA", "title": "Sneaky", "number": 99, "team_id": b.team.id,
            "workspace_id": b.workspace.id, "creator_user_id": b.user.id,
        }))
        .await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(
        response.header("location").map(path_of).as_deref(),
        Some("/issues/AAA-4")
    );

    let issue = Issue::query()
        .filter(Issue::title.eq("Sneaky"))
        .first()
        .await?
        .expect("created");
    assert_eq!(
        (issue.number, issue.team_id, issue.workspace_id, issue.creator_user_id),
        (4, a.team.id, a.workspace.id, a.user.id)
    );
    assert_eq!(Team::find_or_fail(a.team.id).await?.issue_counter, 4);
    assert_eq!(Team::find_or_fail(b.team.id).await?.issue_counter, 0);
    Ok(())
}

/// A store that fails after the counter moved leaves nothing, the counter included. The failure is
/// injected with a counter behind the team's issues (the fixture's `AAA` has issues 1 to 3 and a
/// counter of 0), so the insert meets `(team_id, number)` after the increment.
#[laravel::test]
async fn a_store_that_fails_after_the_counter_moved_leaves_nothing(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let before = write_state(&a).await?;

    let response = app
        .post("/issues")
        .acting_as(&a.user)
        .json(json!({ "team_key": "AAA", "title": "Collides" }))
        .await;
    assert_eq!(response.status().as_u16(), 500);
    assert_eq!(
        write_state(&a).await?,
        before,
        "no issue, no activity, the counter not consumed"
    );
    Ok(())
}

/// An update whose label sync fails after the issue row was written leaves nothing: not the new
/// title, not an activity row, not a label. No request can reach that (the ids are checked first), so
/// the test calls the transaction's own function with a label of another workspace, which the door
/// refuses at the sync, after `ws.update`.
#[laravel::test]
async fn an_update_that_fails_after_the_write_leaves_nothing(app: Application) -> laravel::Result<()> {
    use app::modules::issues::write::{IssueEdit, save_update};
    use laravel::validation::Sometimes;

    let (a, b) = consistent_workspaces(&app).await?;
    let foreign = create!(Label::factory() { team: &b.team, name: "label-b" }).await?;
    let own = create!(Label::factory() { team: &a.team, name: "label-a" }).await?;
    let ws = a.door().await?;
    let issue = ws
        .query::<Issue>()
        .filter(Issue::id.eq(a.issues[0].id))
        .first()
        .await?
        .expect("A's issue");
    let edit = || IssueEdit {
        title: Sometimes::Present("Changed".to_owned()),
        ..IssueEdit::default()
    };
    let before = write_state(&a).await?;

    let failed = save_update(&ws, &issue, edit(), None, Some(&[foreign.id])).await;
    assert!(failed.is_err(), "the door refuses a label of another workspace");
    assert_eq!(write_state(&a).await?, before, "no title, no activity, no label");

    save_update(&ws, &issue, edit(), None, Some(&[own.id])).await?;
    let after = write_state(&a).await?;
    assert_ne!(after, before, "the same call with a label of the workspace writes");
    assert_eq!(after["issues"][0]["title"], "Changed");
    assert_eq!(after["labels"], 1);
    Ok(())
}

/// Whole-phase review M12: a form body can spell a float PHP's `numeric` refuses (`inf`, `NaN`).
/// PHP answers the validation error; nothing reaches the column. `POST /issues` has no `estimate`.
#[laravel::test]
async fn a_non_finite_estimate_is_a_validation_error(app: Application) -> laravel::Result<()> {
    let (a, _b) = consistent_workspaces(&app).await?;
    for value in ["inf", "-inf", "INF", "infinity", "NaN", "nan"] {
        let response = app
            .patch("/issues/AAA-1")
            .acting_as(&a.user)
            .from("/issues/AAA-1")
            .form([("estimate", value)])
            .header("accept", "application/json")
            .await;
        assert_eq!(response.status().as_u16(), 422, "{value}: {}", response.text());
        assert_eq!(
            response.json()["errors"]["estimate"][0],
            json!("The estimate field must be a number."),
            "{value}"
        );
    }
    let issue = Issue::find_or_fail(a.issues[0].id).await?;
    assert_eq!(issue.estimate, None, "nothing written");
    Ok(())
}

/// Final security review M2 (controller's ruling): `labels` of the web edit takes at most 100 entries,
/// as the tools' arrays do. PHP has no cap; here a list past MySQL's 65,535 placeholders was a `500`
/// and every unknown entry one more message. Repeated ids are one label.
#[laravel::test]
async fn the_labels_of_an_edit_are_at_most_100(app: Application) -> laravel::Result<()> {
    let (a, _b) = consistent_workspaces(&app).await?;
    let label = create!(Label::factory() { team: &a.team, name: "capped" }).await?;
    let patch = |labels: Vec<u64>| {
        app.patch("/issues/AAA-1")
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(json!({ "title": "Labelled", "labels": labels }))
    };

    let response = patch(vec![label.id; 101]).await;
    assert_eq!(response.status().as_u16(), 422, "{}", response.text());
    assert_eq!(
        response.json()["errors"]["labels"][0],
        json!("The labels field must not have more than 100 items.")
    );
    let issue = Issue::find_or_fail(a.issues[0].id).await?;
    assert_ne!(issue.title, "Labelled", "nothing written");
    assert_eq!(
        IssueLabel::query()
            .filter(IssueLabel::issue_id.eq(issue.id))
            .count()
            .await?,
        0
    );

    let response = patch(vec![label.id; 100]).await;
    assert_eq!(response.status().as_u16(), 302, "{}", response.text());
    assert_eq!(
        IssueLabel::query()
            .filter(IssueLabel::issue_id.eq(issue.id))
            .pluck(IssueLabel::label_id)
            .await?,
        vec![label.id]
    );
    Ok(())
}

/// Decision D3, kept from PHP: a state of another team of the same workspace is accepted on store,
/// and so are the labels of another team on update (the fixture pins both; this pins the rows).
#[laravel::test]
async fn store_accepts_a_state_of_another_team_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, _b) = consistent_workspaces(&app).await?;
    let door = a.door().await?;
    let other = create_team(
        &door,
        NewTeam {
            name: "Other".to_owned(),
            key: Some("OTH".to_owned()),
            color: None,
            icon: None,
        },
    )
    .await?;
    let state = WorkflowState::query()
        .filter(WorkflowState::team_id.eq(other.id))
        .first()
        .await?
        .unwrap();
    let response = app
        .post("/issues")
        .acting_as(&a.user)
        .json(json!({ "team_key": "AAA", "title": "Cross", "state_id": state.id }))
        .await;
    assert_eq!(response.status().as_u16(), 302);
    let issue = Issue::query().filter(Issue::title.eq("Cross")).first().await?.unwrap();
    assert_eq!(issue.workflow_state_id, state.id);
    Ok(())
}

/// `two_workspaces`, with `AAA`'s counter at its 3 issues (the fixture leaves it at 0).
async fn consistent_workspaces(app: &Application) -> laravel::Result<(support::WsFixture, support::WsFixture)> {
    let (mut a, b) = support::two_workspaces(app).await?;
    update!(a.team { issue_counter: 3_u64 }).await?;
    Ok((a, b))
}

/// Every row the replayed requests can change in workspace A, for a before/after comparison.
async fn written_rows(world: &World) -> laravel::Result<Value> {
    Ok(json!({
        "issues": Issue::query()
            .filter(Issue::workspace_id.eq(world.a.workspace.id))
            .order_by(Issue::id)
            .get()
            .await?,
        "counter": Team::find_or_fail(world.a.team.id).await?.issue_counter,
        "activities": IssueActivity::query().count().await?,
        "labels": IssueLabel::query().count().await?,
    }))
}

/// Every row an issue write can change, for a before/after comparison.
async fn write_state(ws: &support::WsFixture) -> laravel::Result<Value> {
    let ids = ws.issue_ids();
    Ok(json!({
        "issues": Issue::query().filter(Issue::workspace_id.eq(ws.workspace.id)).order_by(Issue::id).get().await?,
        "counter": Team::find_or_fail(ws.team.id).await?.issue_counter,
        "activities": IssueActivity::query().filter(IssueActivity::issue_id.is_in(ids.clone())).count().await?,
        "labels": IssueLabel::query().filter(IssueLabel::issue_id.is_in(ids)).count().await?,
    }))
}
