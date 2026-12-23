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
//!
//! It also checks that the issue lock is the FIRST statement of the transaction of `issues-update`
//! (with a plan) and of `issues-link` (task 2.9): the plan-version read and the existing-edge read
//! are plain reads, which are current only when no plain read opened the transaction's snapshot
//! before the lock (`plans::attach::attach_issue_plan`'s precondition).
//!
//! The hooks are process-wide: its own test binary, one test.

mod support;

use std::sync::Mutex;

use app::modules::issues::models::Issue;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::mcp::call_tool;
use support::php_dataset::php_dataset;

/// Every statement, in the order it ran: `lock: ..` for a locking read of `issues`, `write` for an
/// update of it, `begin {level}` when a transaction or savepoint starts, `query: ..` otherwise.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Panics unless the first issue lock of the call is the first statement of its transaction: no
/// statement between the `begin` that opened that transaction (the outermost one the call started)
/// and the lock.
fn assert_issue_lock_comes_first(statements: &[String], what: &str) {
    let lock = statements
        .iter()
        .position(|statement| statement.starts_with("lock:"))
        .unwrap_or_else(|| panic!("{what}: no issue lock: {statements:#?}"));
    let level = |statement: &String| {
        statement
            .strip_prefix("begin ")
            .map(|level| level.parse::<usize>().unwrap())
    };
    let outermost = statements
        .iter()
        .filter_map(level)
        .min()
        .unwrap_or_else(|| panic!("{what}: no transaction"));
    let begin = statements[..lock]
        .iter()
        .rposition(|statement| level(statement) == Some(outermost))
        .unwrap_or_else(|| panic!("{what}: the issue lock is outside the call's transaction: {statements:#?}"));
    let between: Vec<&String> = statements[begin + 1..lock]
        .iter()
        .filter(|statement| level(statement).is_none())
        .collect();
    assert!(
        between.is_empty(),
        "{what}: statements ran in the transaction before the issue lock: {between:#?}"
    );
}

#[laravel::test]
async fn issues_update_with_a_parent_locks_both_issues_in_ascending_id_order(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    // Two pairs of issues, in each one lower and one higher than the other whichever the order they are named in.
    let todo = data.a.state("Todo").clone();
    for number in [50, 51, 52, 53] {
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
        } else {
            STATEMENTS.lock().unwrap().push(format!("query: {sql}"));
        }
        Ok(())
    });
    db::manager().before_starting_transaction(|_, level| {
        STATEMENTS.lock().unwrap().push(format!("begin {level}"));
        Ok(())
    });

    // The parent has the higher id, then the lower one. Two pairs: one alone would close a loop.
    for (number, parent) in [(50, "ENG-51"), (53, "ENG-52")] {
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
            .any(|statement| statement.starts_with("lock:") && statement.contains(" in (")),
        "no pair lock without a parent"
    );

    // The issue lock opens the transaction that reads the plan versions, and the one that reads
    // the existing edge.
    STATEMENTS.lock().unwrap().clear();
    let reply = call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-50", "plan_content": "A plan", "plan_format": "md" }),
    )
    .await;
    assert_eq!(reply["isError"], false, "{reply}");
    assert_issue_lock_comes_first(&STATEMENTS.lock().unwrap().clone(), "issues-update with a plan");

    STATEMENTS.lock().unwrap().clear();
    let reply = call_tool(
        &app,
        &data.a.user,
        "issues-link",
        json!({ "from": "ENG-51", "to": "ENG-50", "type": "related" }),
    )
    .await;
    assert_eq!(reply["isError"], false, "{reply}");
    assert_issue_lock_comes_first(&STATEMENTS.lock().unwrap().clone(), "issues-link");
    Ok(())
}
