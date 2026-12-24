//! The world `tools/reference/sections/p3-10-mcp-planning.php` dumped `mcp-calls-planning.json` from,
//! and the replay of its cases. Every case carries the database effects PHP left (the cycles and
//! initiatives counts, the touched team's cycle numbers and last cycle, the created initiative).
//! Same steps as the section; keep the two in step.
//!
//! Where this port answers differently on purpose (`docs/framework-notes.md`, "Task 3.10"), the
//! replay says which case and how: [`deviation`] and [`adjust_for_leavers`].

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::initiatives::models::{Initiative, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectTeam};
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::views::models::IssueView;
use laravel::Application;
use laravel::model::create;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use super::join;
use super::mcp::call;
use super::php_dataset::PhpDataset;
use super::php_dump::php_dump_dataset;
use super::projects_world::Slugs;

/// The fixture file this world belongs to.
pub const PLANNING_FILE: &str = "mcp-calls-planning.json";

fn at(app: &Application, time: &str) {
    app.travel_to(format!("2026-01-15T{time}Z").parse::<Timestamp>().unwrap());
}

fn day(text: &str) -> Date {
    text.parse().unwrap()
}

fn instant(text: &str) -> Timestamp {
    let text = if text.len() == 10 {
        format!("{text}T00:00:00Z")
    } else {
        format!("{}Z", text.replace(' ', "T"))
    };
    text.parse().unwrap()
}

pub struct PlanningWorld {
    pub data: PhpDataset,
    pub dan: User,
    pub eve: User,
    pub mia: User,
}

impl PlanningWorld {
    pub fn user(&self, name: &str) -> &User {
        match name {
            "user_d" => &self.dan,
            "user_e" => &self.mia,
            other => self.data.user(other),
        }
    }
}

