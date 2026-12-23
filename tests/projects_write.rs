//! Task 3.2: the web writes of projects that create and edit (`POST /projects`, `PATCH
//! /projects/{slug}`, `POST /projects/{slug}/milestones`, `PATCH /projects/{slug}/milestones/{milestone}`),
//! replayed against what the PHP app answered and left behind (`projects-write.json`, from
//! `tools/reference/sections/p3-2-projects-write.php`): the HTTP answer of every case, and the project,
//! its teams, milestones and `project_activities` afterwards. The dump ran on its own world, rebuilt
//! here by [`World::new`].

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::projects::models::{Project, ProjectActivity, ProjectMilestone, ProjectTeam};
use app::modules::teams::models::Team;
use app::modules::teams::provisioner::{NewTeam, create_team};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use regex::Regex;
use serde_json::{Map, Value, json};
use support::join;
use support::php_dump::{DumpWorkspace, php_dump_dataset};

fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

/// Before the first case, so a row nothing has changed keeps a time the comparison can ignore.
const SEEDED_AT: &str = "2026-02-01T09:00:00Z";
const FIRST_CASE: &str = "2026-02-01T10:00:00Z";

struct World {
    a: DumpWorkspace,
    users: HashMap<&'static str, User>,
}

impl World {
    /// The dump's dataset plus what the section adds: four users, a second team, and the projects
    /// (with their milestones) the cases point at.
    async fn new(app: &Application) -> laravel::Result<Self> {
        let (a, b) = php_dump_dataset(app).await?;
        app.travel_to(SEEDED_AT.parse::<Timestamp>().unwrap());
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
                email: format!("p32-{who}@example.test"),
                email_verified_at: laravel::now(),
            })
            .await?;
            if let Some(role) = role {
                join(&a.workspace, &user, role).await?;
            }
            users.insert(who, user);
        }

        let door = a.door().await?;
        create_team(
            &door,
            NewTeam {
                name: "Design".to_owned(),
                key: Some("DES".to_owned()),
                color: None,
                icon: None,
            },
        )
        .await?;

        let mobile = project(&a, "Mobile", "mobile").await?;
        milestone(&mobile, "Beta", 0).await?;
        let mut gamma = milestone(&mobile, "Gamma", 3).await?;
        update!(gamma {
            description: "Third".to_owned(),
            target_date: "2026-05-01".parse::<Date>().unwrap(),
        })
        .await?;
        let mut gone = milestone(&mobile, "Gone", 9).await?;
        update!(gone {
            deleted_at: laravel::now()
        })
        .await?;
        let second = project(&a, "Second", "second").await?;
        milestone(&second, "Other", 0).await?;
        let mut finished = project(&a, "Finished", "finished").await?;
        update!(finished {
            state: "completed".to_owned(),
            completed_at: "2026-01-10T08:00:00Z".parse::<Timestamp>().unwrap(),
        })
        .await?;
        let mut old = project(&a, "Old", "old").await?;
        update!(old {
            deleted_at: laravel::now()
        })
        .await?;
        let rollout = project(&b, "Rollout", "p32-rollout").await?;
        milestone(&rollout, "Beta", 0).await?;

        Ok(Self { a, users })
    }

    /// `@user.<who>` of a request body, as the dump wrote them.
    fn resolve(&self, value: &Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.iter().map(|item| self.resolve(item)).collect()),
            Value::String(text) if text.starts_with("@user.") => json!(self.users[&text[6..]].id),
            other => other.clone(),
        }
    }

    /// `/milestones/@milestone.<project slug>.<name>` of a URI: the milestone's id now.
    async fn resolve_uri(&self, uri: &str) -> laravel::Result<String> {
        let Some((head, reference)) = uri.split_once("/milestones/@milestone.") else {
            return Ok(uri.to_owned());
        };
        let (slug, name) = reference.split_once('.').expect("slug.name");
        let project = Project::query()
            .filter(Project::slug.eq(slug))
            .first()
            .await?
            .expect("the project");
        let milestone = ProjectMilestone::query()
            .filter(ProjectMilestone::project_id.eq(project.id) & ProjectMilestone::name.eq(name))
            .first()
            .await?
            .unwrap_or_else(|| panic!("no milestone {name}"));
        Ok(format!("{head}/milestones/{}", milestone.id))
    }
}

async fn project(world: &DumpWorkspace, name: &str, slug: &str) -> laravel::Result<Project> {
    create!(Project::factory() {
        workspace: &world.workspace,
        name: name,
        slug: slug,
        creator_user_id: world.user.id,
        color: "#a855f7",
        icon: "phone",
    })
    .await
}

async fn milestone(project: &Project, name: &str, order: u32) -> laravel::Result<ProjectMilestone> {
    create!(ProjectMilestone::factory() { project: project, name: name, sort_order: order }).await
}

fn fixture() -> Vec<Value> {
    let path = format!("{}/tests/fixtures/php/projects-write.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture exists")).expect("valid JSON")
}

async fn send(app: &Application, world: &World, case: &Value) -> TestResponse {
    app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
    let who = case["as"].as_str().unwrap();
    let uri = world.resolve_uri(case["uri"].as_str().unwrap()).await.unwrap();
    let request = match case["method"].as_str().unwrap() {
        "POST" => app.post(&uri),
        "PATCH" => app.patch(&uri),
        other => panic!("no {other}"),
    }
    .acting_as(&world.users[who])
    .from("/projects/mobile");
    // `json()` asks for JSON too, so the headers of a page visit come after the body.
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

/// An id inside a payload (`<id>`).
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

/// The random suffix of a new slug, as the dump wrote it.
fn unrandom(text: &str) -> String {
    Regex::new(r"-[a-z0-9]{6}$")
        .unwrap()
        .replace(text, "-<rand>")
        .into_owned()
}

fn ts(at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |at| json!(at.to_string()))
}

