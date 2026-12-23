//! Task 3.3: the destructive and membership writes of a project (`DELETE /projects/{slug}`, `POST
//! /projects/{slug}/restore`, `DELETE /projects/{slug}/force`, `POST|DELETE /projects/{slug}/members`,
//! `POST|DELETE /projects/{slug}/labels`), replayed against what the PHP app answered and left behind
//! (`projects-lifecycle.json`, from `tools/reference/sections/p3-3-projects-lifecycle.php`). The dump
//! ran on its own world, rebuilt here by [`World::new`]; a snapshot reads a project's rows by the id it
//! had when the world was built, so it still sees what a force delete left behind.

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::graphs::models::{
    Graph, GraphEdge, GraphNode, GraphReference, OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT,
};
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
        world
            .issue(true, "mobile: live", Some(mobile.id), Some(live.id), None, false)
            .await?;
        world
            .issue(true, "mobile: archived", Some(mobile.id), None, None, true)
            .await?;
        world
            .issue(
                true,
                "mobile: trashed earlier",
                Some(mobile.id),
                None,
                Some("2026-03-01T08:00:00Z"),
                false,
            )
            .await?;
        world
            .issue(false, "mobile: B corrupt", Some(mobile.id), None, None, false)
            .await?;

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
            world
                .issue(true, title, Some(windowed.id), None, Some(deleted), false)
                .await?;
        }
        world
            .issue(true, "windowed: archived", Some(windowed.id), None, Some(w), true)
            .await?;
        world
            .issue(false, "windowed: B corrupt", Some(windowed.id), None, Some(w), false)
            .await?;
        trash(&windowed, w).await?;

        // doomed: trashed, with everything a force delete reaches.
        let dw = "2026-03-01T08:45:00Z";
        let doomed = world.project(true, "doomed").await?;
        let dm = milestone(&doomed, "Doomed milestone", Some(dw)).await?;
        world
            .issue(
                true,
                "doomed: with milestone",
                Some(doomed.id),
                Some(dm.id),
                Some(dw),
                false,
            )
            .await?;
        world
            .issue(
                true,
                "doomed: trashed earlier",
                Some(doomed.id),
                None,
                Some("2026-03-01T08:00:00Z"),
                false,
            )
            .await?;
        create!(ProjectMember::factory() { project_id: doomed.id, user_id: world.users["cleo"].id, role: "lead" })
            .await?;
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
        let roadmap =
            create!(Initiative::factory() { workspace_id: world.a.workspace.id, name: "Roadmap", slug: "roadmap" })
                .await?;
        create!(InitiativeProject::factory() { initiative_id: roadmap.id, project_id: doomed.id }).await?;
        trash(&doomed, dw).await?;

        // standing: live, for the force delete PHP allows on a live project (D26).
        let standing = world.project(true, "standing").await?;
        world
            .issue(true, "standing: live", Some(standing.id), None, None, false)
            .await?;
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
        update!(rollout {
            slug: "p33-rollout".to_owned()
        })
        .await?;
        world
            .b
            .door()
            .await?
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
    let mut milestone =
        create!(ProjectMilestone::factory() { project: project, name: name, sort_order: 0_u32 }).await?;
    if let Some(trashed) = trashed {
        update!(milestone {
            deleted_at: at(trashed)
        })
        .await?;
    }
    Ok(milestone)
}

async fn trash(project: &Project, deleted: &str) -> laravel::Result<()> {
    let mut project = project.clone();
    update!(project {
        deleted_at: at(deleted)
    })
    .await?;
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
                    let digits = item.is_u64()
                        || item
                            .as_str()
                            .is_some_and(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()));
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

    let media_of = if slug == "doomed" {
        world.resources.clone()
    } else {
        Vec::new()
    };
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
    /// D23 as ruled: a user who exists but is not a member of the workspace is refused like an id
    /// nobody has (PHP: 403 "User is not a member of this workspace.", which tells that the id exists).
    NonMemberIsInvalid,
    /// A guest neither trashes nor restores a project (the fork's `WorkspaceRole`).
    GuestIsForbidden,
}