/// Renames the dump's two workspaces (`p310-` emails and slugs) and adds what the section adds:
/// Cleo (member), Dan (guest), Eve (a member who leaves), Mia (a member of both), the Design team
/// with its states, projects, cycles, issues, initiatives and views. Leaves the clock at the dump's
/// request time.
pub async fn planning_world(app: &Application) -> laravel::Result<PlanningWorld> {
    let (mut a, mut b) = php_dump_dataset(app).await?;
    for (side, email, slug) in [
        (&mut a, "p310-ada@example.test", "p310-alpha-lab"),
        (&mut b, "p310-ben@example.test", "p310-beta-works"),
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
    ws_a.pivot(ProjectTeam::project_id, a.project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    b.door()
        .await?
        .pivot(ProjectTeam::project_id, b.project.id, ProjectTeam::team_id)
        .attach(&[b.team.id])
        .await?;

    let person = |name: &'static str, email: &'static str| async move {
        create!(User::factory() { name: name, email: email, email_verified_at: laravel::now() }).await
    };
    at(app, "10:00:00");
    let cleo = person("Cleo Example", "p310-cleo@example.test").await?;
    join(&a.workspace, &cleo, "member").await?;
    at(app, "10:01:00");
    let dan = person("Dan Example", "p310-dan@example.test").await?;
    join(&a.workspace, &dan, "guest").await?;
    at(app, "10:02:00");
    let eve = person("Eve Example", "p310-eve@example.test").await?;
    join(&a.workspace, &eve, "member").await?;
    at(app, "10:03:00");
    let mia = person("Mia Example", "p310-mia@example.test").await?;
    join(&a.workspace, &mia, "member").await?;
    join(&b.workspace, &mia, "member").await?;

    at(app, "10:04:00");
    let des = create!(Team::factory() {
        workspace: &a.workspace, name: "Design", key: "DES", color: "#6366f1", icon: "pen", issue_counter: 0_u64,
    })
    .await?;
    let mut des_states = Vec::new();
    for (position, (name, kind, at)) in [
        ("Late", "started", 1_u16),
        ("Early", "backlog", 0),
        ("Same", "unstarted", 1),
        ("Shipped", "completed", 2),
    ]
    .into_iter()
    .map(|(name, kind, position)| (position, (name, kind, position)))
    {
        let _ = at;
        des_states.push(
            create!(WorkflowState::factory() { team: &des, name: name, kind: kind, color: "#101010", position: position })
                .await?,
        );
    }

    at(app, "10:05:00");
    let zeta = create!(Project::factory() {
        workspace: &a.workspace, name: "Zeta", slug: "zeta", state: "paused",
        lead_user_id: a.user.id, creator_user_id: a.user.id, color: "#a855f7",
    })
    .await?;
    ws_a.pivot(ProjectTeam::project_id, zeta.id, ProjectTeam::team_id)
        .attach(&[des.id, a.team.id])
        .await?;
    let old = create!(Project::factory() {
        workspace: &a.workspace, name: "Old", slug: "old", creator_user_id: a.user.id, color: "#a855f7",
    })
    .await?;
    ws_a.pivot(ProjectTeam::project_id, old.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;

    at(app, "10:06:00");
    let cycle = |team: &Team, number: u32, name: &str, from: &str, to: &str, done: Option<&str>, text: Option<&str>| {
        let (team, name, text) = (team.clone(), name.to_owned(), text.map(str::to_owned));
        let (from, to, done) = (instant(from), instant(to), done.map(instant));
        async move {
            create!(Cycle::factory() {
                team: &team, number: number, name: name, description: text,
                starts_at: from, ends_at: to, completed_at: done,
            })
            .await
        }
    };
    let c2 = cycle(
        &a.team,
        2,
        "Sprint Past",
        "2025-12-01",
        "2025-12-14",
        None,
        Some("Over without being closed."),
    )
    .await?;
    cycle(
        &a.team,
        3,
        "Sprint Done",
        "2025-12-15",
        "2026-01-11",
        Some("2026-01-11 18:00:00"),
        None,
    )
    .await?;
    let c4 = cycle(
        &a.team,
        4,
        "Overlap",
        "2026-01-14 08:00:00",
        "2026-01-20",
        None,
        Some("Starts later than cycle 1, so it is the active one."),
    )
    .await?;
    cycle(&a.team, 5, "Upcoming", "2026-02-02", "2026-02-15", None, None).await?;
    cycle(
        &a.team,
        6,
        "Closed early",
        "2026-01-10",
        "2026-01-30",
        Some("2026-01-13 09:00:00"),
        None,
    )
    .await?;
    cycle(&des, 1, "Design Sprint", "2026-01-10", "2026-01-20", None, None).await?;
    cycle(&des, 2, "Design Next", "2026-03-01", "2026-03-14", None, None).await?;

    at(app, "10:07:00");
    let state_of = |team: &Team, name: &str| -> WorkflowState {
        if team.id == a.team.id {
            a.state(name).clone()
        } else {
            des_states
                .iter()
                .find(|state| state.name == name)
                .expect("a state of Design")
                .clone()
        }
    };
    let issue = |team: &Team, number: u64, title: &str, state: &str| {
        Issue::factory()
            .in_team(team, &state_of(team, state), &a.user)
            .create()
            .number(number)
            .title(title.to_owned())
    };
    issue(&a.team, 4, "Wire the importer", "In Progress")
        .cycle_id(c4.id)
        .estimate(3.0_f64)
        .assignee_user_id(a.user.id)
        .sort_order(5_u64)
        .project_id(a.project.id)
        .await?;
    issue(&a.team, 5, "Backfill the index", "Done")
        .cycle_id(c4.id)
        .estimate(2.5_f64)
        .project_id(a.project.id)
        .await?;
    issue(&a.team, 6, "Archived and done", "Done")
        .cycle_id(c4.id)
        .archived_at(laravel::now())
        .project_id(a.project.id)
        .await?;
    issue(&a.team, 7, "Cleo takes it", "Todo")
        .cycle_id(c4.id)
        .estimate(5.0_f64)
        .assignee_user_id(cleo.id)
        .project_id(zeta.id)
        .await?;
    issue(&a.team, 8, "Eve left after this", "Done")
        .cycle_id(c2.id)
        .assignee_user_id(eve.id)
        .project_id(zeta.id)
        .await?;
    issue(&a.team, 9, "Second for Ada", "Todo")
        .cycle_id(c4.id)
        .assignee_user_id(a.user.id)
        .await?;
    let trashed = issue(&a.team, 10, "Trashed in the cycle", "Done")
        .cycle_id(c4.id)
        .project_id(a.project.id)
        .await?;
    ws_a.trash(&trashed).await?;
    issue(&a.team, 11, "Of a trashed project", "Done")
        .project_id(old.id)
        .await?;
    issue(&a.team, 12, "Unassigned in the past", "Todo")
        .cycle_id(c2.id)
        .await?;
    issue(&des, 1, "Design issue in an ENG cycle", "Shipped")
        .cycle_id(c4.id)
        .estimate(1.5_f64)
        .assignee_user_id(cleo.id)
        .await?;
    let (mut eng, mut design) = (a.team.clone(), des.clone());
    laravel::model::update!(eng { issue_counter: 12_u64 }).await?;
    laravel::model::update!(design { issue_counter: 1_u64 }).await?;
    ws_a.trash(&old).await?;

    at(app, "10:08:00");
    let initiative = |name: &'static str, slug: &'static str, state: &'static str| {
        Initiative::factory()
            .create()
            .workspace_id(a.workspace.id)
            .name(name)
            .slug(slug)
            .state(state)
    };
    let roadmap = initiative("Roadmap", "roadmap", "active")
        .owner_user_id(a.user.id)
        .target_date(day("2026-12-31"))
        .await?;
    for (project, order) in [(a.project.id, 0_u32), (zeta.id, 1), (old.id, 2)] {
        create!(InitiativeProject::factory() { initiative_id: roadmap.id, project_id: project, sort_order: order })
            .await?;
    }
    let later = initiative("Later", "later", "planned").owner_user_id(eve.id).await?;
    create!(InitiativeProject::factory() { initiative_id: later.id, project_id: a.project.id, sort_order: 0_u32 })
        .await?;
    initiative("Ended", "ended", "completed").color("#ef4444").await?;
    Initiative::factory()
        .create()
        .workspace_id(b.workspace.id)
        .name("Beta plan")
        .slug("beta-plan")
        .state("active")
        .owner_user_id(b.user.id)
        .await?;

    at(app, "10:09:00");
    let filters = json!({ "state": ["todo"] });
    let view = |workspace_id: u64, owner: u64, name: &'static str, scope: &'static str| {
        IssueView::factory()
            .create()
            .workspace_id(workspace_id)
            .owner_user_id(owner)
            .name(name)
            .scope(scope)
            .filters(filters.clone())
    };
    view(a.workspace.id, a.user.id, "My issues", "personal")
        .description("What I own")
        .await?;
    view(a.workspace.id, cleo.id, "Cleo private", "personal").await?;
    view(a.workspace.id, cleo.id, "Team board", "team")
        .team_id(des.id)
        .await?;
    view(a.workspace.id, eve.id, "All hands", "workspace")
        .is_favorite(true)
        .await?;
    view(a.workspace.id, a.user.id, "Backlog sweep", "workspace").await?;
    view(b.workspace.id, b.user.id, "Ben private", "personal").await?;
    view(b.workspace.id, b.user.id, "Beta everyone", "workspace").await?;
    view(b.workspace.id, mia.id, "Mia in beta", "personal").await?;

    // Eve leaves Alpha Lab: she stays the assignee, an owner and a view's owner.
    let (workspace_id, eve_id) = (a.workspace.id, eve.id);
    laravel::db::query!("DELETE FROM workspace_members WHERE workspace_id = {workspace_id} AND user_id = {eve_id}")
        .update()
        .await?;

    at(app, "12:00:00");
    Ok(PlanningWorld {
        data: PhpDataset { a, b, c: Some(cleo) },
        dan,
        eve,
        mia,
    })
}

// ---- Replaying the cases -------------------------------------------------------------------

/// One case's answer (the JSON-RPC reply) and its effects, with slugs as placeholders.
pub struct Outcome {
    pub reply: Value,
    pub effects: Value,
}

/// Replays every case once, in file order, on one fresh world, and keeps what each one answered and
/// left (each test of the file reads its own step of this one run).
pub async fn replay_all(app: &Application, cases: &[Value]) -> laravel::Result<Vec<Outcome>> {
    let world = Box::pin(planning_world(app)).await?;
    let mut slugs = Slugs::default();
    let mut outcomes = Vec::with_capacity(cases.len());
    for case in cases {
        let tool = case["tool"].as_str().unwrap();
        let mut arguments = case["arguments"].clone();
        // `@user-id:<email>`: the id the database gave that user.
        for value in arguments
            .as_object_mut()
            .into_iter()
            .flat_map(|fields| fields.values_mut())
        {
            if let Some(email) = value
                .as_str()
                .and_then(|text| text.strip_prefix("@user-id:"))
                .map(str::to_owned)
            {
                let id = User::query().filter(User::email.eq(email)).value(User::id).await?;
                *value = Value::String(id.expect("a user of the world").to_string());
            }
        }
        let user = world.user(case["as"].as_str().unwrap());
        let reply = Box::pin(call(app, user, tool, arguments.clone())).await;

        let initiative = (tool == "initiatives-create")
            .then(|| arguments["name"].as_str())
            .flatten();
        if let Some(name) = initiative
            && reply["result"]["isError"] == false
        {
            let created: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
            slugs.register(name, created["slug"].as_str().unwrap());
        }
        let team_key = arguments["team_key"].as_str();
        let identifier = (tool == "issues-update")
            .then(|| arguments["identifier"].as_str())
            .flatten();
        let effects = slugs.swap(&Box::pin(snapshot(team_key, initiative, identifier)).await?);

        let mut reply = reply;
        if let Some(text) = reply["result"]["content"][0]["text"].as_str().map(str::to_owned) {
            reply["result"]["content"][0]["text"] = Value::String(slugs.swap_text(&text));
        }
        outcomes.push(Outcome { reply, effects });
    }
    Ok(outcomes)
}

fn instant_text(at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |at| json!(at.to_string()))
}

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

/// The section's `$p310_snap`.
pub async fn snapshot(
    team_key: Option<&str>,
    initiative: Option<&str>,
    identifier: Option<&str>,
) -> laravel::Result<Value> {
    let due_date = match identifier.and_then(|text| text.split_once('-')) {
        Some((key, number)) => {
            let team = Team::query()
                .filter(Team::key.eq(key.to_ascii_uppercase()))
                .first()
                .await?;
            match (team, number.parse::<u64>()) {
                (Some(team), Ok(number)) => Issue::query()
                    .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
                    .first()
                    .await?
                    .map(|issue| issue.due_date.map(|day| day.to_string())),
                _ => None,
            }
        }
        None => None,
    };
    let team = match team_key {
        Some(key) => {
            Team::query()
                .filter(Team::key.eq(key.to_ascii_uppercase()))
                .first()
                .await?
        }
        None => None,
    };
    let numbers = match &team {
        Some(team) => Some(
            Cycle::query()
                .filter(Cycle::team_id.eq(team.id))
                .order_by(Cycle::number)
                .pluck(Cycle::number)
                .await?,
        ),
        None => None,
    };
    let last = match &team {
        Some(team) => {
            Cycle::query()
                .filter(Cycle::team_id.eq(team.id))
                .order_by(Cycle::id.desc())
                .first()
                .await?
        }
        None => None,
    };
    let initiative = match initiative {
        Some(name) => {
            Initiative::query()
                .filter(Initiative::name.eq(name))
                .order_by(Initiative::id.desc())
                .first()
                .await?
        }
        None => None,
    };
    let initiative = match initiative {
        Some(row) => {
            let workspace = app::modules::workspaces::models::Workspace::query()
                .filter(app::modules::workspaces::models::Workspace::id.eq(row.workspace_id))
                .value(app::modules::workspaces::models::Workspace::slug)
                .await?;
            json!({
                "workspace": workspace,
                "name": row.name,
                "slug": row.slug,
                "description": row.description,
                "state": row.state,
                "owner": email(row.owner_user_id).await?,
                "parent": row.parent_initiative_id,
                "color": row.color,
                "icon": row.icon,
                "start_date": row.start_date.map(|date| date.to_string()),
                "target_date": row.target_date.map(|date| date.to_string()),
                "completed_at": instant_text(row.completed_at),
                "sort_order": row.sort_order,
            })
        }
        None => Value::Null,
    };
    Ok(json!({
        "issue_due_date": due_date,
        "cycles": Cycle::query().count().await?,
        "cycle_numbers": numbers,
        "last_cycle": last.map(|cycle| json!([
            cycle.number, cycle.name, cycle.description,
            cycle.starts_at.to_string(), cycle.ends_at.to_string(), instant_text(cycle.completed_at),
        ])),
        "initiatives": Initiative::query().count().await?,
        "initiative": initiative,
    }))
}

// ---- Where this port answers differently ---------------------------------------------------

/// The tool answers this error text (an `isError` result) instead of PHP's answer.
pub fn deviation(case: &str) -> Option<&'static str> {
    Some(match case {
        // The team is optional with a single one (ruling D138).
        "cycles_get_team_missing" => "Pass team_key. Teams of this workspace: DES, ENG.",
        // PHP: JSON-RPC -32603 (the unique key refuses the insert); here the validation-style error.
        "cycles_create_number_taken" => "The number has already been taken.",
        // PHP stores up to 32 characters in a column of 9 (decision D30): -32603 from 10 characters.
        "initiatives_create_color_10_is_a_failure_in_php" => "The color field must not be greater than 9 characters.",
        // PHP's `date` rule reads a bare number (stored as a Unix time: 1970) and a month-first US date; this
        // port's does not (`is_valid_date`): these forms are refused here, PHP stores them.
        "cycles_create_date_bare_number" | "cycles_create_date_numeric_string" | "cycles_create_date_us_slashes" => {
            "The starts at field must be a valid date. The ends at field must be a valid date."
        }
        "cycles_create_date_bare_number_with_a_date" => "The starts at field must be a valid date.",
        "initiatives_create_date_bare_number"
        | "initiatives_create_date_numeric_string"
        | "initiatives_create_date_us_slashes" => {
            "The target date field must be a valid date. The start date field must be a valid date."
        }
        "issues_update_date_form_bare_number" => "The due date field must be a valid date.",
        _ => return None,
    })
}

