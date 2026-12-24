//! The world `tools/reference/sections/p2-7-mcp-write.php` dumped `mcp-calls-issues-write.json` from,
//! and the replay of its cases: [`issues_read_world`] (the world of the read tools) plus what the
//! write cases point at (milestones, a second team, issues ENG-9 to ENG-16). Same steps, same
//! minutes as the section; keep the two in step.
//!
//! Every case carries the minute it ran at (`at`) and `snapshots`: the issue, its activities,
//! plans and relations, read back by names. A case replays the cases before it in file order.

use std::sync::LazyLock;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::{Issue, IssueActivity, IssueRelation};
use app::modules::plans::models::Plan;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use app::modules::teams::provisioner::{NewTeam, create_team};
use laravel::Application;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use regex::Regex;
use serde_json::{Value, json};

use super::mcp::{call, keys, normalize, payload, text};
use super::php_dataset::PhpDataset;
use super::read_world::issues_read_world;

/// The fixture file this world belongs to.
pub const ISSUES_WRITE_FILE: &str = "mcp-calls-issues-write.json";

fn at(app: &Application, time: &str) {
    app.travel_to(format!("2026-01-15T{time}Z").parse::<Timestamp>().unwrap());
}

/// `user_a` (Ada), `user_b` (Ben) and `user_c` (Cleo, a member of Ada's workspace).
pub async fn issues_write_world(app: &Application) -> laravel::Result<PhpDataset> {
    let data = issues_read_world(app).await?;
    let a = &data.a;
    let cleo = data.c.clone().expect("the read world has user_c");

    at(app, "10:40:00");
    for (name, sort) in [("Beta", 1_u32), ("Dup", 2), ("dup", 3)] {
        create!(ProjectMilestone::factory() { project: &a.project, name: name, sort_order: sort }).await?;
    }
    let mobile = Project::query()
        .filter(Project::workspace_id.eq(a.workspace.id) & Project::slug.eq("mobile"))
        .first()
        .await?
        .expect("the read world has the mobile project");
    create!(ProjectMilestone::factory() { project: &mobile, name: "Launch", sort_order: 0_u32 }).await?;

    at(app, "10:41:00");
    let door = CurrentWorkspace::for_member(a.workspace.clone(), a.user.id)
        .await?
        .expect("ada is a member");
    let design = create_team(
        &door,
        NewTeam {
            name: "Design".to_owned(),
            key: Some("DES".to_owned()),
            color: None,
            icon: None,
        },
    )
    .await?;
    at(app, "10:42:00");
    let design_todo = WorkflowState::query()
        .filter(WorkflowState::team_id.eq(design.id) & WorkflowState::name.eq("Todo"))
        .first()
        .await?
        .expect("a new team has the default states");
    Issue::factory()
        .in_team(&design, &design_todo, &a.user)
        .create()
        .number(1)
        .title("Design review")
        .await?;
    let mut design = design;
    update!(design { issue_counter: 1_u64 }).await?;

    let todo = a.state("Todo").clone();
    let new_issue = |number: u64| {
        Issue::factory()
            .in_team(&a.team, &todo, &a.user)
            .create()
            .number(number)
    };
    at(app, "10:43:00");
    for number in 9..=14_u64 {
        new_issue(number).title(format!("Write target {number}")).await?;
    }
    at(app, "10:44:00");
    new_issue(15)
        .title("Platform work")
        .project_id(a.project.id)
        .project_milestone_id(a.milestone.id)
        .await?;
    at(app, "10:45:00");
    let eng16 = new_issue(16)
        .title("Labelled and assigned")
        .assignee_user_id(cleo.id)
        .parent_issue_id(a.issues[0].id)
        .await?;
    for name in ["frontend", "bug"] {
        let label = Label::query()
            .filter(Label::team_id.eq(a.team.id) & Label::name.eq(name))
            .first()
            .await?
            .expect("the read world has the label");
        create!(IssueLabel::factory() { issue_id: eng16.id, label_id: label.id }).await?;
    }
    let mut team = a.team.clone();
    update!(team { issue_counter: 16_u64 }).await?;

    Ok(data)
}