fn deviation(name: &str) -> Option<Deviation> {
    match name {
        "force_a_live_project_php_deletes_it" => Some(Deviation::LiveForceIsNotFound),
        "destroy_as_guest" | "restore_as_guest" => Some(Deviation::GuestIsForbidden),
        "label_attach_label_of_another_workspace_is_a_403_in_php" => Some(Deviation::ForeignLabelIsInvalid),
        "member_add_existing_user_not_a_member"
        | "member_add_user_of_another_workspace"
        | "member_add_inertia_not_a_member" => Some(Deviation::NonMemberIsInvalid),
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
            Some(Deviation::NonMemberIsInvalid) => {
                assert_eq!(status, 403, "{name}: PHP's answer");
                let invalid = json!({ "user_id": ["The selected user id is invalid."] });
                if case["inertia"].as_bool().unwrap() {
                    assert_eq!(response.status().as_u16(), 302, "{name}");
                    let flashed = response
                        .session("errors")
                        .map_or(Value::Null, |bags| bags["default"].clone());
                    assert_eq!(flashed, invalid, "{name}");
                } else {
                    assert_eq!(response.status().as_u16(), 422, "{name}");
                    assert_eq!(response.json()["errors"], invalid, "{name}");
                }
                assert_eq!(all_rows().await?, before, "{name}: nothing changes");
                continue;
            }
            Some(Deviation::GuestIsForbidden) => {
                assert_eq!(status, 302, "{name}: PHP lets a guest");
                assert_eq!(response.status().as_u16(), 403, "{name}");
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
async fn delete_media_of_reaches_the_media_of_a_resource_under_a_trashed_project(
    app: Application,
) -> laravel::Result<()> {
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
    assert!(
        Media::query()
            .filter(Media::id.eq(foreign_media.id))
            .first()
            .await?
            .is_some()
    );
    Ok(())
}

use support::WsFixture;

async fn issue_in(ws: &WsFixture, title: &str, project: Option<u64>, milestone: Option<u64>) -> laravel::Result<Issue> {
    Issue::factory()
        .in_team(&ws.team, &ws.states[1], &ws.user)
        .create()
        .title(title)
        .project_id(project)
        .project_milestone_id(milestone)
        .await
}

async fn issue_row(id: u64) -> laravel::Result<Issue> {
    Ok(Issue::query()
        .filter(Issue::id.eq(id))
        .first()
        .await?
        .expect("the issue"))
}

async fn project_row(id: u64) -> laravel::Result<Option<Project>> {
    Project::query().filter(Project::id.eq(id)).first().await
}

/// Every row of `project` and of what hangs from it, for a before/after comparison.
async fn rows_of(project: u64) -> laravel::Result<Value> {
    let resources: Vec<u64> = ProjectResource::query()
        .filter(ProjectResource::project_id.eq(project))
        .pluck(ProjectResource::id)
        .await?;
    Ok(json!({
        "project": project_row(project).await?,
        "issues": Issue::query().filter(Issue::project_id.eq(project)).order_by(Issue::id).get().await?,
        "milestones": ProjectMilestone::query().filter(ProjectMilestone::project_id.eq(project)).order_by(ProjectMilestone::id).get().await?,
        "activities": ProjectActivity::query().filter(ProjectActivity::project_id.eq(project)).count().await?,
        "members": ProjectMember::query().filter(ProjectMember::project_id.eq(project)).count().await?,
        "labels": ProjectLabel::query().filter(ProjectLabel::project_id.eq(project)).count().await?,
        "resources": resources.len(),
        "media": Media::query().filter(Media::model_type.eq(PROJECT_RESOURCE_MEDIA) & Media::model_id.is_in(resources)).count().await?,
        "plans": Plan::query().filter(Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::planable_id.eq(project)).count().await?,
    }))
}

/// One project with a live, an archived and an earlier-trashed issue, two milestones (one trashed
/// earlier), and around it: another project of the same workspace and an issue of B carrying this
/// project's id (a corrupt row).
struct Cascade {
    project: Project,
    other: Project,
    live: Issue,
    archived: Issue,
    earlier: Issue,
    milestone: ProjectMilestone,
    earlier_milestone: ProjectMilestone,
    other_issue: Issue,
    foreign: Issue,
}

async fn cascade(a: &WsFixture, b: &WsFixture) -> laravel::Result<Cascade> {
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "mobile" }).await?;
    let other = create!(Project::factory() { workspace: &a.workspace, slug: "other" }).await?;
    let milestone = milestone(&project, "Live", None).await?;
    let earlier_milestone = milestone_trashed_at(&project, "Earlier", "2026-01-01T08:00:00Z").await?;
    let live = issue_in(a, "live", Some(project.id), Some(milestone.id)).await?;
    let mut archived = issue_in(a, "archived", Some(project.id), None).await?;
    update!(archived {
        archived_at: at("2026-01-02T08:00:00Z")
    })
    .await?;
    let mut earlier = issue_in(a, "earlier", Some(project.id), None).await?;
    update!(earlier {
        deleted_at: at("2026-01-01T08:00:00Z")
    })
    .await?;
    let other_issue = issue_in(a, "other", Some(other.id), None).await?;
    let foreign = issue_in(b, "foreign", Some(project.id), None).await?;
    Ok(Cascade {
        project,
        other,
        live,
        archived,
        earlier,
        milestone,
        earlier_milestone,
        other_issue,
        foreign,
    })
}

async fn milestone_trashed_at(project: &Project, name: &str, deleted: &str) -> laravel::Result<ProjectMilestone> {
    milestone(project, name, Some(deleted)).await
}

#[laravel::test]
async fn the_trash_stamps_one_instant_and_the_restore_takes_back_exactly_that(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let world = cascade(&a, &b).await?;
    let other_before = rows_of(world.other.id).await?;
    let foreign_before = json!(issue_row(world.foreign.id).await?);

    app.travel_to(at("2026-03-01T10:00:00Z"));
    let response = app.delete("/projects/mobile").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(response.header("location"), Some("/projects"));

    let trashed = project_row(world.project.id).await?.unwrap();
    let instant = trashed.deleted_at.expect("trashed");
    assert_eq!(instant, at("2026-03-01T10:00:00Z"));
    assert_eq!(trashed.updated_at, Some(instant));
    for issue in [&world.live, &world.archived] {
        let row = issue_row(issue.id).await?;
        assert_eq!(row.deleted_at, Some(instant), "{}", row.title);
        assert_eq!(row.updated_at, Some(instant), "{}", row.title);
    }
    assert_eq!(
        issue_row(world.earlier.id).await?.deleted_at,
        world.earlier.deleted_at.or(Some(at("2026-01-01T08:00:00Z")))
    );
    let milestones: HashMap<u64, ProjectMilestone> = ProjectMilestone::query()
        .filter(ProjectMilestone::project_id.eq(world.project.id))
        .get()
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    assert_eq!(milestones[&world.milestone.id].deleted_at, Some(instant));
    assert_eq!(
        milestones[&world.earlier_milestone.id].deleted_at,
        Some(at("2026-01-01T08:00:00Z"))
    );
    let activity = ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(world.project.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(
        (activity.kind.as_str(), activity.occurred_at, activity.payload),
        ("trashed", instant, None)
    );
    // Only this project's rows of this workspace.
    assert_eq!(rows_of(world.other.id).await?, other_before);
    assert_eq!(json!(issue_row(world.foreign.id).await?), foreign_before);
    assert_eq!(issue_row(world.other_issue.id).await?.deleted_at, None);

    // B's corrupt issue trashed in the same second, by itself: the restore must not revive it.
    let mut foreign = issue_row(world.foreign.id).await?;
    update!(foreign { deleted_at: instant }).await?;
    let foreign_trashed = json!(issue_row(world.foreign.id).await?);

    app.travel_to(at("2026-03-01T11:00:00Z"));
    let response = app.post("/projects/mobile/restore").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(response.header("location"), Some("/projects/mobile"));
    assert_eq!(project_row(world.project.id).await?.unwrap().deleted_at, None);
    for issue in [&world.live, &world.archived] {
        assert_eq!(issue_row(issue.id).await?.deleted_at, None);
    }
    assert_eq!(
        issue_row(world.earlier.id).await?.deleted_at,
        Some(at("2026-01-01T08:00:00Z")),
        "trashed earlier: stays"
    );
    let milestones: HashMap<u64, ProjectMilestone> = ProjectMilestone::query()
        .filter(ProjectMilestone::project_id.eq(world.project.id))
        .get()
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    assert_eq!(
        milestones[&world.milestone.id].deleted_at, None,
        "the milestone of the trash comes back"
    );
    assert_eq!(
        milestones[&world.earlier_milestone.id].deleted_at,
        Some(at("2026-01-01T08:00:00Z"))
    );
    assert_eq!(
        json!(issue_row(world.foreign.id).await?),
        foreign_trashed,
        "B's issue stays as it was"
    );
    assert_eq!(rows_of(world.other.id).await?, other_before);
    Ok(())
}

#[laravel::test]
async fn the_window_is_one_second_either_side_of_the_project(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "edges" }).await?;
    let mut rows = Vec::new();
    for (title, deleted, back) in [
        ("w0", "2026-03-01T08:30:00Z", true),
        ("wplus1", "2026-03-01T08:30:01Z", true),
        ("wminus1", "2026-03-01T08:29:59Z", true),
        ("wplus2", "2026-03-01T08:30:02Z", false),
        ("wminus2", "2026-03-01T08:29:58Z", false),
    ] {
        let mut issue = issue_in(&a, title, Some(project.id), None).await?;
        update!(issue {
            deleted_at: at(deleted)
        })
        .await?;
        rows.push((issue.id, title, back));
    }
    let plus_one = milestone(&project, "m+1", Some("2026-03-01T08:30:01Z")).await?;
    let plus_two = milestone(&project, "m+2", Some("2026-03-01T08:30:02Z")).await?;
    trash(&project, "2026-03-01T08:30:00Z").await?;

    let response = app.post("/projects/edges/restore").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    for (id, title, back) in rows {
        assert_eq!(issue_row(id).await?.deleted_at.is_none(), back, "{title}");
    }
    let milestone_back = |id: u64| async move {
        ProjectMilestone::query()
            .filter(ProjectMilestone::id.eq(id))
            .first()
            .await
            .map(|row| row.unwrap().deleted_at.is_none())
    };
    assert!(milestone_back(plus_one.id).await?);
    assert!(!milestone_back(plus_two.id).await?);
    Ok(())
}