/// The cases where PHP writes a row this port refuses (see [`deviation`]): nothing is written here.
pub fn writes_nothing(case: &str) -> bool {
    deviation(case).is_some_and(|text| text.contains("valid date"))
}

/// PHP's text with the colour rule's limit changed (`max:32` is `max:9`, decision D30).
pub fn colour_case(case: &str) -> bool {
    matches!(
        case,
        "initiatives_create_color_33" | "initiatives_create_validation_errors"
    )
}

/// Users are shown only while members of the workspace (decision D46): PHP names Eve, who left
/// Alpha Lab, as an owner, an assignee and a view's owner; here those are `null`, and her issues
/// join the "Unassigned" group of `cycles-get`.
pub fn adjust_for_leavers(expected: &mut Value) {
    match expected {
        Value::Object(fields) => {
            for (key, value) in fields.iter_mut() {
                if (key == "owner" || key == "assignee") && value == "Eve Example" {
                    *value = Value::Null;
                } else {
                    adjust_for_leavers(value);
                }
            }
        }
        Value::Array(items) => {
            items.iter_mut().for_each(adjust_for_leavers);
        }
        _ => {}
    }
}

/// `assignees` of `cycles-get`: Eve's group and the "Unassigned" one are one group, at the place of
/// whichever came first.
pub fn merge_leaver_group(expected: &mut Value) {
    let Some(groups) = expected.get_mut("assignees").and_then(Value::as_array_mut) else {
        return;
    };
    let mut merged: Vec<Value> = Vec::new();
    for group in groups.drain(..) {
        let name = group["name"].as_str().unwrap_or_default();
        if name == "Eve Example" || name == "Unassigned" {
            if let Some(first) = merged.iter_mut().find(|seen| seen["name"] == "Unassigned") {
                first["total"] = json!(first["total"].as_u64().unwrap() + group["total"].as_u64().unwrap());
                first["completed"] = json!(first["completed"].as_u64().unwrap() + group["completed"].as_u64().unwrap());
                continue;
            }
            let mut group = group;
            group["name"] = json!("Unassigned");
            merged.push(group);
        } else {
            merged.push(group);
        }
    }
    *groups = merged;
}