async fn email(id: Option<u64>) -> laravel::Result<Value> {
    let Some(id) = id else { return Ok(Value::Null) };
    let email = User::find_or_fail(id).await?.email;
    // The dump's own users carry a `p32-` prefix: Ada of the shared dataset is the same person.
    Ok(json!(if email == "ada@example.test" {
        "p32-ada@example.test".to_owned()
    } else {
        email
    }))
}

/// The dump's `$p32_snap`: the project by names, its teams, milestones and activities in order.
async fn snapshot(world: &World, slug: &str) -> laravel::Result<Value> {
    let in_a = Project::workspace_id.eq(world.a.workspace.id);
    let row = if slug == "new" {
        Project::query()
            .filter(in_a)
            .order_by(Project::id.desc())
            .first()
            .await?
    } else {
        Project::query().filter(in_a & Project::slug.eq(slug)).first().await?
    };
    let Some(row) = row else { return Ok(Value::Null) };

    let mut keys = Vec::new();
    for link in ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(row.id))
        .get()
        .await?
    {
        keys.push(Team::find_or_fail(link.team_id).await?.key);
    }
    keys.sort();

    let mut milestones = Vec::new();
    for m in ProjectMilestone::query()
        .filter(ProjectMilestone::project_id.eq(row.id))
        .order_by(ProjectMilestone::id)
        .get()
        .await?
    {
        milestones.push(json!({
            "name": m.name,
            "description": m.description,
            "target_date": m.target_date.map(|day| day.to_string()),
            "sort_order": m.sort_order,
            "completed_at": ts(m.completed_at),
            "deleted_at": ts(m.deleted_at),
            "updated_at": ts(m.updated_at),
        }));
    }

    let mut activities = Vec::new();
    for a in ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(row.id))
        .order_by(ProjectActivity::id)
        .get()
        .await?
    {
        activities.push(json!({
            "kind": a.kind,
            "payload": a.payload.as_ref().map_or(Value::Null, blind),
            "actor": email(a.actor_user_id).await?,
            "occurred_at": a.occurred_at.to_string(),
        }));
    }

    Ok(json!({
        "slug": if slug == "new" { unrandom(&row.slug) } else { slug.to_owned() },
        "project": {
            "name": row.name,
            "slug": unrandom(&row.slug),
            "description": row.description,
            "state": row.state,
            "priority": row.priority,
            "lead": email(row.lead_user_id).await?,
            "creator": email(row.creator_user_id).await?,
            "start_date": row.start_date.map(|day| day.to_string()),
            "target_date": row.target_date.map(|day| day.to_string()),
            "color": row.color,
            "icon": row.icon,
            "sort_order": row.sort_order,
            "completed_at": ts(row.completed_at),
            "deleted_at": ts(row.deleted_at),
            "updated_at": ts(row.updated_at),
        },
        "teams": keys,
        "milestones": milestones,
        "activities": activities,
    }))
}

