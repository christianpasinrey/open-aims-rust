//! Task 3.3: the destructive and membership writes of a project (`DELETE /projects/{slug}`, `POST
//! /projects/{slug}/restore`, `DELETE /projects/{slug}/force`, `POST|DELETE /projects/{slug}/members`,
//! `POST|DELETE /projects/{slug}/labels`), replayed against what the PHP app answered and left behind
//! (`projects-lifecycle.json`, from `tools/reference/sections/p3-3-projects-lifecycle.php`). The dump
//! ran on its own world, rebuilt here by [`World::new`]; a snapshot reads a project's rows by the id it
//! had when the world was built, so it still sees what a force delete left behind.

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::initiatives::models::{Initiative, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::media::models::{Media, PROJECT_RESOURCE_MEDIA};
use app::modules::plans::models::{PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{
    Project, ProjectActivity, ProjectLabel, ProjectMember, ProjectMilestone, ProjectResource, ProjectTeam,
};
use app::modules::teams::models::{Label, Team};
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

/// When the section builds its rows; a row nothing changed keeps this time (or the dataset's older one).
const SEEDED_AT: &str = "2026-03-01T09:00:00Z";
const FIRST_CASE: &str = "2026-03-01T10:00:00Z";

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

pub struct World {
    pub a: DumpWorkspace,
    pub b: DumpWorkspace,
    pub users: HashMap<&'static str, User>,
    /// The id each project had when the world was built, by slug.
    pub ids: HashMap<String, u64>,
    /// The resources of `doomed`, for its media rows after the delete.
    pub resources: Vec<u64>,
    pub labels: HashMap<&'static str, Label>,
}

impl World {
    pub async fn new(app: &Application) -> laravel::Result<Self> {
        let (mut a, mut b) = php_dump_dataset(app).await?;
        app.travel_to(at(SEEDED_AT));
        // The section's own people: the dataset's two owners under the section's names.
        for (world, name, email) in [
            (&mut a, "Wes Ada", "p33-ada@example.test"),
            (&mut b, "Wes Ben", "p33-ben@example.test"),
        ] {
            update!(world.user { name: name.to_owned(), email: email.to_owned() }).await?;
        }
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
                email: format!("p33-{who}@example.test"),
                email_verified_at: laravel::now(),
            })
            .await?;
            if let Some(role) = role {
                join(&a.workspace, &user, role).await?;
            }
            users.insert(who, user);
        }

        let door = a.door().await?;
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
        let pixel = create!(Label::factory() { team: &des, name: "pixel", color: "#f97316" }).await?;
        let mut labels = HashMap::new();
        labels.insert("backend", a.label.clone());
        labels.insert("infra", b.label.clone());
        labels.insert("pixel", pixel);

        let mut world = Self {
            a,
            b,
            users,
            ids: HashMap::new(),
            resources: Vec::new(),
            labels,
        };

        // mobile: the trash and restore round trip.
        let mobile = world.project(true, "mobile").await?;
        let live = milestone(&mobile, "Live milestone", None).await?;
        milestone(&mobile, "Earlier milestone", Some("2026-03-01T08:00:00Z")).await?;
        world.issue(true, "mobile: live", Some(mobile.id), Some(live.id), None, false).await?;
        world.issue(true, "mobile: archived", Some(mobile.id), None, None, true).await?;
        world
            .issue(true, "mobile: trashed earlier", Some(mobile.id), None, Some("2026-03-01T08:00:00Z"), false)
            .await?;
        world.issue(false, "mobile: B corrupt", Some(mobile.id), None, None, false).await?;

        // windowed: trashed at W, rows at the edges of the ±1 s window.
        let w = "2026-03-01T08:30:00Z";
        let windowed = world.project(true, "windowed").await?;
        milestone(&windowed, "Same instant", Some(w)).await?;
        milestone(&windowed, "An hour before", Some("2026-03-01T07:30:00Z")).await?;
        for (title, deleted) in [
            ("windowed: same instant", w),
            ("windowed: one second after", "2026-03-01T08:30:01Z"),
            ("windowed: two seconds after", "2026-03-01T08:30:02Z"),
            ("windowed: three seconds after", "2026-03-01T08:30:03Z"),
            ("windowed: one second before", "2026-03-01T08:29:59Z"),
            ("windowed: two seconds before", "2026-03-01T08:29:58Z"),
            ("windowed: minutes before", "2026-03-01T08:20:00Z"),
        ] {
            world.issue(true, title, Some(windowed.id), None, Some(deleted), false).await?;
        }
        world.issue(true, "windowed: archived", Some(windowed.id), None, Some(w), true).await?;
        world.issue(false, "windowed: B corrupt", Some(windowed.id), None, Some(w), false).await?;
        trash(&windowed, w).await?;

        // doomed: trashed, with everything a force delete reaches.
        let dw = "2026-03-01T08:45:00Z";
        let doomed = world.project(true, "doomed").await?;
        let dm = milestone(&doomed, "Doomed milestone", Some(dw)).await?;
        world.issue(true, "doomed: with milestone", Some(doomed.id), Some(dm.id), Some(dw), false).await?;
        world
            .issue(true, "doomed: trashed earlier", Some(doomed.id), None, Some("2026-03-01T08:00:00Z"), false)
            .await?;
        create!(ProjectMember::factory() { project_id: doomed.id, user_id: world.users["cleo"].id, role: "lead" }).await?;
        door.pivot(ProjectLabel::project_id, doomed.id, ProjectLabel::label_id)
            .attach(&[world.labels["backend"].id])
            .await?;
        create!(ProjectActivity::factory() { project_id: doomed.id, actor_user_id: world.users["ada"].id }).await?;
        let file = create!(ProjectResource::factory() {
            project_id: doomed.id,
            kind: "file",
            name: "spec.pdf",
            url: None::<String>,
            created_by_user_id: world.users["ada"].id,
        })
        .await?;
        create!(Media::factory() {
            model_type: PROJECT_RESOURCE_MEDIA,
            model_id: file.id,
            name: "spec",
            file_name: "spec.pdf",
        })
        .await?;
        let link = create!(ProjectResource::factory() {
            project_id: doomed.id,
            name: "Docs",
            url: "https://example.com/docs",
            created_by_user_id: world.users["ada"].id,
        })
        .await?;
        world.resources = vec![file.id, link.id];
        create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: doomed.id, format: "md", content: "# Plan" })
            .await?;
        let roadmap = create!(Initiative::factory() { workspace_id: world.a.workspace.id, name: "Roadmap", slug: "roadmap" }).await?;
        create!(InitiativeProject::factory() { initiative_id: roadmap.id, project_id: doomed.id }).await?;
        trash(&doomed, dw).await?;

        // standing: live, for the force delete PHP allows on a live project (D26).
        let standing = world.project(true, "standing").await?;
        world.issue(true, "standing: live", Some(standing.id), None, None, false).await?;
        create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: standing.id, format: "md", content: "# Standing" })
            .await?;

        for slug in ["crew", "guestable", "inert"] {
            world.project(true, slug).await?;
        }
        let shelved = world.project(true, "shelved").await?;
        trash(&shelved, "2026-03-01T07:00:00Z").await?;
        let gone = world.project(false, "p33-gone").await?;
        trash(&gone, "2026-03-01T07:00:00Z").await?;
        let mut rollout = world.b.project.clone();
        update!(rollout { slug: "p33-rollout".to_owned() }).await?;
        world.b.door().await?
            .pivot(ProjectTeam::project_id, rollout.id, ProjectTeam::team_id)
            .attach(&[world.b.team.id])
            .await?;
        world.ids.insert("p33-rollout".to_owned(), rollout.id);
        Ok(world)
    }

    fn side(&self, in_a: bool) -> &DumpWorkspace {
        if in_a { &self.a } else { &self.b }
    }

    /// A live project on its workspace's team (PHP's `$p33_project`).
    async fn project(&mut self, in_a: bool, slug: &str) -> laravel::Result<Project> {
        let side = self.side(in_a);
        let project = create!(Project::factory() {
            workspace: &side.workspace,
            name: slug[..1].to_uppercase() + &slug[1..],
            slug: slug,
            creator_user_id: side.user.id,
            color: "#a855f7",
            icon: "phone",
        })
        .await?;
        side.door()
            .await?
            .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[side.team.id])
            .await?;
        self.ids.insert(slug.to_owned(), project.id);
        Ok(project)
    }

    async fn issue(
        &self,
        in_a: bool,
        title: &str,
        project: Option<u64>,
        milestone: Option<u64>,
        trashed: Option<&str>,
        archived: bool,
    ) -> laravel::Result<Issue> {
        let side = self.side(in_a);
        let mut issue = Issue::factory()
            .in_team(&side.team, side.state("Todo"), &side.user)
            .create()
            .title(title)
            .project_id(project)
            .project_milestone_id(milestone)
            .await?;
        update!(issue {
            deleted_at: trashed.map(at),
            archived_at: archived.then(|| at("2026-02-20T10:00:00Z")),
        })
        .await?;
        Ok(issue)
    }

    /// `@user.<who>` or `@label.<name>` of a request body, as the dump wrote them.
    fn resolve(&self, value: &Value) -> Value {
        match value.as_str() {
            Some(text) if text.starts_with("@user.") => json!(self.users[&text[6..]].id),
            Some(text) if text.starts_with("@user-text.") => json!(self.users[&text[11..]].id.to_string()),
            Some(text) if text.starts_with("@label.") => json!(self.labels[&text[7..]].id),
            _ => value.clone(),
        }
    }

    fn resolve_uri(&self, uri: &str) -> String {
        for (segment, prefix) in [("/members/", "@user."), ("/labels/", "@label.")] {
            let marker = format!("{segment}{prefix}");
            if let Some((head, name)) = uri.split_once(&marker) {
                let id = if prefix == "@user." {
                    self.users[name].id
                } else {
                    self.labels[name].id
                };
                return format!("{head}{segment}{id}");
            }
        }
        uri.to_owned()
    }
}