// ---- Comparing a case with the fixture -----------------------------------------------------

static OUTCOMES: tokio::sync::OnceCell<Vec<Outcome>> = tokio::sync::OnceCell::const_new();

/// The reply's tool payload with ids normalised the way the fixtures are; the url of a view holds its
/// raw id, which the fixture writes as the id's placeholder.
fn normalized_payload(tool: &str, reply: &Value) -> Option<Value> {
    let text = reply["result"]["content"][0]["text"].as_str()?;
    let mut parsed: Value = serde_json::from_str(text)
        .ok()
        .filter(|value: &Value| value.is_object() || value.is_array())?;
    if tool == "views-list" {
        for view in parsed["views"].as_array_mut().into_iter().flatten() {
            assert_eq!(
                view["url"],
                format!("/views/{}", view["id"]),
                "a view's url names its id"
            );
        }
    }
    let mut normalized = super::mcp::normalize(&parsed, "root");
    if tool == "views-list" {
        for view in normalized["views"].as_array_mut().into_iter().flatten() {
            let id = view["id"].as_str().unwrap().to_owned();
            view["url"] = Value::String(format!("/views/{id}"));
        }
    }
    Some(normalized)
}

/// PHP's default name for a cycle, `Cycle N`, is `Sprint N` here (ruling D134). `Cycle 1` is not a
/// default: the dataset names it.
fn name_as_sprints(value: &mut Value) {
    match value {
        Value::Object(map) => map.values_mut().for_each(name_as_sprints),
        Value::Array(items) => items.iter_mut().for_each(name_as_sprints),
        Value::String(text) => {
            let number = text.strip_prefix("Cycle ").and_then(|n| n.parse::<u64>().ok());
            if let Some(number) = number.filter(|number| *number != 1) {
                *text = format!("Sprint {number}");
            }
        }
        _ => {}
    }
}