/// The identifiers of workspace A's issues a case's arguments name, in the dump's order.
fn named_issues(arguments: &Value) -> Vec<String> {
    static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(ENG|DES)-[0-9]+$").unwrap());
    let mut found: Vec<String> = Vec::new();
    for field in ["identifier", "from", "to"] {
        if let Some(text) = arguments[field].as_str().map(str::trim)
            && KEY.is_match(text)
            && !found.contains(&text.to_uppercase())
        {
            found.push(text.to_uppercase());
        }
    }
    found
}

/// An id inside an activity payload (`<id>`).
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
        // The dump's JSON writes a stored 5.0 as 5.
        Value::Number(number) if number.is_f64() && number.as_f64().is_some_and(|float| float.fract() == 0.0) => {
            json!(number.as_f64().unwrap_or_default() as i64)
        }
        other => other.clone(),
    }
}

async fn email(id: Option<u64>) -> laravel::Result<Value> {
    Ok(match id {
        None => Value::Null,
        Some(id) => json!(User::find_or_fail(id).await?.email),
    })
}

/// "TEAMKEY-N" of any issue row, trashed or not.
async fn identifier_of(id: Option<u64>) -> laravel::Result<Value> {
    let Some(id) = id else {
        return Ok(Value::Null);
    };
    let Some(issue) = Issue::query().filter(Issue::id.eq(id)).first().await? else {
        return Ok(Value::Null);
    };
    let team = Team::find_or_fail(issue.team_id).await?;
    Ok(json!(format!("{}-{}", team.key, issue.number)))
}

fn stamp(at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |at| json!(at.to_string()))
}

/// The dump's `$p27_snap`, for workspace A's issue `identifier`.
async fn snapshot(data: &PhpDataset, identifier: &str) -> laravel::Result<Value> {
    let (key, number) = identifier.split_once('-').unwrap();
    let team = Team::query()
        .filter(Team::workspace_id.eq(data.a.workspace.id) & Team::key.eq(key))
        .first()
        .await?
        .expect("the team of a named issue exists");
    let Some(issue) = Issue::query()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number.parse::<u64>().unwrap()))
        .first()
        .await?
    else {
        return Ok(Value::Null);
    };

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
    let mut labels = Vec::new();
    for row in IssueLabel::query()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .get()
        .await?
    {
        labels.push(Label::find_or_fail(row.label_id).await?.name);
    }
    labels.sort();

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

    let mut plans = Vec::new();
    for plan in Plan::query()
        .filter(Plan::planable_type.eq(app::modules::plans::models::ISSUE_PLANABLE) & Plan::planable_id.eq(issue.id))
        .order_by(Plan::version)
        .order_by(Plan::id)
        .get()
        .await?
    {
        plans.push(json!({
            "version": plan.version,
            "is_current": plan.is_current,
            "format": plan.format,
            "libs": plan.libs,
            "content": plan.content,
            "creator": email(plan.created_by_user_id).await?,
        }));
    }

    let mut relations = Vec::new();
    for row in IssueRelation::query()
        .filter(IssueRelation::source_issue_id.eq(issue.id) | IssueRelation::target_issue_id.eq(issue.id))
        .order_by(IssueRelation::id)
        .get()
        .await?
    {
        relations.push(json!({
            "from": identifier_of(Some(row.source_issue_id)).await?,
            "to": identifier_of(Some(row.target_issue_id)).await?,
            "type": row.kind,
            "creator": email(row.created_by_user_id).await?,
            "created_at": stamp(row.created_at),
        }));
    }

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
            // The dump's JSON writes 5.0 as 5.
            "estimate": issue.estimate.map(|points| if points.fract() == 0.0 { json!(points as i64) } else { json!(points) }),
            "due_date": issue.due_date.map(|day| day.to_string()),
            "started_at": stamp(issue.started_at),
            "completed_at": stamp(issue.completed_at),
            "canceled_at": stamp(issue.canceled_at),
            "archived_at": stamp(issue.archived_at),
            "deleted_at": stamp(issue.deleted_at),
            "updated_at": stamp(issue.updated_at),
            "parent": identifier_of(issue.parent_issue_id).await?,
            "labels": labels,
        },
        "activities": activities,
        "plans": plans,
        "relations": relations,
    }))
}

