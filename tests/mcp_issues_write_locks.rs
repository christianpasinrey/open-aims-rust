//! Lock order of the write tools. `issues-link` locks its two issues in ascending id order; an
//! `issues-update` that sets a parent must lock its two issues (the one it writes and the new
//! parent) in the same order, or the two tools can wait for each other: the foreign key on
//! `parent_issue_id` needs a shared lock on the parent when the issue is updated, and MySQL kills
//! one of the two with error 1213.
//!
//! A test shares one connection, so the deadlock itself cannot happen here (task 2.9 runs it on a
//! real server). What can be checked is how the locks are taken, through the `before_executing`
//! hook (the bound values are not visible to it): the pair is locked by ONE statement,
//! `... WHERE id IN (?, ?) ORDER BY id FOR UPDATE`, which InnoDB serves in ascending primary key
//! order whichever of the two is the parent, and that statement runs before the first `UPDATE`.
//! The hook is process-wide: its own test binary.

mod support;

use std::sync::Mutex;

use app::modules::issues::models::Issue;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::mcp::call_tool;
use support::php_dataset::php_dataset;

/// The statements that matter, in the order they ran: locking reads of `issues` and writes to it.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[laravel::test]
async fn issues_update_with_a_parent_locks_both_issues_in_ascending_id_order(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    // Two issues, one lower and one higher than the other whichever the order they are named in.
    let todo = data.a.state("Todo").clone();
    for number in [50, 51] {
        Issue::factory()
            .in_team(&data.a.team, &todo, &data.a.user)
            .create()
            .number(number)
            .await?;
    }
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        if sql.contains("for update") && sql.contains("from `issues`") {
            STATEMENTS.lock().unwrap().push(format!("lock: {sql}"));
        } else if sql.starts_with("update `issues`") {
            STATEMENTS.lock().unwrap().push("write".to_owned());
        }
        Ok(())
    });

    // The parent has the higher id, then the lower one.
    for (number, parent) in [(50, "ENG-51"), (51, "ENG-50")] {
        STATEMENTS.lock().unwrap().clear();
        let reply = call_tool(
            &app,
            &data.a.user,
            "issues-update",
            json!({ "identifier": format!("ENG-{number}"), "parent": parent, "skip_plan": true }),
        )
        .await;
        assert_eq!(reply["isError"], false, "{reply}");

        let statements = STATEMENTS.lock().unwrap().clone();
        let first_write = statements
            .iter()
            .position(|statement| statement == "write")
            .expect("a write");
        let pair = statements[..first_write]
            .iter()
            .find(|statement| statement.contains(" in (") && statement.contains("order by `issues`.`id`"))
            .unwrap_or_else(|| {
                panic!("the two issues are locked by one ordered statement before the write: {statements:?}")
            });
        assert!(pair.starts_with("lock:"));
    }

    // Without a parent there is only the one issue to lock.
    STATEMENTS.lock().unwrap().clear();
    call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-50", "title": "No parent", "skip_plan": true }),
    )
    .await;
    assert!(
        !STATEMENTS
            .lock()
            .unwrap()
            .iter()
            .any(|statement| statement.contains(" in (")),
        "no pair lock without a parent"
    );
    Ok(())
}