#[laravel::test]
async fn the_force_delete_takes_plans_media_and_files_and_releases_the_issues(app: Application) -> laravel::Result<()> {
    use app::modules::media::files::path_of;
    let disk = laravel::storage::fake("public")?;
    let (a, b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let world = cascade(&a, &b).await?;
    // B's corrupt issue would make the door refuse the delete (it cannot change another workspace's
    // row through the foreign key): that refusal has its own test; here the project is clean.
    let mut foreign = issue_row(world.foreign.id).await?;
    update!(foreign {
        project_id: None::<u64>
    })
    .await?;

    let (_, media) = file_resource(&world.project, "spec").await?;
    disk.put(&path_of(&media), "spec").await?;
    let (_, kept_media) = file_resource(&world.other, "kept").await?;
    disk.put(&path_of(&kept_media), "kept").await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace, slug: "b-project" }).await?;
    let (_, b_media) = file_resource(&b_project, "b-file").await?;
    disk.put(&path_of(&b_media), "B's").await?;
    create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: world.project.id, format: "md", content: "x" }).await?;
    create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: world.other.id, format: "md", content: "y" }).await?;
    create!(ProjectMember::factory() { project_id: world.project.id, user_id: a.user.id }).await?;
    let label = create!(Label::factory() { team: &a.team, name: "keep" }).await?;
    ws.pivot(ProjectLabel::project_id, world.project.id, ProjectLabel::label_id)
        .attach(&[label.id])
        .await?;
    let initiative = create!(Initiative::factory() { workspace_id: a.workspace.id }).await?;
    create!(InitiativeProject::factory() { initiative_id: initiative.id, project_id: world.project.id }).await?;
    let other_before = rows_of(world.other.id).await?;
    let b_before = rows_of(b_project.id).await?;

    let response = app.delete("/projects/mobile").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    let response = app.delete("/projects/mobile/force").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(response.header("location"), Some("/trash"));

    let after = rows_of(world.project.id).await?;
    assert_eq!(after["project"], Value::Null);
    for key in ["milestones", "issues"] {
        assert_eq!(after[key], json!([]), "{key}");
    }
    for key in ["activities", "members", "labels", "resources", "media", "plans"] {
        assert_eq!(after[key], json!(0), "{key}");
    }
    assert!(!disk.exists(&path_of(&media)).await?, "the project's file is gone");
    assert!(
        disk.exists(&path_of(&kept_media)).await?,
        "another project's file stays"
    );
    assert!(disk.exists(&path_of(&b_media)).await?, "B's file stays");
    assert_eq!(
        InitiativeProject::query()
            .filter(InitiativeProject::project_id.eq(world.project.id))
            .count()
            .await?,
        0
    );
    assert!(
        Label::query().filter(Label::id.eq(label.id)).first().await?.is_some(),
        "the label itself stays"
    );
    // D45: the issues stay trashed, released from the project and its milestone by the foreign keys.
    for issue in [&world.live, &world.archived, &world.earlier] {
        let row = issue_row(issue.id).await?;
        assert_eq!(
            (row.project_id, row.project_milestone_id),
            (None, None),
            "{}",
            row.title
        );
        assert!(row.deleted_at.is_some(), "{}", row.title);
    }
    assert_eq!(rows_of(world.other.id).await?, other_before);
    assert_eq!(rows_of(b_project.id).await?, b_before);
    Ok(())
}