/// A row nothing changed in the cases keeps the seeding time, which differs between the dump and
/// the test: leave `updated_at` out when it is older than the first case.
fn without_seeding_times(document: &mut Value) {
    fn walk(value: &mut Value) {
        match value {
            Value::Object(map) => {
                if map
                    .get("updated_at")
                    .and_then(Value::as_str)
                    .is_some_and(|at| at < FIRST_CASE)
                {
                    map.remove("updated_at");
                }
                map.values_mut().for_each(walk);
            }
            Value::Array(items) => items.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(document);
}

/// Where the port is deliberately stricter than PHP: PHP's own answer is pinned in the fixture, the
/// port's is a 422 with this field and message (decision D22: only a member of the workspace may lead).
fn deviation(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "create_lead_who_is_not_a_member_is_accepted_by_php"
        | "create_lead_of_another_workspace_is_accepted_by_php" => {
            Some(("lead_user_id", "The selected lead user id is invalid."))
        }
        // PHP reports `integer` and `in:0,1,2,3,4` both for a text; the port reports the type error
        // (the first of PHP's two messages) and stops.
        "update_priority_text" => Some(("priority", "The priority field must be an integer.")),
        // Decision D38: a `sort_order` the `int unsigned` column cannot hold (given, or `max + 1`
        // after the largest value) reaches MySQL in PHP, which answers 500; here a 422.
        "milestone_create_sort_order_above_the_column_is_a_500_in_php"
        | "milestone_create_after_the_maximum_is_a_500_in_php" => Some((
            "sort_order",
            "The sort order field must not be greater than 4294967295.",
        )),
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

fn assert_same_answer(name: &str, response: &TestResponse, case: &Value) {
    let status = case["status"].as_u64().unwrap();
    if let Some((field, message)) = deviation(name) {
        assert!(
            matches!(status, 302 | 422 | 500),
            "{name}: the fixture still records PHP's answer"
        );
        assert_eq!(response.status().as_u16(), 422, "{name}: status");
        assert_eq!(
            response.json()["errors"][field][0],
            json!(message),
            "{name}: the error on {field}"
        );
        return;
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
    // The framework's own "route not found" and "method not supported" texts are not PHP's.
    if expected["message"]
        .as_str()
        .is_some_and(|m| m.starts_with("The route ") || m.starts_with("The PATCH method"))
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

/// Every row the replayed requests can change in workspace A, for a before/after comparison.
async fn written_rows(world: &World) -> laravel::Result<Value> {
    let projects = Project::query()
        .filter(Project::workspace_id.eq(world.a.workspace.id))
        .order_by(Project::id)
        .get()
        .await?;
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    Ok(json!({
        "projects": projects,
        "milestones": ProjectMilestone::query().filter(ProjectMilestone::project_id.is_in(ids.clone())).order_by(ProjectMilestone::id).get().await?,
        "activities": ProjectActivity::query().filter(ProjectActivity::project_id.is_in(ids.clone())).count().await?,
        "teams": ProjectTeam::query().filter(ProjectTeam::project_id.is_in(ids)).count().await?,
        "all_projects": Project::query().count().await?,
    }))
}

/// Where two documents differ. PHP writes a whole float as `5`, so numbers compare by value.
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

#[laravel::test(app = app_named_like_php)]
async fn the_project_write_routes_answer_and_write_like_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;

    for case in fixture() {
        let name = case["name"].as_str().unwrap();
        let before = written_rows(&world).await?;
        let response = send(&app, &world, &case).await;
        assert_same_answer(name, &response, &case);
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
        let status = case["status"].as_u64().unwrap();
        if deviation(name).is_some() || !matches!(status, 302 | 303) {
            assert_eq!(
                written_rows(&world).await?,
                before,
                "{name}: a refused request writes nothing"
            );
        }
        if deviation(name).is_some() {
            continue;
        }
        for expected in case.get("snapshots").and_then(Value::as_array).into_iter().flatten() {
            // A new project is asked for as `new`; the fixture names it with the slug it got.
            let slug = expected["slug"].as_str().unwrap();
            let mut actual = snapshot(&world, if slug.ends_with("-<rand>") { "new" } else { slug }).await?;
            let mut expected = expected.clone();
            // PHP leaves the timestamps of a `project_teams` row NULL; the port stamps them (D57's
            // family, pinned by `project_team_links_are_stamped_unlike_php`). The fixture still has
            // to say NULL, so the day PHP's behaviour is re-recorded differently this fails.
            let links = expected["team_link_times"].as_array().expect("recorded");
            assert!(
                links.iter().all(|pair| pair == &json!([null, null])),
                "{name}: PHP's link timestamps"
            );
            expected.as_object_mut().unwrap().remove("team_link_times");
            without_seeding_times(&mut actual);
            without_seeding_times(&mut expected);
            if let Some(difference) = first_difference("", &support::normalize::with_php_colors(&actual), &expected) {
                panic!("{name}: the project and its rows afterwards differ from PHP's at {difference}");
            }
        }
    }
    Ok(())
}

// ---- Beyond PHP's fixture ----

use app::modules::projects::activity;
use app::modules::projects::milestones::{MilestoneOrder, NewMilestoneInput, add_milestone};
use app::modules::projects::write::{
    CompletionRule, NewProjectInput, ProjectEdit, SlugStyle, create_project, save_project_edit,
};
use laravel::validation::Sometimes;

fn path(response: &TestResponse) -> String {
    path_of(response.header("location").unwrap_or_default())
}

async fn member_of(ws: &support::WsFixture, role: &str) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    join(&ws.workspace, &user, role).await?;
    Ok(user)
}

async fn kinds_of(project: &Project) -> laravel::Result<Vec<String>> {
    Ok(ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(project.id))
        .order_by(ProjectActivity::id)
        .get()
        .await?
        .into_iter()
        .map(|row| row.kind)
        .collect())
}

fn new_input(name: &str, slug: SlugStyle) -> NewProjectInput {
    NewProjectInput {
        name: name.to_owned(),
        description: None,
        team_ids: vec![],
        lead_user_id: None,
        state: None,
        color: None,
        icon: None,
        start_date: None,
        target_date: None,
        slug,
    }
}

// ProjectWriteControllerTest, 8 cases in 5 functions: store (unique slug + teams, missing name, completed stamps) are
// the first three; update (partial PATCH, to completed, out of completed) is `update_partially_updates_fields_and_manages_completed_at`;
// storeMilestone (creates, 404 for a missing slug) is `milestone_store_creates_one_and_a_missing_slug_is_not_found`.

#[laravel::test]
async fn store_creates_a_project_with_a_unique_slug_and_attaches_selected_teams(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let response = app
        .post("/projects")
        .acting_as(&a.user)
        .json(json!({ "name": "My Project", "team_keys": ["AAA"] }))
        .await;
    assert_eq!(response.status().as_u16(), 302);
    let project = Project::query()
        .filter(Project::name.eq("My Project"))
        .first()
        .await?
        .unwrap();
    assert!(project.slug.starts_with("my-project-"));
    assert_eq!(path(&response), unrandom(&format!("/projects/{}", project.slug)));
    let links = ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(project.id))
        .get()
        .await?;
    assert_eq!(
        links.iter().map(|link| link.team_id).collect::<Vec<_>>(),
        vec![a.team.id]
    );
    assert_eq!(project.creator_user_id, Some(a.user.id));
    assert_eq!(project.workspace_id, a.workspace.id);
    Ok(())
}

/// Final security review I1: the web route takes at most 100 `team_keys`, as `projects-create` does
/// since task 3.9 (PHP has no cap; a member could send hundreds of thousands, de-duplicated in
/// quadratic time, then one `IN` list past MySQL's placeholder limit). Both transports read the keys
/// through one function (`projects::write::team_ids_of`), linear in the input.
#[laravel::test]
async fn store_takes_at_most_100_team_keys_and_counts_each_once(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let keys = |count: usize| {
        let mut keys: Vec<String> = (1..count).map(|n| format!("K{n}")).collect();
        keys.push("aaa".to_owned());
        json!(keys)
    };
    let store = |name: &str, team_keys: Value| {
        app.post("/projects")
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(json!({ "name": name, "team_keys": team_keys }))
    };

    let response = store("At the cap", keys(100)).await;
    assert_eq!(response.status().as_u16(), 302, "{}", response.text());
    let project = Project::query()
        .filter(Project::name.eq("At the cap"))
        .first()
        .await?
        .expect("created");
    let links = ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(project.id))
        .pluck(ProjectTeam::team_id)
        .await?;
    assert_eq!(links, vec![a.team.id], "the one key that names a team");

    let before = (Project::query().count().await?, ProjectTeam::query().count().await?);
    let response = store("Over the cap", keys(101)).await;
    assert_eq!(response.status().as_u16(), 422);
    assert_eq!(
        response.json()["errors"]["team_keys"][0],
        json!("The team keys field must not have more than 100 items.")
    );
    assert_eq!(
        (Project::query().count().await?, ProjectTeam::query().count().await?),
        before,
        "nothing written"
    );

    // A hundred spellings of one key are one team.
    let response = store(
        "Repeated",
        json!(vec!["aaa"; 50].into_iter().chain(vec!["AAA"; 50]).collect::<Vec<_>>()),
    )
    .await;
    assert_eq!(response.status().as_u16(), 302);
    let repeated = Project::query()
        .filter(Project::name.eq("Repeated"))
        .first()
        .await?
        .expect("created");
    assert_eq!(
        ProjectTeam::query()
            .filter(ProjectTeam::project_id.eq(repeated.id))
            .count()
            .await?,
        1
    );
    Ok(())
}