async fn milestone(project: &Project, name: &str, trashed: Option<&str>) -> laravel::Result<ProjectMilestone> {
    let mut milestone = create!(ProjectMilestone::factory() { project: project, name: name, sort_order: 0_u32 }).await?;
    if let Some(trashed) = trashed {
        update!(milestone { deleted_at: at(trashed) }).await?;
    }
    Ok(milestone)
}

async fn trash(project: &Project, deleted: &str) -> laravel::Result<()> {
    let mut project = project.clone();
    update!(project { deleted_at: at(deleted) }).await?;
    Ok(())
}

fn fixture() -> Vec<Value> {
    let path = format!(
        "{}/tests/fixtures/php/projects-lifecycle.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture exists")).expect("valid JSON")
}

async fn send(app: &Application, world: &World, case: &Value) -> TestResponse {
    app.travel_to(at(case["at"].as_str().unwrap()));
    let who = case["as"].as_str().unwrap();
    let uri = world.resolve_uri(case["uri"].as_str().unwrap());
    let request = match case["method"].as_str().unwrap() {
        "POST" => app.post(&uri),
        "DELETE" => app.delete(&uri),
        other => panic!("no {other}"),
    }
    .acting_as(&world.users[who])
    .from("/projects/crew");
    let request = match &case["body"] {
        Value::Null => request,
        Value::Array(items) if items.is_empty() => request.json(json!({})),
        Value::Object(body) => {
            let resolved: Map<String, Value> = body
                .iter()
                .map(|(key, value)| (key.clone(), world.resolve(value)))
                .collect();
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

/// An id inside a payload (`<id>`): PHP copies `user_id` as sent, a number or a text of digits.
fn blind(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| {
                    let is_id = key == "id" || key.ends_with("_id");
                    let digits = item.is_u64() || item.as_str().is_some_and(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()));
                    (key.clone(), if is_id && digits { json!("<id>") } else { blind(item) })
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

fn ts(at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |at| json!(at.to_string()))
}

async fn email(id: Option<u64>) -> laravel::Result<Value> {
    let Some(id) = id else { return Ok(Value::Null) };
    Ok(json!(User::find_or_fail(id).await?.email))
}

/// The dump's `$p33_snap`.
async fn snapshot(world: &World, slug: &str) -> laravel::Result<Value> {
    let id = world.ids[slug];
    let row = Project::query().filter(Project::id.eq(id)).first().await?;

    let mut issues = Vec::new();
    for issue in Issue::query()
        .filter(Issue::title.like(format!("{slug}:%")))
        .order_by(Issue::title)
        .get()
        .await?
    {
        let project = match issue.project_id {
            Some(project) => Project::query()
                .filter(Project::id.eq(project))
                .first()
                .await?
                .map(|row| json!(row.slug)),
            None => None,
        };
        let milestone = match issue.project_milestone_id {
            Some(milestone) => ProjectMilestone::query()
                .filter(ProjectMilestone::id.eq(milestone))
                .first()
                .await?
                .map(|row| json!(row.name)),
            None => None,
        };
        issues.push(json!({
            "title": issue.title,
            "project": project.unwrap_or(Value::Null),
            "milestone": milestone.unwrap_or(Value::Null),
            "archived": issue.archived_at.is_some(),
            "deleted_at": ts(issue.deleted_at),
            "updated_at": ts(issue.updated_at),
        }));
    }

    let mut milestones = Vec::new();
    for m in ProjectMilestone::query()
        .filter(ProjectMilestone::project_id.eq(id))
        .order_by(ProjectMilestone::id)
        .get()
        .await?
    {
        milestones.push(json!({ "name": m.name, "deleted_at": ts(m.deleted_at), "updated_at": ts(m.updated_at) }));
    }

    let mut activities = Vec::new();
    for a in ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(id))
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

    let mut members = Vec::new();
    for member in ProjectMember::query()
        .filter(ProjectMember::project_id.eq(id))
        .get()
        .await?
    {
        members.push((email(Some(member.user_id)).await?, member.role));
    }
    members.sort_by(|one, other| one.0.as_str().cmp(&other.0.as_str()));

    let mut labels = Vec::new();
    let mut label_link_times = Vec::new();
    for link in ProjectLabel::query()
        .filter(ProjectLabel::project_id.eq(id))
        .order_by(ProjectLabel::label_id)
        .get()
        .await?
    {
        labels.push(Label::find_or_fail(link.label_id).await?.name);
        label_link_times.push(json!([ts(link.created_at), ts(link.updated_at)]));
    }
    labels.sort();

    let mut teams = Vec::new();
    for link in ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(id))
        .get()
        .await?
    {
        teams.push(Team::find_or_fail(link.team_id).await?.key);
    }
    teams.sort();

    let mut resources: Vec<String> = ProjectResource::query()
        .filter(ProjectResource::project_id.eq(id))
        .get()
        .await?
        .into_iter()
        .map(|resource| resource.name)
        .collect();
    resources.sort();

    let media_of = if slug == "doomed" { world.resources.clone() } else { Vec::new() };
    Ok(json!({
        "slug": slug,
        "project": row.map(|row| json!({ "deleted_at": ts(row.deleted_at), "updated_at": ts(row.updated_at) })),
        "issues": issues,
        "milestones": milestones,
        "activities": activities,
        "members": members.into_iter().map(|(email, role)| json!([email, role])).collect::<Vec<_>>(),
        "labels": labels,
        "label_link_times": label_link_times,
        "teams": teams,
        "resources": resources,
        "plans": Plan::query().filter(Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::planable_id.eq(id)).count().await?,
        "media": Media::query().filter(Media::model_type.eq(PROJECT_RESOURCE_MEDIA) & Media::model_id.is_in(media_of)).count().await?,
        "initiative_links": InitiativeProject::query().filter(InitiativeProject::project_id.eq(id)).count().await?,
    }))
}

/// A row nothing changed keeps the seeding time, which may differ between the dump and the test.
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

/// Where the port deliberately answers otherwise. PHP's own answer stays pinned in the fixture.
enum Deviation {
    /// D26: a live project is not deleted for good; `404 "Project not found."`, nothing changes.
    LiveForceIsNotFound,
    /// D22: a label of another workspace is refused like an unknown id, nothing is written.
    ForeignLabelIsInvalid,
}

fn deviation(name: &str) -> Option<Deviation> {
    match name {
        "force_a_live_project_php_deletes_it" => Some(Deviation::LiveForceIsNotFound),
        "label_attach_label_of_another_workspace_is_a_403_in_php" => Some(Deviation::ForeignLabelIsInvalid),
        _ => None,
    }
}

/// The milestones the port brought back and PHP left in the trash: `(slug, name, when)`.
type RestoredMilestones = Vec<(&'static str, &'static str, String)>;

/// The rows PHP leaves that the port does not, and the rows PHP reaches that the port must not, as
/// overrides of PHP's snapshot of `case`.
fn adjust_expected(name: &str, before: &Value, expected: &mut Value, case_at: &str, restored: &mut RestoredMilestones) {
    match name {
        // D24: PHP's restore runs without the workspace scope and revives B's issue that carries this
        // project's id; the port leaves it as it was.
        "restore_takes_the_rows_of_the_one_second_window" => {
            let issues = expected["issues"].as_array_mut().unwrap();
            let b = issues
                .iter_mut()
                .find(|issue| issue["title"] == "windowed: B corrupt")
                .unwrap();
            assert_eq!(b["deleted_at"], Value::Null, "PHP revives B's issue");
            let was = before["issues"]
                .as_array()
                .unwrap()
                .iter()
                .find(|issue| issue["title"] == "windowed: B corrupt")
                .unwrap()
                .clone();
            *b = was;
            restored.push(("windowed", "Same instant", case_at.to_owned()));
        }
        "restore_brings_back_what_destroy_trashed" => {
            restored.push(("mobile", "Live milestone", case_at.to_owned()));
        }
        _ => {}
    }
    // PHP's restore filters its milestones with `SoftDeletes`' own `whereNull('deleted_at')` and the
    // window, so it never restores one: the milestones the destroy trashed stay in the trash (a PHP
    // bug). The port restores them with the issues (decision D24's door order: project, milestones,
    // issues), and they stay restored in every later snapshot.
    let slug = expected["slug"].as_str().unwrap().to_owned();
    // D27: the force delete also removes the project's plans and its resources' media rows, which PHP
    // leaves behind (in this and every later snapshot of the deleted project).
    if slug == "doomed" && expected["project"].is_null() {
        assert_eq!(expected["plans"], json!(1), "{name}: PHP leaves the plan");
        assert_eq!(expected["media"], json!(1), "{name}: PHP leaves the media row");
        expected["plans"] = json!(0);
        expected["media"] = json!(0);
    }
    for (of, milestone_name, at) in restored.iter() {
        if *of != slug {
            continue;
        }
        for milestone in expected["milestones"].as_array_mut().unwrap() {
            if milestone["name"] == *milestone_name {
                assert_ne!(milestone["deleted_at"], Value::Null, "PHP leaves it trashed");
                milestone["deleted_at"] = Value::Null;
                milestone["updated_at"] = json!(at);
            }
        }
    }
}

fn path_of(location: &str) -> String {
    match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]).to_owned(),
        None => location.to_owned(),
    }
}