#[laravel::test]
async fn a_live_project_is_not_force_deleted(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let world = cascade(&a, &b).await?;
    create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: world.project.id, format: "md", content: "x" }).await?;
    let before = rows_of(world.project.id).await?;
    let response = app
        .delete("/projects/mobile/force")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .await;
    assert_eq!(response.status().as_u16(), 404);
    assert_eq!(response.json()["message"], "Project not found.");
    assert_eq!(rows_of(world.project.id).await?, before);
    Ok(())
}

/// The schema would null `project_id` on B's corrupt issue: the door refuses to reach into another
/// workspace, so the whole delete is refused and nothing (rows, files) goes.
#[laravel::test]
async fn a_force_delete_that_would_reach_another_workspace_is_refused_whole(app: Application) -> laravel::Result<()> {
    use app::modules::media::files::path_of;
    let disk = laravel::storage::fake("public")?;
    let (a, b) = two_workspaces(&app).await?;
    let world = cascade(&a, &b).await?;
    let (_, media) = file_resource(&world.project, "spec").await?;
    disk.put(&path_of(&media), "spec").await?;
    create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: world.project.id, format: "md", content: "x" }).await?;
    trash(&world.project, "2026-03-01T08:00:00Z").await?;
    let before = rows_of(world.project.id).await?;
    let foreign = json!(issue_row(world.foreign.id).await?);

    let response = app
        .delete("/projects/mobile/force")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .await;
    assert!(response.status().is_client_error(), "{}", response.status());
    assert_eq!(rows_of(world.project.id).await?, before);
    assert_eq!(json!(issue_row(world.foreign.id).await?), foreign);
    assert!(disk.exists(&path_of(&media)).await?, "the file stays with its row");
    Ok(())
}

// ---- Phase 4 task 0 (D68) ----

/// A graph of `owner_type`/`owner_id` stamped in `workspace`, with one reference and one edge to
/// `nodes`.
async fn graph_with_rows(workspace: u64, owner_type: &str, owner_id: u64, nodes: [u64; 2]) -> laravel::Result<Graph> {
    let graph =
        create!(Graph::factory() { workspace_id: workspace, owner_type: owner_type, owner_id: owner_id }).await?;
    create!(GraphReference::factory() { graph_id: graph.id, graph_node_id: nodes[0] }).await?;
    create!(GraphEdge::factory() { graph_id: graph.id, source_node_id: nodes[0], target_node_id: nodes[1] }).await?;
    Ok(graph)
}

async fn graph_exists(id: u64) -> laravel::Result<bool> {
    Ok(Graph::query().filter(Graph::id.eq(id)).first().await?.is_some())
}

async fn graph_rows(id: u64) -> laravel::Result<(u64, u64)> {
    Ok((
        GraphReference::query()
            .filter(GraphReference::graph_id.eq(id))
            .count()
            .await?,
        GraphEdge::query().filter(GraphEdge::graph_id.eq(id)).count().await?,
    ))
}

