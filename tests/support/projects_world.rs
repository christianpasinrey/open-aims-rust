//! The world `tools/reference/sections/p3-9-mcp-projects.php` dumped `mcp-calls-projects.json` from,
//! and the replay of its cases: the arguments name a created project as `@slug:<Name>`, an answer
//! writes its slug as `<slug:<Name>>`, and every case carries the database effects PHP left (the
//! row counts of the project tables and the touched project with its teams, milestones, activities
//! and plans). Same steps, same minutes as the section; keep the two in step.

use app::models::User;
use app::modules::initiatives::models::{Initiative, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::plans::models::{PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectActivity, ProjectMember, ProjectMilestone, ProjectTeam};
use app::modules::teams::models::Team;
use laravel::Application;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use regex::Regex;
use serde_json::{Map, Value, json};

use super::join;
use super::mcp::{call, normalize};
use super::php_dataset::PhpDataset;
use super::php_dump::php_dump_dataset;

/// The fixture file this world belongs to.
pub const PROJECTS_FILE: &str = "mcp-calls-projects.json";

fn at(app: &Application, time: &str) {
    app.travel_to(format!("2026-01-15T{time}Z").parse::<Timestamp>().unwrap());
}

fn day(text: &str) -> Date {
    text.parse().unwrap()
}

pub struct ProjectsWorld {
    pub data: PhpDataset,
    pub dan: User,
}

impl ProjectsWorld {
    pub fn user(&self, name: &str) -> &User {
        match name {
            "user_d" => &self.dan,
            other => self.data.user(other),
        }
    }
}

/// Renames the dump's two workspaces (`p39-` emails and slugs), adds Cleo (member) and Dan (guest),
/// the Design team, `zeta` and a trashed `old`, three more issues of `platform`, a member and two
/// initiatives. Leaves the clock at the dump's request time.
pub async fn projects_world(app: &Application) -> laravel::Result<ProjectsWorld> {
    let (mut a, mut b) = php_dump_dataset(app).await?;
    for (side, email, slug) in [
        (&mut a, "p39-ada@example.test", "p39-alpha-lab"),
        (&mut b, "p39-ben@example.test", "p39-beta-works"),
    ] {
        let (user_id, workspace_id) = (side.user.id, side.workspace.id);
        laravel::db::query!("UPDATE users SET email = {email} WHERE id = {user_id}")
            .update()
            .await?;
        laravel::db::query!("UPDATE workspaces SET slug = {slug} WHERE id = {workspace_id}")
            .update()
            .await?;
        side.user.email = email.to_owned();
        side.workspace.slug = slug.to_owned();
    }
    let ws_a = a.door().await?;
    let ws_b = b.door().await?;
    // The dump's own project rows carry no `project_teams` link in Rust's copy of the dataset.
    ws_a.pivot(ProjectTeam::project_id, a.project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    ws_b.pivot(ProjectTeam::project_id, b.project.id, ProjectTeam::team_id)
        .attach(&[b.team.id])
        .await?;

    at(app, "10:00:00");
    let cleo = create!(User::factory() {
        name: "Cleo Example",
        email: "p39-cleo@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;
    join(&a.workspace, &cleo, "member").await?;
    at(app, "10:01:00");
    let dan = create!(User::factory() {
        name: "Dan Example",
        email: "p39-dan@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;
    join(&a.workspace, &dan, "guest").await?;

    at(app, "10:02:00");
    let des = create!(Team::factory() {
        workspace: &a.workspace,
        name: "Design",
        key: "DES",
        color: "#6366f1",
        issue_counter: 0_u64,
    })
    .await?;

    at(app, "10:03:00");
    let zeta = create!(Project::factory() {
        workspace: &a.workspace,
        name: "Zeta",
        slug: "zeta",
        state: "paused",
        lead_user_id: a.user.id,
        creator_user_id: a.user.id,
        color: "#a855f7",
        target_date: day("2026-08-01"),
    })
    .await?;
    ws_a.pivot(ProjectTeam::project_id, zeta.id, ProjectTeam::team_id)
        .attach(&[des.id])
        .await?;

    at(app, "10:04:00");
    let old = create!(Project::factory() {
        workspace: &a.workspace,
        name: "Old",
        slug: "old",
        creator_user_id: a.user.id,
        color: "#a855f7",
    })
    .await?;
    ws_a.trash(&old).await?;

    at(app, "10:05:00");
    let team = a.team.clone();
    let new_issue = |number: u64, title: &str, state: &str| {
        Issue::factory()
            .in_team(&team, a.state(state), &a.user)
            .create()
            .number(number)
            .title(title.to_owned())
            .project_id(a.project.id)
    };
    new_issue(4, "Todo in Alpha", "Todo")
        .project_milestone_id(a.milestone.id)
        .await?;
    new_issue(5, "Done in Alpha", "Done")
        .project_milestone_id(a.milestone.id)
        .completed_at(laravel::now())
        .await?;
    new_issue(6, "Archived and done", "Done")
        .project_milestone_id(a.milestone.id)
        .completed_at(laravel::now())
        .archived_at(laravel::now())
        .await?;
    let mut team = a.team.clone();
    update!(team { issue_counter: 6_u64 }).await?;

    at(app, "10:06:00");
    create!(ProjectMember::factory() { project_id: a.project.id, user_id: cleo.id, role: "contributor" }).await?;

    at(app, "10:07:00");
    let roadmap = Initiative::factory()
        .create()
        .workspace_id(a.workspace.id)
        .name("Roadmap")
        .slug("roadmap")
        .state("active")
        .target_date(day("2026-12-31"))
        .await?;
    create!(InitiativeProject::factory() { initiative_id: roadmap.id, project_id: a.project.id, sort_order: 0_u32 })
        .await?;
    at(app, "10:08:00");
    let later = Initiative::factory()
        .create()
        .workspace_id(a.workspace.id)
        .name("Later")
        .slug("later")
        .state("planned")
        .await?;
    create!(InitiativeProject::factory() { initiative_id: later.id, project_id: a.project.id, sort_order: 0_u32 })
        .await?;

    at(app, "12:00:00");
    Ok(ProjectsWorld {
        data: PhpDataset { a, b, c: Some(cleo) },
        dan,
    })
}

// ---- Replaying the cases -------------------------------------------------------------------

/// The slugs of the projects the tools created, by the key the section gave them (the name, then
/// `name#2`, ...).
#[derive(Default)]
pub struct Slugs(Vec<(String, String)>);

impl Slugs {
    pub fn real(&self, key: &str) -> &str {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, slug)| slug.as_str())
            .unwrap_or_else(|| panic!("no project created as {key}"))
    }

    pub fn register(&mut self, name: &str, slug: &str) {
        let mut key = name.to_owned();
        let mut n = 2;
        while self.0.iter().any(|(existing, _)| *existing == key) {
            key = format!("{name}#{n}");
            n += 1;
        }
        self.0.push((key, slug.to_owned()));
    }

    /// `@slug:<Name>` in an argument becomes the real slug.
    pub fn resolve(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => match text.strip_prefix("@slug:") {
                Some(key) => Value::String(self.real(key).to_owned()),
                None => expand(text).map_or_else(|| value.clone(), Value::String),
            },
            Value::Array(items) => Value::Array(items.iter().map(|item| self.resolve(item)).collect()),
            Value::Object(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(key, item)| (key.clone(), self.resolve(item)))
                    .collect::<Map<_, _>>(),
            ),
            other => other.clone(),
        }
    }

    /// The section's `$p39_swap`: a string that is a slug becomes `@slug:<Name>`, a slug inside a
    /// longer string `<slug:<Name>>`; `/plans/<n>/raw` loses its number.
    pub fn swap(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => {
                let mut text = squash(text);
                for (key, slug) in &self.0 {
                    text = if text == *slug {
                        format!("@slug:{key}")
                    } else {
                        text.replace(slug.as_str(), &format!("<slug:{key}>"))
                    };
                }
                Value::String(plan_urls().replace_all(&text, "/plans/<plan>/raw").into_owned())
            }
            Value::Array(items) => Value::Array(items.iter().map(|item| self.swap(item)).collect()),
            Value::Object(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(key, item)| (key.clone(), self.swap(item)))
                    .collect::<Map<_, _>>(),
            ),
            other => other.clone(),
        }
    }

    pub fn swap_text(&self, text: &str) -> String {
        self.swap(&Value::String(text.to_owned())).as_str().unwrap().to_owned()
    }
}