#[laravel::test]
async fn store_rejects_a_missing_name(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let response = app.post("/projects").acting_as(&a.user).json(json!({})).await;
    assert_eq!(response.status().as_u16(), 422);
    assert_eq!(
        response.json()["errors"]["name"][0],
        json!("The name field is required.")
    );
    assert_eq!(Project::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn store_stamps_completed_at_for_a_completed_project(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    app.post("/projects")
        .acting_as(&a.user)
        .json(json!({ "name": "Done Project", "state": "completed" }))
        .await;
    let project = Project::query()
        .filter(Project::name.eq("Done Project"))
        .first()
        .await?
        .unwrap();
    assert!(project.completed_at.is_some());
    Ok(())
}

async fn project_for(ws: &support::WsFixture, state: &str, stamped: bool) -> laravel::Result<Project> {
    let mut project = create!(Project::factory() { workspace: &ws.workspace, name: "Old" }).await?;
    update!(project {
        state: state.to_owned()
    })
    .await?;
    if stamped {
        update!(project {
            completed_at: laravel::now()
        })
        .await?;
    }
    Ok(project)
}

#[laravel::test]
async fn update_partially_updates_fields_and_manages_completed_at(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let project = project_for(&a, "started", false).await?;
    let patch = |body: Value| {
        app.patch(format!("/projects/{}", project.slug))
            .acting_as(&a.user)
            .from(&format!("/projects/{}", project.slug))
            .json(body)
    };
    let response = patch(json!({ "name": "New" })).await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(path(&response), format!("/projects/{}", project.slug), "back");
    assert_eq!(Project::find_or_fail(project.id).await?.name, "New");

    patch(json!({ "state": "completed" })).await;
    assert!(Project::find_or_fail(project.id).await?.completed_at.is_some());
    patch(json!({ "state": "started" })).await;
    assert!(Project::find_or_fail(project.id).await?.completed_at.is_none());
    Ok(())
}

#[laravel::test]
async fn milestone_store_creates_one_and_a_missing_slug_is_not_found(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let project = project_for(&a, "started", false).await?;
    app.post(format!("/projects/{}/milestones", project.slug))
        .acting_as(&a.user)
        .json(json!({ "name": "M1" }))
        .await;
    assert!(
        ProjectMilestone::query()
            .filter(ProjectMilestone::project_id.eq(project.id) & ProjectMilestone::name.eq("M1"))
            .exists()
            .await?
    );
    let response = app
        .post("/projects/nope/milestones")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .json(json!({ "name": "M1" }))
        .await;
    assert_eq!(response.status().as_u16(), 404);
    Ok(())
}

// ProjectMilestoneUpdateTest, cases 1 to 5.

async fn milestone_world(app: &Application) -> laravel::Result<(support::WsFixture, Project, ProjectMilestone)> {
    let (a, _b) = support::two_workspaces(app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let milestone = create!(ProjectMilestone::factory() {
        project: &project, name: "M1", description: "old", target_date: "2020-01-01".parse::<Date>().unwrap(), sort_order: 0_u32,
    })
    .await?;
    Ok((a, project, milestone))
}

#[laravel::test]
async fn a_milestone_update_changes_its_fields_and_records_them(app: Application) -> laravel::Result<()> {
    let (a, project, milestone) = milestone_world(&app).await?;
    let show = format!("/projects/{}/milestones/{}", project.slug, milestone.id);
    let response = app
        .patch(&show)
        .acting_as(&a.user)
        .from(&show)
        .json(json!({ "name": "M1 · Harness", "description": "See **LAM-571**", "target_date": "2026-10-01" }))
        .await;
    assert_eq!(path(&response), show);
    let fresh = ProjectMilestone::find_or_fail(milestone.id).await?;
    assert_eq!(
        (
            fresh.name.as_str(),
            fresh.description.as_deref(),
            fresh.target_date.map(|d| d.to_string())
        ),
        ("M1 · Harness", Some("See **LAM-571**"), Some("2026-10-01".to_owned()))
    );
    assert!(fresh.completed_at.is_none());
    let row = ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(project.id) & ProjectActivity::kind.eq("milestone_updated"))
        .first()
        .await?
        .unwrap();
    assert_eq!(row.payload.unwrap()["milestone_name"], json!("M1 · Harness"));
    Ok(())
}

#[laravel::test]
async fn a_milestone_is_completed_and_reopened_and_both_are_recorded(app: Application) -> laravel::Result<()> {
    let (a, project, milestone) = milestone_world(&app).await?;
    let uri = format!("/projects/{}/milestones/{}", project.slug, milestone.id);
    app.patch(&uri)
        .acting_as(&a.user)
        .json(json!({ "completed": true }))
        .await;
    assert!(
        ProjectMilestone::find_or_fail(milestone.id)
            .await?
            .completed_at
            .is_some()
    );
    assert_eq!(kinds_of(&project).await?, vec!["milestone_completed"]);
    app.patch(&uri)
        .acting_as(&a.user)
        .json(json!({ "completed": false }))
        .await;
    assert!(
        ProjectMilestone::find_or_fail(milestone.id)
            .await?
            .completed_at
            .is_none()
    );
    assert_eq!(
        kinds_of(&project).await?,
        vec!["milestone_completed", "milestone_reopened"]
    );
    Ok(())
}

#[laravel::test]
async fn completing_again_keeps_the_original_date(app: Application) -> laravel::Result<()> {
    let (a, project, mut milestone) = milestone_world(&app).await?;
    update!(milestone {
        completed_at: "2026-01-15T10:00:00Z".parse::<Timestamp>().unwrap()
    })
    .await?;
    app.patch(format!("/projects/{}/milestones/{}", project.slug, milestone.id))
        .acting_as(&a.user)
        .json(json!({ "completed": true }))
        .await;
    let fresh = ProjectMilestone::find_or_fail(milestone.id).await?;
    assert_eq!(fresh.completed_at.unwrap().to_string(), "2026-01-15T10:00:00Z");
    assert!(kinds_of(&project).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn an_empty_milestone_name_is_rejected_and_another_projects_milestone_is_not_found(
    app: Application,
) -> laravel::Result<()> {
    let (a, project, milestone) = milestone_world(&app).await?;
    let uri = format!("/projects/{}/milestones/{}", project.slug, milestone.id);
    let response = app.patch(&uri).acting_as(&a.user).json(json!({ "name": "" })).await;
    assert_eq!(response.status().as_u16(), 422);
    let other = create!(Project::factory() { workspace: &a.workspace }).await?;
    let response = app
        .patch(format!("/projects/{}/milestones/{}", other.slug, milestone.id))
        .acting_as(&a.user)
        .json(json!({ "name": "hijacked" }))
        .await;
    assert_eq!(response.status().as_u16(), 404);
    assert_eq!(ProjectMilestone::find_or_fail(milestone.id).await?.name, "M1");
    Ok(())
}

// ActivityRecorderTest, the two project cases.

#[laravel::test]
async fn the_recorder_writes_created_and_state_changed(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mut project = create!(Project::factory() { workspace: &a.workspace }).await?;
    activity::created(&ws, &project, Some(a.user.id)).await?;
    let before = activity::snapshot(&project);
    update!(project {
        state: "completed".to_owned()
    })
    .await?;
    activity::record(&ws, &project, &before, Some(a.user.id)).await?;
    let rows = ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(project.id))
        .order_by(ProjectActivity::id)
        .get()
        .await?;
    assert_eq!(
        rows.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(),
        ["created", "state_changed"]
    );
    assert_eq!(rows[1].payload, Some(json!({ "from": "backlog", "to": "completed" })));
    assert_eq!(rows[1].actor_user_id, Some(a.user.id));
    Ok(())
}

/// Every kind the recorder writes, each with the exact payload PHP wrote for it in the dump (ids
/// blinded), so the table cannot be a reading of the Rust code.
fn php_payloads() -> [(&'static str, Value); 13] {
    [
        ("created", Value::Null),
        ("name_changed", json!({ "from": "Mobile", "to": "Mobile app" })),
        ("description_changed", Value::Null),
        ("state_changed", json!({ "from": "backlog", "to": "planned" })),
        (
            "priority_changed",
            json!({ "from": 0, "from_label": "No priority", "to": 2, "to_label": "High" }),
        ),
        ("lead_set", json!({ "user_id": "<id>", "user_name": "Cleo Example" })),
        ("lead_unset", Value::Null),
        ("start_date_changed", json!({ "from": null, "to": "2026-03-01" })),
        ("target_date_changed", json!({ "from": null, "to": "2026-06-30" })),
        (
            "milestone_added",
            json!({ "milestone_id": "<id>", "milestone_name": "Next" }),
        ),
        (
            "milestone_updated",
            json!({ "fields": ["name"], "milestone_id": "<id>", "milestone_name": "Beta renamed" }),
        ),
        (
            "milestone_completed",
            json!({ "milestone_id": "<id>", "milestone_name": "Beta renamed" }),
        ),
        (
            "milestone_reopened",
            json!({ "milestone_id": "<id>", "milestone_name": "Beta renamed" }),
        ),
    ]
}

#[laravel::test]
async fn every_activity_kind_has_its_php_payload_in_the_fixture(_app: Application) -> laravel::Result<()> {
    let expected = php_payloads();
    let mut seen: Vec<(String, Value)> = Vec::new();
    for case in fixture() {
        for snapshot in case.get("snapshots").and_then(Value::as_array).into_iter().flatten() {
            for row in snapshot["activities"].as_array().into_iter().flatten() {
                seen.push((row["kind"].as_str().unwrap().to_owned(), row["payload"].clone()));
            }
        }
    }
    for (kind, payload) in expected {
        assert!(
            seen.iter().any(|(k, p)| k == kind && *p == payload),
            "{kind}: {payload}"
        );
    }
    Ok(())
}

// What the shared functions promise the tools of task 3.9.

#[laravel::test]
async fn the_mcp_slug_and_completion_rules(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mut input = new_input("Hello World", SlugStyle::Mcp);
    input.state = Some("completed".to_owned());
    let mcp = db::transaction(async |_| create_project(&ws, input.clone()).await).await?;
    let suffix = mcp.slug.strip_prefix("hello-world-").expect("the slug");
    assert_eq!(suffix.len(), 6);
    assert!(suffix.chars().all(|c| c.is_ascii_alphanumeric()));
    assert!(mcp.completed_at.is_none(), "the tool never stamps a new project");
    assert_eq!(kinds_of(&mcp).await?, vec!["created"]);

    let mut web = new_input("!!!", SlugStyle::Web);
    web.state = Some("canceled".to_owned());
    let web = db::transaction(async |_| create_project(&ws, web.clone()).await).await?;
    assert!(web.slug.starts_with("project-") && web.slug == web.slug.to_lowercase());
    assert!(web.completed_at.is_some());
    Ok(())
}

#[laravel::test]
async fn the_mcp_edit_rule_and_its_updated_fields(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = project_for(&a, "completed", true).await?;
    let all = || ProjectEdit {
        name: Sometimes::Present("N".to_owned()),
        description: Sometimes::Present(None),
        color: Sometimes::Present("#000".to_owned()),
        icon: Sometimes::Present(None),
        start_date: Sometimes::Present(None),
        target_date: Sometimes::Present(None),
        state: Sometimes::Present("started".to_owned()),
        lead_user_id: Sometimes::Present(Some(a.user.id)),
        ..ProjectEdit::default()
    };
    let (saved, fields) = save_project_edit(&ws, &project, all(), CompletionRule::Mcp).await?;
    assert_eq!(
        fields,
        [
            "name",
            "description",
            "color",
            "icon",
            "start_date",
            "target_date",
            "state",
            "completed_at",
            "lead_user_id"
        ]
    );
    assert!(saved.completed_at.is_none(), "any other state clears the stamp");

    let (_, fields) = save_project_edit(
        &ws,
        &saved,
        ProjectEdit {
            state: Sometimes::Present("paused".to_owned()),
            ..ProjectEdit::default()
        },
        CompletionRule::Mcp,
    )
    .await?;
    assert_eq!(fields, ["state"], "nothing to clear: no completed_at key");
    let (done, fields) = save_project_edit(
        &ws,
        &saved,
        ProjectEdit {
            state: Sometimes::Present("completed".to_owned()),
            ..ProjectEdit::default()
        },
        CompletionRule::Mcp,
    )
    .await?;
    assert_eq!(fields, ["state", "completed_at"]);
    assert!(done.completed_at.is_some());
    Ok(())
}

#[laravel::test]
async fn milestone_order_next_and_zero(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = project_for(&a, "started", false).await?;
    let add = |order: MilestoneOrder, sort: Option<u32>| {
        let (ws, project) = (&ws, &project);
        async move {
            db::transaction(async |_| {
                add_milestone(
                    ws,
                    project,
                    NewMilestoneInput {
                        name: "m".to_owned(),
                        description: None,
                        target_date: None,
                        sort_order: sort,
                    },
                    order,
                )
                .await
            })
            .await
        }
    };
    assert_eq!(add(MilestoneOrder::Next, None).await?.sort_order, 1);
    assert_eq!(add(MilestoneOrder::Next, Some(7)).await?.sort_order, 7);
    assert_eq!(add(MilestoneOrder::Next, None).await?.sort_order, 8);
    assert_eq!(add(MilestoneOrder::Zero, None).await?.sort_order, 0);
    assert_eq!(add(MilestoneOrder::Zero, Some(3)).await?.sort_order, 3);
    Ok(())
}

/// Decision D21: PHP checks no role on these routes, so every member writes, a guest too.
#[laravel::test]
async fn the_project_write_routes_by_role_follow_php(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let project = project_for(&a, "started", false).await?;
    let first = milestone(&project, "M", 0).await?;
    for role in ["owner", "admin", "member", "guest"] {
        let user = if role == "owner" {
            a.user.clone()
        } else {
            member_of(&a, role).await?
        };
        let created = app
            .post("/projects")
            .acting_as(&user)
            .json(json!({ "name": format!("by {role}") }))
            .await;
        assert_eq!(created.status().as_u16(), 302, "{role}: store");
        let edited = app
            .patch(format!("/projects/{}", project.slug))
            .acting_as(&user)
            .json(json!({ "priority": 2 }))
            .await;
        assert_eq!(edited.status().as_u16(), 302, "{role}: update");
        let added = app
            .post(format!("/projects/{}/milestones", project.slug))
            .acting_as(&user)
            .json(json!({ "name": role }))
            .await;
        assert_eq!(added.status().as_u16(), 302, "{role}: milestone store");
        let changed = app
            .patch(format!("/projects/{}/milestones/{}", project.slug, first.id))
            .acting_as(&user)
            .json(json!({ "name": format!("m {role}") }))
            .await;
        assert_eq!(changed.status().as_u16(), 302, "{role}: milestone update");
    }
    Ok(())
}

/// D22: a lead must be a member of the workspace.
#[laravel::test]
async fn a_lead_who_is_not_a_member_is_refused_and_nothing_is_written(app: Application) -> laravel::Result<()> {
    let (a, b) = support::two_workspaces(&app).await?;
    let project = project_for(&a, "started", false).await?;
    for lead in [b.user.id, 999_999] {
        let created = app
            .post("/projects")
            .acting_as(&a.user)
            .json(json!({ "name": "Led", "lead_user_id": lead }))
            .await;
        let edited = app
            .patch(format!("/projects/{}", project.slug))
            .acting_as(&a.user)
            .json(json!({ "lead_user_id": lead }))
            .await;
        for response in [created, edited] {
            assert_eq!(response.status().as_u16(), 422);
            assert_eq!(
                response.json()["errors"]["lead_user_id"][0],
                json!("The selected lead user id is invalid.")
            );
        }
    }
    assert_eq!(Project::query().count().await?, 1);
    assert_eq!(Project::find_or_fail(project.id).await?.lead_user_id, None);
    Ok(())
}

// ---- Fix round 1 ----

/// M7: the recorder's own output, kind by kind, against the payloads PHP wrote (the table the
/// fixture check above reads), so a regression in `activity.rs` turns this red.
#[laravel::test]
async fn the_recorder_writes_every_kind_with_the_payload_php_wrote(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let ws = a.door().await?;
    let actor = Some(a.user.id);
    let cleo = create!(User::factory() {
        name: "Cleo Example",
        email: "cleo-recorder@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;
    join(&a.workspace, &cleo, "member").await?;
    let project = create!(Project::factory() { workspace: &a.workspace, name: "Mobile" }).await?;

    activity::created(&ws, &project, actor).await?;
    let mut now = project.clone();
    let change = |now: &mut Project, edit: &dyn Fn(&mut Project)| edit(now);
    type Step = Box<dyn Fn(&mut Project)>;
    let steps: Vec<Step> = vec![
        Box::new(|p| p.name = "Mobile app".to_owned()),
        Box::new(|p| p.description = Some("A body".to_owned())),
        Box::new(|p| p.state = "planned".to_owned()),
        Box::new(|p| p.priority = 2),
        Box::new(move |p| p.lead_user_id = Some(cleo.id)),
        Box::new(|p| p.lead_user_id = None),
        Box::new(|p| p.start_date = Some("2026-03-01".parse().unwrap())),
        Box::new(|p| p.target_date = Some("2026-06-30".parse().unwrap())),
    ];
    for step in &steps {
        let before = activity::snapshot(&now);
        change(&mut now, step.as_ref());
        activity::record(&ws, &now, &before, actor).await?;
    }

    let next = milestone(&project, "Next", 0).await?;
    activity::milestone_added(&ws, &project, &next, actor).await?;
    let mut beta = milestone(&project, "Beta renamed", 1).await?;
    activity::milestone_updated(&ws, &project, &beta, &["name"], false, actor).await?;
    beta.completed_at = Some(laravel::now().into());
    activity::milestone_updated(&ws, &project, &beta, &[], false, actor).await?;
    beta.completed_at = None;
    activity::milestone_updated(&ws, &project, &beta, &[], true, actor).await?;

    let rows = ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(project.id))
        .order_by(ProjectActivity::id)
        .get()
        .await?;
    let written: Vec<(String, Value)> = rows
        .iter()
        .map(|row| (row.kind.clone(), row.payload.as_ref().map_or(Value::Null, blind)))
        .collect();
    for (kind, payload) in php_payloads() {
        assert!(
            written.contains(&(kind.to_owned(), payload.clone())),
            "{kind}: {payload}, the port wrote {written:#?}"
        );
    }
    assert!(rows.iter().all(|row| row.actor_user_id == actor));
    Ok(())
}

/// M1: PHP's `sync()` leaves `project_teams.created_at`/`updated_at` NULL (the replay checks the
/// fixture says so); the port stamps them, as every join row it writes (D57).
#[laravel::test]
async fn project_team_links_are_stamped_unlike_php(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    app.post("/projects")
        .acting_as(&a.user)
        .json(json!({ "name": "Linked", "team_keys": ["AAA"] }))
        .await;
    let link = ProjectTeam::query().first().await?.expect("a link");
    assert!(link.created_at.is_some() && link.updated_at.is_some());
    Ok(())
}

/// I1 (decision D38) and M3: a `sort_order` the column cannot hold is a 422, given or computed;
/// the largest value itself is stored.
#[laravel::test]
async fn a_milestone_sort_order_the_column_cannot_hold_is_a_422(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let project = project_for(&a, "started", false).await?;
    let uri = format!("/projects/{}/milestones", project.slug);
    let post = |body: Value| {
        app.post(uri.clone())
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(body)
    };
    let message = "The sort order field must not be greater than 4294967295.";

    let response = post(json!({ "name": "Too big", "sort_order": 4_294_967_296_u64 })).await;
    assert_eq!(response.status().as_u16(), 422);
    assert_eq!(response.json()["errors"]["sort_order"][0], json!(message));
    assert_eq!(ProjectMilestone::query().count().await?, 0);

    let response = post(json!({ "name": "Largest", "sort_order": 4_294_967_295_u64 })).await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(ProjectMilestone::query().first().await?.unwrap().sort_order, u32::MAX);

    let activities = ProjectActivity::query().count().await?;
    let response = post(json!({ "name": "Overflow" })).await;
    assert_eq!(response.status().as_u16(), 422);
    assert_eq!(response.json()["errors"]["sort_order"][0], json!(message));
    assert_eq!(ProjectMilestone::query().count().await?, 1, "nothing stored");
    assert_eq!(ProjectActivity::query().count().await?, activities, "nothing recorded");
    Ok(())
}

// ---- Task 4.2: decision D78 ----

/// D78: the web `completed_at` of a project and of an initiative keeps the wall clock written and drops
/// the offset, as PHP stores it (Eloquent's datetime cast) and as the MCP `date` rule does
/// (`wall_clock_timestamp`). Replays `p4-2-carried.json` (dump section `p4-2-carried.php`): each
/// request, its status and the raw `completed_at` it left.
#[laravel::test]
async fn the_web_completed_at_keeps_the_wall_clock_like_php(app: Application) -> laravel::Result<()> {
    use app::modules::initiatives::models::Initiative;

    let path = format!("{}/tests/fixtures/php/p4-2-carried.json", env!("CARGO_MANIFEST_DIR"));
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    assert_eq!(cases.len(), 10, "five values, two routes");
    let (a, _b) = support::two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, name: "Carried", slug: "carried" }).await?;
    let initiative = create!(Initiative::factory() {
        workspace_id: a.workspace.id,
        name: "Carried",
        slug: "carried-initiative",
    })
    .await?;
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let uri = case["uri"].as_str().unwrap();
        let response = app
            .patch(uri)
            .json(case["body"].clone())
            .acting_as(&a.user)
            .header("accept", "application/json")
            .header("referer", format!("http://localhost{uri}"))
            .await;
        assert_eq!(
            u64::from(response.status().as_u16()),
            case["status"].as_u64().unwrap(),
            "{name}: {}",
            response.text()
        );
        let rows = if uri.starts_with("/projects/") {
            db::query!(
                "SELECT DATE_FORMAT(completed_at, '%Y-%m-%d %H:%i:%s') AS stamp FROM projects WHERE id = {project.id}"
            )
            .select()
            .await?
        } else {
            db::query!(
                "SELECT DATE_FORMAT(completed_at, '%Y-%m-%d %H:%i:%s') AS stamp FROM initiatives WHERE id = {initiative.id}"
            )
            .select()
            .await?
        };
        let stored: Option<String> = rows[0].try_get("stamp")?;
        assert_eq!(stored.as_deref(), case["stored"].as_str(), "{name}");
    }
    Ok(())
}

/// D78's remaining shapes (review 4.2 m4), as PHP's `strtotime` and Carbon read them (checked
/// against the PHP app at 7076386): an hour-only offset `+05` is a date and is stored as its wall
/// clock (10:00:00); an RFC 9557 zone annotation (`+05:00[Asia/Karachi]`, `Z[UTC]`) is not a date
/// (`strtotime` answers false), so the `date` rule refuses it.
#[laravel::test]
async fn the_web_completed_at_reads_an_hour_offset_and_refuses_a_zone_annotation(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, name: "Shapes", slug: "shapes" }).await?;
    let mut seen = Vec::new();
    for value in [
        "2026-03-01T10:00:00+05",
        "2026-03-01T10:00:00-03",
        "2026-03-01T10:00:00+05:00[Asia/Karachi]",
        "2026-03-01T10:00:00Z[UTC]",
    ] {
        let response = app
            .patch("/projects/shapes")
            .json(json!({ "completed_at": value }))
            .acting_as(&a.user)
            .header("accept", "application/json")
            .header("referer", "http://localhost/projects/shapes")
            .await;
        let rows = db::query!(
            "SELECT DATE_FORMAT(completed_at, '%Y-%m-%d %H:%i:%s') AS stamp FROM projects WHERE id = {project.id}"
        )
        .select()
        .await?;
        let stored: Option<String> = rows[0].try_get("stamp")?;
        seen.push((value, response.status().as_u16(), stored));
        laravel::db::query!("UPDATE projects SET completed_at = NULL WHERE id = {project.id}")
            .update()
            .await?;
    }
    assert_eq!(
        seen,
        [
            ("2026-03-01T10:00:00+05", 302, Some("2026-03-01 10:00:00".to_owned())),
            ("2026-03-01T10:00:00-03", 302, Some("2026-03-01 10:00:00".to_owned())),
            ("2026-03-01T10:00:00+05:00[Asia/Karachi]", 422, None),
            ("2026-03-01T10:00:00Z[UTC]", 422, None),
        ]
    );
    Ok(())
}