/// D68 (deviation): the force delete takes the graphs of the project and of its milestones (a
/// trashed one too), with their references and edges; the graphs of its issues (released, not
/// deleted), every node and B's graphs stay, among them B's graph of an issue whose id is the
/// project's (another owner type) and a graph of A's other project.
#[laravel::test]
async fn the_force_delete_takes_the_graphs_of_the_project_and_its_milestones(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let world = cascade(&a, &b).await?;
    let mut foreign = issue_row(world.foreign.id).await?;
    update!(foreign {
        project_id: None::<u64>
    })
    .await?;
    let nodes = [
        create!(GraphNode::factory() { workspace_id: a.workspace.id }).await?.id,
        create!(GraphNode::factory() { workspace_id: a.workspace.id }).await?.id,
    ];
    let b_nodes = [
        create!(GraphNode::factory() { workspace_id: b.workspace.id }).await?.id,
        create!(GraphNode::factory() { workspace_id: b.workspace.id }).await?.id,
    ];
    let ws_id = a.workspace.id;
    let gone = [
        graph_with_rows(ws_id, OWNER_PROJECT, world.project.id, nodes).await?,
        graph_with_rows(ws_id, OWNER_MILESTONE, world.milestone.id, nodes).await?,
        graph_with_rows(ws_id, OWNER_MILESTONE, world.earlier_milestone.id, nodes).await?,
    ];
    let kept = [
        graph_with_rows(ws_id, OWNER_ISSUE, world.live.id, nodes).await?,
        graph_with_rows(ws_id, OWNER_ISSUE, world.earlier.id, nodes).await?,
        graph_with_rows(ws_id, OWNER_PROJECT, world.other.id, nodes).await?,
        graph_with_rows(b.workspace.id, OWNER_ISSUE, world.project.id, b_nodes).await?,
        // Review m4: A's graph of an issue whose id is the project's (ids of different tables may
        // coincide): only `owner_type` tells it from the project's graph.
        graph_with_rows(ws_id, OWNER_ISSUE, world.project.id, nodes).await?,
    ];

    let response = app.delete("/projects/mobile").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    let response = app.delete("/projects/mobile/force").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    assert!(project_row(world.project.id).await?.is_none(), "the project is gone");

    for graph in &gone {
        assert!(
            !graph_exists(graph.id).await?,
            "{} {}",
            graph.owner_type,
            graph.owner_id
        );
        assert_eq!(graph_rows(graph.id).await?, (0, 0), "its references and edges");
    }
    for graph in &kept {
        assert!(graph_exists(graph.id).await?, "{} {}", graph.owner_type, graph.owner_id);
        assert_eq!(graph_rows(graph.id).await?, (1, 1));
    }
    let node_count = GraphNode::query()
        .filter(GraphNode::id.is_in(nodes.into_iter().chain(b_nodes).collect::<Vec<_>>()))
        .count()
        .await?;
    assert_eq!(node_count, 4, "nodes stay");
    Ok(())
}

/// A graph of B naming A's project as its owner (a corrupt copy) is out of A's reach, so A's force
/// delete is refused whole (`PolymorphicDependants`): one transaction, so A's own graphs, deleted
/// before the refusal, are back, and nothing else went.
#[laravel::test]
async fn a_graph_of_another_workspace_naming_the_project_refuses_the_force_delete_whole(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let world = cascade(&a, &b).await?;
    let mut foreign = issue_row(world.foreign.id).await?;
    update!(foreign {
        project_id: None::<u64>
    })
    .await?;
    let nodes = [
        create!(GraphNode::factory() { workspace_id: a.workspace.id }).await?.id,
        create!(GraphNode::factory() { workspace_id: a.workspace.id }).await?.id,
    ];
    let b_nodes = [
        create!(GraphNode::factory() { workspace_id: b.workspace.id }).await?.id,
        create!(GraphNode::factory() { workspace_id: b.workspace.id }).await?.id,
    ];
    let own = graph_with_rows(a.workspace.id, OWNER_PROJECT, world.project.id, nodes).await?;
    let milestone_graph = graph_with_rows(a.workspace.id, OWNER_MILESTONE, world.milestone.id, nodes).await?;
    let corrupt = graph_with_rows(b.workspace.id, OWNER_PROJECT, world.project.id, b_nodes).await?;
    trash(&world.project, "2026-03-01T08:00:00Z").await?;
    let before = rows_of(world.project.id).await?;

    let response = app
        .delete("/projects/mobile/force")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .await;
    assert_eq!(response.status().as_u16(), 403);
    assert_eq!(rows_of(world.project.id).await?, before);
    for graph in [&own, &milestone_graph, &corrupt] {
        assert!(graph_exists(graph.id).await?, "{}", graph.id);
        assert_eq!(graph_rows(graph.id).await?, (1, 1));
    }
    Ok(())
}

// ---- end Phase 4 task 0 ----