/// A run of 1000 or more equal ASCII characters (a plan at the size limit) as the section writes it.
fn squash(text: &str) -> String {
    if text.len() < 1000 {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len().min(4096));
    let mut start = 0;
    while start < bytes.len() {
        let byte = bytes[start];
        let run = if byte < 128 {
            bytes[start..].iter().take_while(|next| **next == byte).count()
        } else {
            text[start..].chars().next().map_or(1, char::len_utf8)
        };
        if run >= 1000 {
            out.push_str(&format!("<run:{}:{run}>", byte as char));
        } else {
            out.push_str(&text[start..start + run]);
        }
        start += run;
    }
    out
}

/// `<run:c:N>` as a whole argument is that character repeated N times.
fn expand(text: &str) -> Option<String> {
    let inner = text.strip_prefix("<run:")?.strip_suffix('>')?;
    let (char, count) = inner.split_once(':')?;
    Some(char.repeat(count.parse().ok()?))
}

fn plan_urls() -> Regex {
    Regex::new(r"/plans/\d+/raw").unwrap()
}

/// One case's answer (the JSON-RPC reply) and its effects, both with slugs as placeholders, and what
/// was wrong with the ids it answered (review 3.9 m-d: checked per case, so a wrong id fails only its
/// own case instead of panicking inside the shared replay and failing all of them).
pub struct Outcome {
    pub reply: Value,
    pub effects: Value,
    pub id_problem: Option<String>,
}