/// Where two documents first differ, as `path: left != right` (a whole-document diff of a 20-row
/// snapshot is unreadable).
fn first_difference(left: &Value, right: &Value, path: &str) -> Option<String> {
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))) {
                let (x, y) = (a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null));
                if let Some(found) = first_difference(x, y, &format!("{path}.{key}")) {
                    return Some(found);
                }
            }
            None
        }
        (Value::Array(a), Value::Array(b)) => {
            for index in 0..a.len().max(b.len()) {
                let (x, y) = (
                    a.get(index).unwrap_or(&Value::Null),
                    b.get(index).unwrap_or(&Value::Null),
                );
                if let Some(found) = first_difference(x, y, &format!("{path}[{index}]")) {
                    return Some(found);
                }
            }
            None
        }
        _ if left == right => None,
        _ => Some(format!("{path}: port {left} != php {right}")),
    }
}

/// The dump's `$p27_ids`: milestone ids in an error text, by order of appearance.
fn ordinal_ids(text: &str) -> String {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(id ([0-9]+)\)").unwrap());
    let mut seen: Vec<String> = Vec::new();
    ID.replace_all(text, |parts: &regex::Captures| {
        let id = parts[1].to_owned();
        let position = seen.iter().position(|known| *known == id).unwrap_or_else(|| {
            seen.push(id);
            seen.len() - 1
        });
        format!("(id #{})", position + 1)
    })
    .into_owned()
}

/// Where the port is deliberately stricter than PHP (`docs/framework-notes.md`, decision D4): PHP's
/// own answer is pinned in the fixture; the port answers the tool error `answer`.
fn deviation(name: &str) -> Option<&'static str> {
    match name {
        "issues_update_title_256_is_a_500_in_php"
        | "issues_update_title_501_is_refused"
        | "issues_update_plan_failing_title_saves_no_plan" => {
            Some("The title field must not be greater than 255 characters.")
        }
        _ => None,
    }
}

async fn send(app: &Application, data: &PhpDataset, case: &Value) -> Value {
    app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
    call(
        app,
        data.user(case["as"].as_str().unwrap()),
        case["tool"].as_str().unwrap(),
        case["arguments"].clone(),
    )
    .await
}

/// Runs the case `name` of `cases` after the cases before it and compares the answer and the rows
/// it left behind with PHP's.
pub async fn assert_write_case(app: &Application, cases: &[Value], name: &str) -> laravel::Result<()> {
    let data = Box::pin(issues_write_world(app)).await?;
    let position = cases
        .iter()
        .position(|case| case["name"] == name)
        .expect("a fixture case");
    for earlier in &cases[..position] {
        Box::pin(send(app, &data, earlier)).await;
    }
    let case = &cases[position];
    let reply = Box::pin(send(app, &data, case)).await;
    let expected = &super::fork::expected_response(case);

    if let Some(answer) = deviation(name) {
        assert!(
            expected.get("error").is_some() || text(expected) != answer,
            "{name}: the fixture still records PHP's answer"
        );
        assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
        assert_eq!(text(&reply["result"]), answer, "{name}: the documented deviation");
    } else if let Some(error) = expected.get("error") {
        assert_eq!(reply.get("error"), Some(error), "{name}: {reply}");
        assert_eq!(reply["id"], 1, "{name}: the error carries the request id");
    } else {
        let actual = &reply["result"];
        assert!(reply.get("error").is_none(), "{name}: {reply}");
        assert_eq!(actual["isError"], expected["isError"], "{name}: isError of {actual}");
        let expected_text = text(expected);
        match serde_json::from_str::<Value>(expected_text) {
            Ok(expected_payload) if expected_payload.is_object() || expected_payload.is_array() => {
                let actual_payload =
                    super::fork::without_additions(case, normalize(&payload(actual), "root"), &expected_payload);
                if let Some(found) = first_difference(&actual_payload, &expected_payload, "") {
                    panic!("{name}: {found}");
                }
                assert_eq!(keys(&actual_payload), keys(&expected_payload), "{name}: key order");
            }
            _ => assert_eq!(ordinal_ids(text(actual)), expected_text, "{name}"),
        }
    }

    let mut snapshots = Vec::new();
    for identifier in named_issues(&case["arguments"]) {
        let snapshot = Box::pin(snapshot(&data, &identifier)).await?;
        if !snapshot.is_null() {
            snapshots.push(snapshot);
        }
    }
    if let Some(found) = first_difference(&Value::Array(snapshots), &case["snapshots"], "") {
        panic!("{name}: the rows the call left behind differ at {found}");
    }
    Ok(())
}