#[laravel::test]
async fn adding_one_member_twice_makes_one_row_and_one_activity(app: Application) -> laravel::Result<()> {
    use app::modules::projects::members::add_member;
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "crew" }).await?;
    let (first, second) = tokio::join!(
        add_member(&ws, &project, a.user.id, "lead"),
        add_member(&ws, &project, a.user.id, "contributor")
    );
    assert_eq!([first?, second?].iter().filter(|made| **made).count(), 1);
    assert_eq!(
        ProjectMember::query()
            .filter(ProjectMember::project_id.eq(project.id))
            .count()
            .await?,
        1
    );
    let kinds: Vec<String> = ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(project.id))
        .pluck(ProjectActivity::kind)
        .await?;
    assert_eq!(kinds, ["member_added"]);
    Ok(())
}

#[laravel::test]
async fn each_role_may_call_its_lifecycle_routes(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let label = create!(Label::factory() { team: &a.team, name: "roles" }).await?;
    for role in ["owner", "admin", "member", "guest"] {
        let user = if role == "owner" {
            a.user.clone()
        } else {
            let user = User::factory().create().await?;
            join(&a.workspace, &user, role).await?;
            user
        };
        let slug = format!("by-{role}");
        let project = create!(Project::factory() { workspace: &a.workspace, slug: &slug }).await?;
        a.door()
            .await?
            .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[a.team.id])
            .await?;
        let requests = [
            (
                "member add",
                app.post(format!("/projects/{slug}/members"))
                    .json(json!({ "user_id": user.id })),
            ),
            (
                "member remove",
                app.delete(format!("/projects/{slug}/members/{}", user.id)),
            ),
            (
                "label attach",
                app.post(format!("/projects/{slug}/labels"))
                    .json(json!({ "label_id": label.id })),
            ),
            (
                "label detach",
                app.delete(format!("/projects/{slug}/labels/{}", label.id)),
            ),
            ("destroy", app.delete(format!("/projects/{slug}"))),
            ("restore", app.post(format!("/projects/{slug}/restore"))),
            ("destroy again", app.delete(format!("/projects/{slug}"))),
            ("force", app.delete(format!("/projects/{slug}/force"))),
        ];
        for (what, request) in requests {
            let response = request.acting_as(&user).from(&format!("/projects/{slug}")).await;
            let allowed = match what {
                "force" => matches!(role, "owner" | "admin"),
                "destroy" | "restore" | "destroy again" => role != "guest",
                _ => true,
            };
            let expected = if allowed { 302 } else { 403 };
            assert_eq!(response.status().as_u16(), expected, "{role}: {what}");
        }
        assert_eq!(
            project_row(project.id).await?.is_none(),
            matches!(role, "owner" | "admin"),
            "{role}: deleted for good"
        );
    }
    Ok(())
}

/// A link to another workspace's label (a corrupt row): detaching it records the id with no name and
/// no colour, never B's.
#[laravel::test]
async fn detaching_a_corrupt_link_to_another_workspaces_label_records_no_name(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "crew" }).await?;
    let foreign = create!(Label::factory() { team: &b.team, name: "b-secret", color: "#123456" }).await?;
    // Written past the door on purpose: the row the port must cope with.
    laravel::db::table("project_labels")
        .insert(
            laravel::db::Values::new()
                .set("project_id", project.id)
                .set("label_id", foreign.id),
        )
        .await?;

    let response = app
        .delete(format!("/projects/crew/labels/{}", foreign.id))
        .acting_as(&a.user)
        .from("/projects/crew")
        .await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(
        ProjectLabel::query()
            .filter(ProjectLabel::project_id.eq(project.id))
            .count()
            .await?,
        0
    );
    let activity = ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(project.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(activity.kind, "label_removed");
    assert_eq!(
        activity.payload,
        Some(json!({ "label_id": foreign.id, "label_name": null, "label_color": null }))
    );
    assert!(Label::query().filter(Label::id.eq(foreign.id)).first().await?.is_some());
    Ok(())
}

// ---- Fix round 1 ----

/// M3: the rule that a label must be on one of the project's teams (D51) is `attach_label`'s, checked
/// under the project's lock, so the MCP tools get it too.
#[laravel::test]
async fn attach_label_refuses_a_label_off_the_projects_teams(app: Application) -> laravel::Result<()> {
    use app::modules::projects::labels::{LabelAttach, attach_label};
    let (a, b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "crew" }).await?;
    let other_team = create!(Team::factory() { workspace: &a.workspace, key: "DES" }).await?;
    let off = create!(Label::factory() { team: &other_team, name: "off" }).await?;
    let refused = attach_label(&ws, &project, off.id).await;
    assert_eq!(
        ProjectLabel::query()
            .filter(ProjectLabel::project_id.eq(project.id))
            .count()
            .await?,
        0,
        "a label off the project's teams is not attached: {}",
        refused.is_ok()
    );
    assert_eq!(
        ProjectActivity::query()
            .filter(ProjectActivity::project_id.eq(project.id))
            .count()
            .await?,
        0
    );
    assert_eq!(refused?, LabelAttach::NotOnProjectTeams);
    // Another workspace's label is a label nobody has (D22).
    let foreign = create!(Label::factory() { team: &b.team, name: "theirs" }).await?;
    assert_eq!(
        attach_label(&ws, &project, foreign.id).await?,
        LabelAttach::UnknownLabel
    );
    // On the project's team: attached once.
    ws.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    let on = create!(Label::factory() { team: &a.team, name: "on" }).await?;
    assert_eq!(attach_label(&ws, &project, on.id).await?, LabelAttach::Attached);
    assert_eq!(attach_label(&ws, &project, on.id).await?, LabelAttach::AlreadyAttached);
    Ok(())
}

