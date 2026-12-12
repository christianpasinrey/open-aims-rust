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
            matches!(status, 302 | 422),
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
            without_seeding_times(&mut actual);
            without_seeding_times(&mut expected);
            if let Some(difference) = first_difference("", &actual, &expected) {
                panic!("{name}: the project and its rows afterwards differ from PHP's at {difference}");
            }
        }
    }
    Ok(())
}