/// Runs fixture case `name` of `mcp-calls-planning.json` after replaying the cases before it (one
/// world, file order) and compares the answer and the database effects with PHP's.
pub async fn assert_planning_case(app: &Application, cases: &[Value], name: &str) -> laravel::Result<()> {
    let position = cases
        .iter()
        .position(|case| case["name"] == name)
        .expect("a case of the file");
    let case = &cases[position];
    let tool = case["tool"].as_str().unwrap();
    let outcomes = OUTCOMES.get_or_try_init(|| Box::pin(replay_all(app, cases))).await?;
    let outcome = &outcomes[position];
    let (reply, expected) = (&outcome.reply, &case["response"]);
    assert_eq!(reply["jsonrpc"], "2.0", "{name}");

    // Without a number it is the sprint under way (ruling D138); PHP asks for one.
    if name == "cycles_get_number_missing" {
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let sprint: Value = serde_json::from_str(text).unwrap();
        assert_eq!((&sprint["number"], &sprint["is_current"]), (&json!(4), &json!(true)));
        return Ok(());
    }
    if let Some(text) = deviation(name) {
        assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
        assert_eq!(
            reply["result"]["content"][0]["text"], text,
            "{name}: the documented deviation"
        );
    } else if let Some(error) = expected.get("error") {
        assert_eq!(reply.get("error"), Some(error), "{name}: {reply}");
    } else {
        assert!(reply.get("error").is_none(), "{name}: {reply}");
        let actual = &reply["result"];
        assert_eq!(
            actual["content"].as_array().map(Vec::len),
            expected["content"].as_array().map(Vec::len),
            "{name}: content items"
        );
        assert_eq!(actual["content"][0]["type"], expected["content"][0]["type"], "{name}");
        assert_eq!(actual["isError"], expected["isError"], "{name}: {actual}");
        let mut expected_text = expected["content"][0]["text"].as_str().unwrap().to_owned();
        if colour_case(name) {
            expected_text = expected_text.replace(
                "The color field must not be greater than 32 characters.",
                "The color field must not be greater than 9 characters.",
            );
        }
        match serde_json::from_str::<Value>(&expected_text) {
            Ok(mut expected_payload) if expected_payload.is_object() || expected_payload.is_array() => {
                adjust_for_leavers(&mut expected_payload);
                name_as_sprints(&mut expected_payload);
                if tool == "cycles-get" {
                    merge_leaver_group(&mut expected_payload);
                }
                let mut payload =
                    normalized_payload(tool, reply).unwrap_or_else(|| panic!("{name}: not JSON: {reply}"));
                if tool == "issues-update" {
                    // From HaTRuM's fork.
                    payload.as_object_mut().unwrap().shift_remove("acceptance_criteria");
                }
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
    if writes_nothing(name) {
        let before = &outcomes[position - 1].effects;
        for counted in ["cycles", "initiatives"] {
            assert_eq!(outcome.effects[counted], before[counted], "{name}: nothing was written");
        }
        return Ok(());
    }
    let mut effects = case["effects"].clone();
    name_as_sprints(&mut effects);
    assert_eq!(
        super::normalize::with_php_colors(&outcome.effects),
        effects,
        "{name}: the database effects"
    );
    Ok(())
}