/// M2: a write that meets a project trashed since the handler read it answers like PHP's lookup
/// (404 "Project not found."), not the door's 403.
#[laravel::test]
async fn a_write_on_a_project_trashed_meanwhile_is_not_found(app: Application) -> laravel::Result<()> {
    use app::modules::projects::labels::detach_label;
    use app::modules::projects::lifecycle::trash_project;
    use app::modules::projects::members::{add_member, remove_member};
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "raced" }).await?;
    // Read before the trash, like a handler that resolved the slug a moment earlier.
    let stale = project.clone();
    trash_project(&ws, &project).await?;

    let status = |result: laravel::Result<()>| result.err().map(|error| error.status().as_u16());
    assert_eq!(status(trash_project(&ws, &stale).await), Some(404), "trash again");
    assert_eq!(
        status(add_member(&ws, &stale, a.user.id, "lead").await.map(|_| ())),
        Some(404),
        "member add"
    );
    assert_eq!(
        status(remove_member(&ws, &stale, a.user.id).await.map(|_| ())),
        Some(404),
        "member remove"
    );
    assert_eq!(
        status(detach_label(&ws, &stale, 1).await.map(|_| ())),
        Some(404),
        "label detach"
    );
    Ok(())
}

/// Task 3.12 review r2: the shared project writes take `lookup::lock_project` themselves, so a project
/// trashed after the caller read it is `404 Project not found.` for the web and the tools alike, not
/// the door's `403` of a plain `ws.lock`. The real-server probe `project_writes_behind_a_trash_answer_not_found`
/// shows the race; this pins the answer in the ordinary suite with a project read before a committed trash.
#[laravel::test]
async fn the_shared_project_writes_answer_not_found_for_a_project_trashed_since_read(
    app: Application,
) -> laravel::Result<()> {
    use app::modules::projects::lifecycle::trash_project;
    use app::modules::projects::milestones::{
        MilestoneEdit, MilestoneOrder, NewMilestoneInput, add_milestone, save_milestone_edit,
    };
    use app::modules::projects::write::{CompletionRule, ProjectEdit, save_project_edit};
    use laravel::validation::Sometimes;
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "raced-edit" }).await?;
    let found = milestone(&project, "m1", None).await?;
    let stale = project.clone();
    trash_project(&ws, &project).await?;

    let answer = |result: laravel::Result<()>| result.err().map(|error| (error.status().as_u16(), error.to_string()));
    let not_found = Some((404, "Project not found.".to_owned()));
    let edit = ProjectEdit {
        name: Sometimes::Present("Renamed".into()),
        ..ProjectEdit::default()
    };
    for rule in [CompletionRule::Web, CompletionRule::Mcp] {
        let result = save_project_edit(&ws, &stale, edit.clone(), rule).await;
        assert_eq!(answer(result.map(|_| ())), not_found, "project edit, {rule:?}");
    }
    for order in [MilestoneOrder::Next, MilestoneOrder::Zero] {
        let input = NewMilestoneInput {
            name: "late".into(),
            description: None,
            target_date: None,
            sort_order: None,
        };
        let result = add_milestone(&ws, &stale, input, order).await;
        assert_eq!(answer(result.map(|_| ())), not_found, "milestone add, {order:?}");
    }
    let milestone_edit = MilestoneEdit {
        name: Sometimes::Present("late".into()),
        ..MilestoneEdit::default()
    };
    let result = save_milestone_edit(&ws, &stale, &found, milestone_edit).await;
    assert_eq!(answer(result.map(|_| ())), not_found, "milestone edit");

    let row = Project::query()
        .filter(Project::id.eq(project.id))
        .first()
        .await?
        .expect("the project");
    assert_eq!(row.name, project.name, "nothing written");
    assert_eq!(
        ProjectMilestone::query()
            .filter(ProjectMilestone::project_id.eq(project.id))
            .count()
            .await?,
        1,
        "no milestone added"
    );
    Ok(())
}

/// Task 4.1 (3.13 carried): a milestone trashed on its own after the route read it, its project live,
/// is the route's `404 Milestone not found.` (the door's refusal of the milestone lock, mapped as task
/// 3.12's `gone_since_read`), not the door's `403`; nothing is written and no activity is recorded.
#[laravel::test]
async fn a_milestone_edit_answers_not_found_for_a_milestone_trashed_since_read(
    app: Application,
) -> laravel::Result<()> {
    use app::modules::projects::milestones::{MilestoneEdit, save_milestone_edit};
    use laravel::validation::Sometimes;
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "raced-milestone" }).await?;
    let found = milestone(&project, "m1", None).await?;
    ws.trash(&found).await?;
    let activities = || async {
        ProjectActivity::query()
            .filter(ProjectActivity::project_id.eq(project.id))
            .count()
            .await
    };
    let before = activities().await?;

    let edit = MilestoneEdit {
        name: Sometimes::Present("late".into()),
        ..MilestoneEdit::default()
    };
    let error = save_milestone_edit(&ws, &project, &found, edit)
        .await
        .expect_err("refused");
    assert_eq!(
        (error.status().as_u16(), error.to_string()),
        (404, "Milestone not found.".to_owned())
    );
    let row = ProjectMilestone::query()
        .filter(ProjectMilestone::id.eq(found.id))
        .first()
        .await?
        .expect("the milestone");
    assert_eq!(row.name, "m1", "nothing written");
    assert_eq!(activities().await?, before, "no activity");
    Ok(())
}