/// Replays every case once, in file order, on one fresh world, and keeps what each one answered and
/// left. The cases of the file are one story (a later case reads what an earlier one wrote), so each
/// test of the file reads its own step of this one run instead of replaying all the steps before it.
pub async fn replay_all(app: &Application, cases: &[Value]) -> laravel::Result<Vec<Outcome>> {
    let world = Box::pin(projects_world(app)).await?;
    let mut slugs = Slugs::default();
    let mut outcomes = Vec::with_capacity(cases.len());
    for case in cases {
        let tool = case["tool"].as_str().unwrap();
        let arguments = slugs.resolve(&case["arguments"]);
        let user = world.user(case["as"].as_str().unwrap());
        let reply = Box::pin(call(app, user, tool, arguments.clone())).await;

        if tool == "projects-create"
            && reply["result"]["isError"] == false
            && let Some(name) = arguments["name"].as_str()
        {
            let created: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
            slugs.register(name, created["slug"].as_str().unwrap());
        }

        let target = match (tool, &arguments) {
            ("projects-create", arguments) => match arguments["name"].as_str() {
                Some(name) => Project::query()
                    .filter(Project::name.eq(name))
                    .order_by(Project::id.desc())
                    .first()
                    .await?
                    .map(|project| project.id),
                None => None,
            },
            (_, arguments) => match arguments["slug"].as_str().or(arguments["project_slug"].as_str()) {
                Some(slug) => Project::query()
                    .filter(Project::slug.eq(slug))
                    .first()
                    .await?
                    .map(|project| project.id),
                None => None,
            },
        };
        let id_problem = ids_are_the_rows(case["name"].as_str().unwrap(), &reply, target).await?;
        let effects = slugs.swap(&Box::pin(snapshot(target)).await?);
        outcomes.push(Outcome {
            reply: swap_reply(&slugs, &reply),
            effects,
            id_problem,
        });
    }
    Ok(outcomes)
}

