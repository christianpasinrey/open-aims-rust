//! Lock order of the initiative writes. Every write that reads rows depending on an initiative (its
//! stamp, its parent, the links that decide the next `sort_order`) takes the initiative's row first,
//! so two requests on the same initiative are serialized there and not at a child row: `update`,
//! `attach_project` (new link and move) and `detach_project`.
//!
//! A test shares one connection, so a deadlock cannot happen here. What can be checked is how the
//! locks are taken, through the `before_executing` hook: the first statement after the start of the
//! call's outermost transaction is the initiative's `FOR UPDATE`. The hooks are process-wide: its own
//! test binary, one test.

mod support;

use std::sync::Mutex;

use app::modules::initiatives::models::{Initiative, InitiativeProject};
use app::modules::projects::models::Project;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// Every statement in order: `initiative lock`, `begin {level}`, `query: ..`.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn first_in_the_transaction(statements: &[String], what: &str) {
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
        "initiative lock",
        "{what}: the first statement of the transaction must lock the initiative: {statements:#?}"
    );
}

#[laravel::test]
async fn every_initiative_write_locks_the_initiative_first(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let initiative = create!(Initiative::factory() { workspace_id: a.workspace.id, slug: "locked" }).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, name: "P" }).await?;
    let other = create!(Project::factory() { workspace: &a.workspace, name: "Q" }).await?;
    create!(InitiativeProject::factory() { initiative_id: initiative.id, project_id: other.id }).await?;
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        let entry = if sql.contains("for update") && sql.contains("from `initiatives`") {
            "initiative lock".to_owned()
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

    let slug = initiative.slug.clone();
    let requests = [
        (
            "update",
            app.patch(format!("/initiatives/{slug}")),
            json!({ "state": "completed", "parent_initiative_id": initiative.id }),
        ),
        (
            "attach a new project",
            app.post(format!("/initiatives/{slug}/projects")),
            json!({ "project_id": project.id }),
        ),
        (
            "attach one already attached",
            app.post(format!("/initiatives/{slug}/projects")),
            json!({ "project_id": project.id }),
        ),
    ];
    for (what, request, body) in requests {
        STATEMENTS.lock().unwrap().clear();
        let response = request.acting_as(&a.user).json(body).await;
        assert_eq!(response.status().as_u16(), 302, "{what}");
        first_in_the_transaction(&STATEMENTS.lock().unwrap(), what);
    }

    STATEMENTS.lock().unwrap().clear();
    let response = app
        .delete(format!("/initiatives/{slug}/projects/{}", project.id))
        .acting_as(&a.user)
        .await;
    assert_eq!(response.status().as_u16(), 302, "detach");
    first_in_the_transaction(&STATEMENTS.lock().unwrap(), "detach");
    Ok(())
}