/// Task 3.12 review r2: the shared issue writes map the door's refusal on the issue's own row, for an
/// issue read before a project trash took it, to `IssueNotFound::Issue` (the page's `404 Issue not
/// found.`, each tool's lookup text), writing nothing. The race itself is the real-server probe
/// `issue_writes_behind_a_project_trash_answer_not_found`; this pins the mapping in the ordinary suite.
/// (The comment, link and resource inserts map inside their handlers and stay pinned by that probe.)
#[laravel::test]
async fn the_shared_issue_writes_answer_not_found_for_an_issue_trashed_since_read(
    app: Application,
) -> laravel::Result<()> {
    use app::modules::issues::identifier::IssueNotFound;
    use app::modules::issues::mcp::issues_start::write_start;
    use app::modules::issues::write::{IssueEdit, save_update, trash_issue, write_archived};
    use app::modules::projects::lifecycle::trash_project;
    use laravel::validation::Sometimes;
    let (fixture, _b) = two_workspaces(&app).await?;
    let ws = fixture.door().await?;
    let project = create!(Project::factory() { workspace: &fixture.workspace, slug: "raced-issue" }).await?;
    let issue = issue_in(&fixture, "Read before the trash", Some(project.id), None).await?;
    trash_project(&ws, &project).await?;
    assert!(
        issue_row(issue.id).await?.deleted_at.is_some(),
        "the trash took the issue"
    );

    let gone = |result: laravel::Result<()>| {
        result
            .err()
            .and_then(|error| error.downcast_ref::<IssueNotFound>().copied())
    };
    let edit = IssueEdit {
        title: Sometimes::Present("Written into the trash".into()),
        ..IssueEdit::default()
    };
    assert_eq!(
        gone(save_update(&ws, &issue, edit, None, None).await),
        Some(IssueNotFound::Issue),
        "edit"
    );
    let now = Some(laravel::now().into());
    assert_eq!(
        gone(write_archived(&ws, &issue, now).await.map(|_| ())),
        Some(IssueNotFound::Issue),
        "archive"
    );
    assert_eq!(
        gone(write_archived(&ws, &issue, None).await.map(|_| ())),
        Some(IssueNotFound::Issue),
        "unarchive"
    );
    assert_eq!(
        gone(trash_issue(&ws, &issue).await),
        Some(IssueNotFound::Issue),
        "delete"
    );
    let started = fixture.states.iter().find(|state| state.kind == "started");
    assert_eq!(
        gone(
            write_start(&ws, &issue, started, "ENG-1", fixture.user.id)
                .await
                .map(|_| ())
        ),
        Some(IssueNotFound::Issue),
        "start"
    );

    let row = issue_row(issue.id).await?;
    assert_eq!(
        (row.title.as_str(), row.archived_at, row.workflow_state_id),
        (issue.title.as_str(), issue.archived_at, issue.workflow_state_id),
        "nothing written"
    );
    Ok(())
}

/// M5: the force delete removes files after its own commit, so it refuses to run inside another
/// transaction (whose rollback would leave media rows without their files).
#[laravel::test]
async fn the_force_delete_refuses_to_run_inside_another_transaction(app: Application) -> laravel::Result<()> {
    use app::modules::projects::lifecycle::force_delete_project;
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "nested" }).await?;
    trash(&project, "2026-03-01T08:00:00Z").await?;
    let nested = laravel::db::transaction(async |_| force_delete_project(&ws, &project).await).await;
    assert!(nested.is_err(), "refused inside a transaction");
    assert!(project_row(project.id).await?.is_some(), "nothing deleted");
    force_delete_project(&ws, &project).await?;
    assert!(
        project_row(project.id).await?.is_none(),
        "deleted as the outermost transaction"
    );
    Ok(())
}

/// The window's lower edge for milestones (the issues' is in the test above).
#[laravel::test]
async fn the_window_takes_milestones_one_second_before_and_not_two(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "lower" }).await?;
    let minus_one = milestone(&project, "m-1", Some("2026-03-01T08:29:59Z")).await?;
    let minus_two = milestone(&project, "m-2", Some("2026-03-01T08:29:58Z")).await?;
    trash(&project, "2026-03-01T08:30:00Z").await?;
    let response = app.post("/projects/lower/restore").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    let deleted_at = |id: u64| async move {
        ProjectMilestone::query()
            .filter(ProjectMilestone::id.eq(id))
            .first()
            .await
            .map(|row| row.unwrap().deleted_at)
    };
    assert_eq!(deleted_at(minus_one.id).await?, None);
    assert_eq!(deleted_at(minus_two.id).await?, Some(at("2026-03-01T08:29:58Z")));
    Ok(())
}