fn assert_same_answer(name: &str, response: &TestResponse, case: &Value) {
    let status = case["status"].as_u64().unwrap();
    assert_eq!(u64::from(response.status().as_u16()), status, "{name}: status");
    if matches!(status, 302 | 303) {
        let expected = path_of(case["location"].as_str().unwrap());
        let location = path_of(response.header("location").unwrap_or_default());
        assert_eq!(location, expected, "{name}: where it redirects");
        return;
    }
    let expected = &case["response"];
    // An Inertia visit gets PHP's HTML error page: the status is the answer.
    if expected == "" {
        return;
    }
    let actual = response.json();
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

/// Everything the replayed requests can change, in both workspaces.
async fn all_rows() -> laravel::Result<Value> {
    Ok(json!({
        "projects": Project::query().order_by(Project::id).get().await?,
        "issues": Issue::query().order_by(Issue::id).get().await?,
        "milestones": ProjectMilestone::query().order_by(ProjectMilestone::id).get().await?,
        "activities": ProjectActivity::query().order_by(ProjectActivity::id).get().await?,
        "members": ProjectMember::query().order_by(ProjectMember::id).get().await?,
        "labels": ProjectLabel::query().order_by(ProjectLabel::id).get().await?,
        "teams": ProjectTeam::query().count().await?,
        "resources": ProjectResource::query().count().await?,
        "plans": Plan::query().count().await?,
        "media": Media::query().count().await?,
        "initiative_links": InitiativeProject::query().count().await?,
    }))
}

fn first_difference(path: &str, actual: &Value, expected: &Value) -> Option<String> {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => a
            .keys()
            .chain(e.keys().filter(|key| !a.contains_key(*key)))
            .find_map(|key| {
                first_difference(
                    &format!("{path}.{key}"),
                    a.get(key).unwrap_or(&Value::Null),
                    e.get(key).unwrap_or(&Value::Null),
                )
            }),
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
async fn the_project_lifecycle_routes_answer_and_write_like_php(app: Application) -> laravel::Result<()> {
    let _disk = laravel::storage::fake("public")?;
    let world = World::new(&app).await?;
    let mut restored = RestoredMilestones::new();

    for case in fixture() {
        let name = case["name"].as_str().unwrap();
        let slugs: Vec<String> = case["snapshots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|snap| snap["slug"].as_str().unwrap().to_owned())
            .collect();
        let mut before_snaps = Vec::new();
        for slug in &slugs {
            before_snaps.push(snapshot(&world, slug).await?);
        }
        let before = all_rows().await?;
        let response = send(&app, &world, &case).await;
        let status = case["status"].as_u64().unwrap();

        match deviation(name) {
            Some(Deviation::LiveForceIsNotFound) => {
                assert_eq!(status, 302, "{name}: PHP deletes the live project");
                assert_eq!(response.status().as_u16(), 404, "{name}");
                assert_eq!(response.json()["message"], "Project not found.", "{name}");
                assert_eq!(all_rows().await?, before, "{name}: nothing changes");
                continue;
            }
            Some(Deviation::ForeignLabelIsInvalid) => {
                assert_eq!(status, 403, "{name}: PHP's answer");
                assert_eq!(response.status().as_u16(), 422, "{name}");
                assert_eq!(
                    response.json()["errors"]["label_id"][0],
                    "The selected label id is invalid.",
                    "{name}"
                );
                assert_eq!(all_rows().await?, before, "{name}: nothing changes");
                continue;
            }
            None => {}
        }

        assert_same_answer(name, &response, &case);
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
        if !matches!(status, 302 | 303) || case["errors"].is_object() {
            assert_eq!(all_rows().await?, before, "{name}: a refused request writes nothing");
        }
        for (index, expected) in case["snapshots"].as_array().unwrap().iter().enumerate() {
            let slug = expected["slug"].as_str().unwrap();
            let mut actual = snapshot(&world, slug).await?;
            let mut expected = expected.clone();
            // PHP's `syncWithoutDetaching()` leaves the link's timestamps NULL; the port stamps them.
            let links = expected["label_link_times"].as_array().expect("recorded");
            assert!(
                links.iter().all(|pair| pair == &json!([null, null])),
                "{name}: PHP's label link timestamps"
            );
            expected.as_object_mut().unwrap().remove("label_link_times");
            actual.as_object_mut().unwrap().remove("label_link_times");
            adjust_expected(
                name,
                &before_snaps[index],
                &mut expected,
                case["at"].as_str().unwrap(),
                &mut restored,
            );
            without_seeding_times(&mut actual);
            without_seeding_times(&mut expected);
            if let Some(difference) = first_difference("", &actual, &expected) {
                panic!("{name}: the rows afterwards differ from PHP's at {difference}");
            }
        }
    }
    Ok(())
}

// ---- Beyond PHP's fixture ----

use support::two_workspaces;

async fn file_resource(project: &Project, name: &str) -> laravel::Result<(ProjectResource, Media)> {
    let resource = create!(ProjectResource::factory() {
        project_id: project.id,
        kind: "file",
        name: name,
        url: None::<String>,
    })
    .await?;
    let media = create!(Media::factory() {
        model_type: PROJECT_RESOURCE_MEDIA,
        model_id: resource.id,
        name: name,
        file_name: format!("{name}.pdf"),
    })
    .await?;
    Ok((resource, media))
}

/// The force delete names the resources of a project in the trash on purpose: `delete_media_of` must
/// find their media rows although the door's plain query hides rows under a trashed parent.
#[laravel::test]
async fn delete_media_of_reaches_the_media_of_a_resource_under_a_trashed_project(app: Application) -> laravel::Result<()> {
    use app::modules::media::files::delete_media_of;
    let (a, b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "doomed" }).await?;
    let (resource, media) = file_resource(&project, "spec").await?;
    let foreign = create!(Project::factory() { workspace: &b.workspace, slug: "foreign" }).await?;
    let (_, foreign_media) = file_resource(&foreign, "secret").await?;
    trash(&project, "2026-03-01T08:00:00Z").await?;

    let ws = a.door().await?;
    let deleted = delete_media_of(&ws, &resource).await?;
    assert_eq!(deleted.iter().map(|row| row.id).collect::<Vec<_>>(), vec![media.id]);
    assert!(Media::query().filter(Media::id.eq(media.id)).first().await?.is_none());
    assert!(Media::query().filter(Media::id.eq(foreign_media.id)).first().await?.is_some());
    Ok(())
}
