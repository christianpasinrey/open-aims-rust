//! Lock order of the project writes (review 3.2, M2). Every write under a project takes the
//! project's row first and its children after: `save_project_edit` (project), `add_milestone` and
//! `save_milestone_edit` (project, then milestone). Task 3.3's trash takes the project and then
//! updates the milestones; a milestone edit that took the milestone first and met the project
//! through the activity row's foreign key would wait for it while the trash waits for the
//! milestone: a deadlock.
//!
//! A test shares one connection, so the deadlock itself cannot happen here. What can be checked is
//! how the locks are taken, through the `before_executing` hook: the first statement after the
//! start of the call's outermost transaction is the project's `FOR UPDATE`, and in a milestone edit
//! the milestone's comes after it. The hooks are process-wide: its own test binary, one test.

mod support;

use std::sync::Mutex;

use app::modules::cycles::models::{Cycle, CycleResource};
use app::modules::projects::models::{Project, ProjectMilestone, ProjectResource, ProjectTeam};
use app::modules::teams::models::Label;
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// Every statement in order: `project lock`, `milestone lock`, `begin {level}`, `query: ..`.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn first_in_the_transaction(statements: &[String], what: &str, lock: &str) -> usize {
    let level = |statement: &String| {
        statement
            .strip_prefix("begin ")
            .map(|level| level.parse::<usize>().unwrap())
    };
    let outermost = statements
        .iter()
        .filter_map(level)
        .min()
        .unwrap_or_else(|| panic!("{what}: no transaction: {statements:#?}"));
    let begin = statements
        .iter()
        .position(|statement| level(statement) == Some(outermost))
        .unwrap();
    let first = statements[begin + 1..]
        .iter()
        .position(|statement| level(statement).is_none())
        .unwrap_or_else(|| panic!("{what}: an empty transaction"));
    assert_eq!(
        statements[begin + 1 + first],
        lock,
        "{what}: the first statement of the transaction must be `{lock}`: {statements:#?}"
    );
    begin + 1 + first
}