/// The fixtures write ids as ordinals, so the ids a tool answers are checked here against the rows
/// (a mismatch is returned, and asserted by its own case):
/// `milestone_id` is the milestone just added, `plan.id` the project's current plan.
async fn ids_are_the_rows(name: &str, reply: &Value, target: Option<u64>) -> laravel::Result<Option<String>> {
    let Some(project_id) = target else { return Ok(None) };
    let Some(payload) = reply["result"]["content"][0]["text"]
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(|_| reply["result"]["isError"] == false)
    else {
        return Ok(None);
    };
    let mut problems = Vec::new();
    if let Some(id) = payload.get("milestone_id") {
        let newest = ProjectMilestone::query()
            .filter(ProjectMilestone::project_id.eq(project_id))
            .order_by(ProjectMilestone::id.desc())
            .first()
            .await?
            .expect("the milestone was added");
        if *id != json!(newest.id) {
            problems.push(format!(
                "{name}: milestone_id {id} is not the new row's id {}",
                newest.id
            ));
        }
    }
    if let Some(id) = payload.get("plan").and_then(|plan| plan.get("id")) {
        let current = Plan::query()
            .filter(
                Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::planable_id.eq(project_id) & Plan::is_current.eq(true),
            )
            .first()
            .await?
            .expect("a current plan");
        if *id != json!(current.id) {
            problems.push(format!(
                "{name}: plan.id {id} is not the current plan's id {}",
                current.id
            ));
        }
    }
    Ok((!problems.is_empty()).then(|| problems.join("; ")))
}

static OUTCOMES: tokio::sync::OnceCell<Vec<Outcome>> = tokio::sync::OnceCell::const_new();

/// Sorts the `teams` of each project an answer lists (`projects-list`) or shows (`projects-get`).
fn sort_teams(tool: &str, payload: &mut Value) {
    let sort = |project: &mut Value| {
        if let Some(teams) = project.get_mut("teams").and_then(Value::as_array_mut) {
            teams.sort_by_key(|team| team.as_str().unwrap_or_default().to_owned());
        }
    };
    match tool {
        "projects-list" => payload["projects"].as_array_mut().into_iter().flatten().for_each(sort),
        "projects-get" => sort(payload),
        _ => {}
    }
}

/// The reply with slugs and plan numbers written as the fixture writes them.
fn swap_reply(slugs: &Slugs, reply: &Value) -> Value {
    let mut reply = reply.clone();
    if let Some(text) = reply["result"]["content"][0]["text"].as_str().map(str::to_owned) {
        reply["result"]["content"][0]["text"] = Value::String(slugs.swap_text(&text));
    }
    reply
}

/// The reply's tool payload, ids normalised the way the fixtures are.
pub fn normalized_payload(reply: &Value) -> Option<Value> {
    let text = reply["result"]["content"][0]["text"].as_str()?;
    let parsed: Value = serde_json::from_str(text)
        .ok()
        .filter(|value: &Value| value.is_object() || value.is_array())?;
    Some(normalize(&parsed, "root"))
}

// ---- The effects ---------------------------------------------------------------------------

async fn email(id: Option<u64>) -> laravel::Result<Value> {
    Ok(match id {
        None => Value::Null,
        Some(id) => User::query()
            .filter(User::id.eq(id))
            .value(User::email)
            .await?
            .map_or(Value::Null, Value::String),
    })
}

/// Integers under `id` or `*_id` keys, which differ from run to run.
fn blind(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| {
                    let id_like = key == "id" || key.ends_with("_id");
                    (
                        key.clone(),
                        if id_like && item.is_i64() || id_like && item.is_u64() {
                            json!("<id>")
                        } else {
                            blind(item)
                        },
                    )
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(blind).collect()),
        other => other.clone(),
    }
}