#[laravel::test]
async fn every_project_write_locks_the_project_first(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, name: "Old" }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project, name: "M1" }).await?;
    // Task 3.3: the project carries the team of the label it attaches.
    a.door()
        .await?
        .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    let label = create!(Label::factory() { team: &a.team, name: "locked" }).await?;
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        let entry = if sql.contains("for update") && sql.starts_with("select `project_milestones`.") {
            "milestone lock".to_owned()
        } else if sql.contains("for update") && sql.starts_with("select `projects`.") {
            "project lock".to_owned()
        } else if sql.contains("for update") && sql.starts_with("select `cycles`.") {
            "cycle lock".to_owned()
        } else {
            format!("query: {sql}")
        };
        STATEMENTS.lock().unwrap().push(entry);
        Ok(())
    });
    db::manager().before_starting_transaction(|_, level| {
        STATEMENTS.lock().unwrap().push(format!("begin {level}"));
        Ok(())
    });

    let slug = project.slug.clone();

    // Task 3.5: the resources of a project lock the project first, those of a cycle the cycle.
    let cycle = create!(Cycle::factory() { team: &a.team, number: 1_u32 }).await?;
    let project_resource = create!(ProjectResource::factory() { project_id: project.id }).await?;
    let cycle_resource = create!(CycleResource::factory() { cycle_id: cycle.id }).await?;
    let link = json!({ "type": "link", "name": "x", "url": "https://example.test/x" });
    let cycle_uri = format!("/cycles/1/resources?team={}", a.team.key);
    let resource_requests = [
        (
            "project link add",
            "project lock",
            app.post(format!("/projects/{slug}/resources")).json(link.clone()),
        ),
        (
            "project file add",
            "project lock",
            app.post(format!("/projects/{slug}/resources"))
                .attach("file", Attachment::from_data("hello\n", "notes.txt"))
                .form([("type", "file")]),
        ),
        (
            "project resource remove",
            "project lock",
            app.delete(format!("/projects/{slug}/resources/{}", project_resource.id)),
        ),
        ("cycle link add", "cycle lock", app.post(&cycle_uri).json(link)),
        (
            "cycle file add",
            "cycle lock",
            app.post(&cycle_uri)
                .attach("file", Attachment::from_data("hello\n", "notes.txt"))
                .form([("type", "file")]),
        ),
        (
            "cycle resource remove",
            "cycle lock",
            app.delete(format!("/cycles/1/resources/{}?team={}", cycle_resource.id, a.team.key)),
        ),
    ];
    for (what, lock, request) in resource_requests {
        STATEMENTS.lock().unwrap().clear();
        let response = request.acting_as(&a.user).await;
        assert_eq!(response.status().as_u16(), 302, "{what}");
        let statements = STATEMENTS.lock().unwrap().clone();
        let at = first_in_the_transaction(&statements, what, lock);
        // Task 4.1 (3.13 m7): the cycle resource is found with a plain read under the locked cycle, and
        // only the row found is then read `FOR UPDATE` (a current read, so a concurrent delete is seen):
        // an id from the URL that names no resource of the cycle never reaches a locking read.
        if what == "cycle resource remove" {
            let on_resources = |locking: bool| {
                statements[at..].iter().position(|statement| {
                    statement.starts_with("query: select `cycle_resources`.")
                        && statement.contains("for update") == locking
                })
            };
            let plain = on_resources(false).unwrap_or_else(|| panic!("{what}: no plain read: {statements:#?}"));
            let locking = on_resources(true).unwrap_or_else(|| panic!("{what}: no row lock: {statements:#?}"));
            assert!(
                plain < locking,
                "{what}: the plain read, then the row lock: {statements:#?}"
            );
        }
    }

    let requests = [
        (
            "project edit",
            app.patch(format!("/projects/{slug}")),
            json!({ "name": "Renamed" }),
        ),
        (
            "milestone add",
            app.post(format!("/projects/{slug}/milestones")),
            json!({ "name": "M2" }),
        ),
        (
            "milestone edit",
            app.patch(format!("/projects/{slug}/milestones/{}", milestone.id)),
            json!({ "name": "Renamed", "completed": true }),
        ),
        // Task 3.3.
        (
            "member add",
            app.post(format!("/projects/{slug}/members")),
            json!({ "user_id": a.user.id }),
        ),
        (
            "member remove",
            app.delete(format!("/projects/{slug}/members/{}", a.user.id)),
            json!({}),
        ),
        (
            "label attach",
            app.post(format!("/projects/{slug}/labels")),
            json!({ "label_id": label.id }),
        ),
        (
            "label detach",
            app.delete(format!("/projects/{slug}/labels/{}", label.id)),
            json!({}),
        ),
        ("trash", app.delete(format!("/projects/{slug}")), json!({})),
        ("restore", app.post(format!("/projects/{slug}/restore")), json!({})),
        ("trash again", app.delete(format!("/projects/{slug}")), json!({})),
        ("force delete", app.delete(format!("/projects/{slug}/force")), json!({})),
    ];
    for (what, request, body) in requests {
        STATEMENTS.lock().unwrap().clear();
        let response = request.acting_as(&a.user).json(body).await;
        assert_eq!(response.status().as_u16(), 302, "{what}");
        let statements = STATEMENTS.lock().unwrap().clone();
        let at = first_in_the_transaction(&statements, what, "project lock");
        // Task 4.1 (D73): the label attach reads the project's links plainly under the project's lock
        // (`attach_locked`): no `FOR UPDATE` on `project_labels`, whose gap every label-less project
        // above the highest labelled one shares.
        if what == "label attach" {
            let locking: Vec<&String> = statements
                .iter()
                .filter(|statement| statement.contains("from `project_labels`") && statement.contains("for update"))
                .collect();
            assert!(locking.is_empty(), "{what}: a locking read of the links: {locking:#?}");
            assert!(
                statements
                    .iter()
                    .any(|statement| statement.starts_with("query: insert into `project_labels`")),
                "{what}: the link is written: {statements:#?}"
            );
        }
        if what == "milestone edit" {
            let milestone_lock = statements
                .iter()
                .position(|statement| statement == "milestone lock")
                .unwrap_or_else(|| panic!("{what}: the milestone is locked: {statements:#?}"));
            assert!(at < milestone_lock, "{what}: project, then milestone: {statements:#?}");
        }
    }

    // Task 3.9: the tools take the same locks. `projects-update` and `projects-add-milestone` lock the
    // project as the first statement of their outermost transaction (the plan and the activity come
    // after it); `projects-create` has no row to lock yet, its first statement is the insert.
    let tooled = create!(Project::factory() { workspace: &a.workspace, name: "Tooled" }).await?;
    let tool_calls = [
        (
            "projects-update",
            json!({ "slug": tooled.slug, "name": "Renamed", "plan_content": "plan" }),
        ),
        (
            "projects-update, no plan",
            json!({ "slug": tooled.slug, "state": "completed", "skip_plan": true }),
        ),
        (
            "projects-add-milestone",
            json!({ "project_slug": tooled.slug, "name": "M3" }),
        ),
    ];
    for (what, arguments) in tool_calls {
        let tool = what.split(',').next().unwrap();
        STATEMENTS.lock().unwrap().clear();
        let answer = support::mcp::call_tool(&app, &a.user, tool, arguments).await;
        assert_eq!(answer["isError"], false, "{what}: {answer}");
        first_in_the_transaction(&STATEMENTS.lock().unwrap().clone(), what, "project lock");
    }
    STATEMENTS.lock().unwrap().clear();
    let made = support::mcp::call_tool(
        &app,
        &a.user,
        "projects-create",
        json!({ "name": "Made by tool", "team_keys": [a.team.key], "skip_scrum": true, "plan_content": "plan" }),
    )
    .await;
    assert_eq!(made["isError"], false, "{made}");
    let statements = STATEMENTS.lock().unwrap().clone();
    let begin = statements
        .iter()
        .rposition(|statement| statement == "begin 0")
        .expect("a transaction");
    let first = statements[begin + 1..]
        .iter()
        .find(|statement| !statement.starts_with("begin "))
        .expect("a statement in it");
    assert!(
        first.starts_with("query: insert into `projects`"),
        "projects-create: the project insert comes first: {statements:#?}"
    );
    let insert = statements.iter().position(|statement| statement == first).unwrap();
    let lock = statements
        .iter()
        .position(|statement| statement == "project lock")
        .expect("the plan locks the project");
    assert!(
        insert < lock,
        "projects-create: the plan locks the project it just created: {statements:#?}"
    );
    Ok(())
}