fn instant(at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |at| json!(at.to_string()))
}

/// The section's `$p39_snap`.
pub async fn snapshot(project_id: Option<u64>) -> laravel::Result<Value> {
    let counts = json!({
        "projects": Project::query().count().await?,
        "project_teams": ProjectTeam::query().count().await?,
        "project_milestones": ProjectMilestone::query().count().await?,
        "project_activities": ProjectActivity::query().count().await?,
        "plans": Plan::query().filter(Plan::planable_type.eq(PROJECT_PLANABLE)).count().await?,
    });
    let Some(project) = (match project_id {
        Some(id) => Project::query().filter(Project::id.eq(id)).first().await?,
        None => None,
    }) else {
        return Ok(json!({ "counts": counts, "project": null }));
    };

    let team_ids = ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(project.id))
        .pluck(ProjectTeam::team_id)
        .await?;
    let mut teams: Vec<String> = if team_ids.is_empty() {
        Vec::new()
    } else {
        Team::query().filter(Team::id.is_in(team_ids)).pluck(Team::key).await?
    };
    teams.sort();

    let milestones: Vec<Value> = ProjectMilestone::query()
        .filter(ProjectMilestone::project_id.eq(project.id))
        .order_by(ProjectMilestone::id)
        .get()
        .await?
        .iter()
        .map(|milestone| {
            json!([
                milestone.name,
                milestone.description,
                milestone.target_date.map(|date| date.to_string()),
                milestone.sort_order,
                instant(milestone.completed_at),
            ])
        })
        .collect();

    let mut activities = Vec::new();
    for activity in ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(project.id))
        .order_by(ProjectActivity::id)
        .get()
        .await?
    {
        activities.push(json!({
            "kind": activity.kind,
            "payload": activity.payload.as_ref().map(blind),
            "actor": email(activity.actor_user_id).await?,
        }));
    }

    let mut plans = Vec::new();
    for plan in Plan::query()
        .filter(Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::planable_id.eq(project.id))
        .order_by(Plan::id)
        .get()
        .await?
    {
        plans.push(json!({
            "version": plan.version,
            "current": plan.is_current,
            "format": plan.format,
            "libs": plan.libs,
            "content": plan.content,
            "by": email(plan.created_by_user_id).await?,
        }));
    }

    Ok(json!({
        "counts": counts,
        "project": {
            "name": project.name,
            "slug": project.slug,
            "description": project.description,
            "state": project.state,
            "priority": project.priority,
            "lead": email(project.lead_user_id).await?,
            "creator": email(project.creator_user_id).await?,
            "start_date": project.start_date.map(|date| date.to_string()),
            "target_date": project.target_date.map(|date| date.to_string()),
            "color": project.color,
            "icon": project.icon,
            "sort_order": project.sort_order,
            "completed_at": instant(project.completed_at),
            "deleted": project.deleted_at.is_some(),
            "teams": teams,
            "milestones": milestones,
            "activities": activities,
            "plans": plans,
        },
    }))
}

/// The case name to this port's answer where it differs from PHP's on purpose (decisions D30, D31
/// and D38): PHP's failure becomes the tool's own error, and PHP's `max:32` on `color` becomes the
/// column's `max:9`.
pub enum Deviation {
    /// The tool answers this error text instead of PHP's `-32603`.
    Error(&'static str),
    /// PHP's error text with the colour rule's limit changed.
    Colour,
}

pub fn deviation(case: &str) -> Option<Deviation> {
    const COLOUR: &str = "The color field must not be greater than 9 characters.";
    Some(match case {
        "projects_create_color_10_is_a_failure_in_php" | "projects_update_color_10_is_a_failure_in_php" => {
            Deviation::Error(COLOUR)
        }
        "projects_update_state_null_is_a_failure_in_php" => Deviation::Error("The state field is required."),
        "projects_update_color_null_is_a_failure_in_php" => Deviation::Error("The color field is required."),
        "projects_add_milestone_sort_order_over_the_column_is_a_failure_in_php" => {
            Deviation::Error("The sort order field must not be greater than 4294967295.")
        }
        "projects_create_color_33"
        | "projects_update_color_33"
        | "projects_create_validation_errors"
        | "projects_update_validation_errors" => Deviation::Colour,
        _ => return None,
    })
}

/// Runs fixture case `name` of `mcp-calls-projects.json` after replaying the cases before it (they
/// all run on one world, in file order) and compares the answer and the database effects with PHP's.
pub async fn assert_projects_case(app: &Application, cases: &[Value], name: &str) -> laravel::Result<()> {
    let position = cases
        .iter()
        .position(|case| case["name"] == name)
        .expect("a case of the file");
    let case = &cases[position];
    let outcomes = OUTCOMES.get_or_try_init(|| Box::pin(replay_all(app, cases))).await?;
    let outcome = &outcomes[position];
    let (reply, expected) = (&outcome.reply, &case["response"]);
    // What the replay compares besides the text: the envelope (`jsonrpc`, one text item) and the ids
    // the tool answered against the rows. The JSON-RPC `id` is not compared (review 3.9 m-c): each
    // call sends its own.
    assert_eq!(outcome.id_problem, None, "{name}");
    assert_eq!(reply["jsonrpc"], "2.0", "{name}");
    if expected.get("error").is_none() {
        let content = reply["result"]["content"]
            .as_array()
            .unwrap_or_else(|| panic!("{name}: {reply}"));
        assert_eq!(
            content.len(),
            expected["content"].as_array().unwrap().len(),
            "{name}: content items"
        );
        assert_eq!(
            content[0]["type"], expected["content"][0]["type"],
            "{name}: content type"
        );
    }

    // PHP answered with a JSON-RPC error: no deviation of this port keeps it.
    match deviation(name) {
        Some(Deviation::Error(text)) => {
            assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
            assert_eq!(
                reply["result"]["content"][0]["text"], text,
                "{name}: the documented deviation"
            );
        }
        Some(Deviation::Colour) => {
            let php = expected["content"][0]["text"].as_str().unwrap().replace(
                "The color field must not be greater than 32 characters.",
                "The color field must not be greater than 9 characters.",
            );
            assert_eq!(reply["result"]["isError"], expected["isError"], "{name}: {reply}");
            assert_eq!(reply["result"]["content"][0]["text"], php, "{name}");
        }
        None => {
            if let Some(error) = expected.get("error") {
                assert_eq!(reply.get("error"), Some(error), "{name}: {reply}");
            } else {
                assert!(reply.get("error").is_none(), "{name}: {reply}");
                let actual = &reply["result"];
                assert_eq!(actual["isError"], expected["isError"], "{name}: {actual}");
                let expected_text = expected["content"][0]["text"].as_str().unwrap();
                match serde_json::from_str::<Value>(expected_text) {
                    Ok(mut expected_payload) if expected_payload.is_object() || expected_payload.is_array() => {
                        let mut payload =
                            normalized_payload(reply).unwrap_or_else(|| panic!("{name}: not JSON: {reply}"));
                        // The order of a project's teams is MySQL's choice and varies in PHP from run to run.
                        sort_teams(case["tool"].as_str().unwrap(), &mut payload);
                        sort_teams(case["tool"].as_str().unwrap(), &mut expected_payload);
                        assert_eq!(payload, expected_payload, "{name}");
                        assert_eq!(
                            super::mcp::keys(&payload),
                            super::mcp::keys(&expected_payload),
                            "{name}: key order"
                        );
                    }
                    _ => assert_eq!(actual["content"][0]["text"], expected_text, "{name}"),
                }
            }
        }
    }

    assert_eq!(
        super::normalize::with_php_colors(&outcome.effects),
        case["effects"],
        "{name}: the database effects"
    );
    Ok(())
}
