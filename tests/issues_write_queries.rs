//! Write paths read the labels they are given in one query, however many there are (whole-phase
//! review M10): the web `PATCH /issues/{identifier}` checks every label id at once,
//! `activity::record` loads the added and removed labels at once, and `labels-ensure` looks every
//! name the case-insensitive match missed up in one query under the team lock.
//!
//! Only the statements on `labels` are counted: the rows each label adds (a join row, an activity
//! row, a label) are writes PHP makes one by one too, and the door checks each written row.
//!
//! Its own test binary: the hooks are process-wide, so no other test may run beside it.

mod support;

use std::sync::Mutex;

use app::modules::issues::activity::{self, snapshot};
use app::modules::teams::models::{IssueLabel, Label};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use support::mcp::{call_tool, payload};
use support::two_workspaces;

/// Every statement on `labels` since the last [`take`], and `begin` when a transaction or a
/// savepoint starts.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn take() -> Vec<String> {
    std::mem::take(&mut *STATEMENTS.lock().unwrap())
}

/// The reads of `labels` before the first transaction of the request starts (the validation of the
/// ids, before `save_edit`).
fn reads_before_the_write(statements: &[String]) -> usize {
    statements
        .iter()
        .take_while(|statement| *statement != "begin")
        .filter(|statement| statement.starts_with("select"))
        .count()
}

#[laravel::test]
async fn label_reads_do_not_grow_with_the_labels(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mut labels = Vec::new();
    for n in 0..6 {
        labels.push(create!(Label::factory() { team: &a.team, name: format!("label {n}") }).await?);
    }
    let ids: Vec<u64> = labels.iter().map(|label| label.id).collect();
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        if sql.contains("`labels`") {
            STATEMENTS.lock().unwrap().push(sql);
        }
        Ok(())
    });
    db::manager().before_starting_transaction(|_, _| {
        STATEMENTS.lock().unwrap().push("begin".to_owned());
        Ok(())
    });

    // The web route's `exists` check of the ids.
    let mut web = Vec::new();
    for (issue, ids) in [(&a.issues[0], &ids[..1]), (&a.issues[1], &ids[..])] {
        take();
        let response = app
            .patch(format!("/issues/AAA-{}", issue.number))
            .acting_as(&a.user)
            .json(json!({ "labels": ids }))
            .await;
        assert_eq!(response.status().as_u16(), 302, "{}", response.text());
        web.push(reads_before_the_write(&take()));
        let linked = a
            .door()
            .await?
            .query::<IssueLabel>()
            .filter(IssueLabel::issue_id.eq(issue.id))
            .count()
            .await?;
        assert_eq!(linked, ids.len() as u64, "the labels are linked");
    }

    // `activity::record`: one label added, then five more beside the one AAA-1 has.
    let ws = a.door().await?;
    let mut recorded = Vec::new();
    for (issue, ids) in [(&a.issues[2], &ids[..1]), (&a.issues[0], &ids[..])] {
        let before = snapshot(&ws, issue).await?;
        ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
            .sync(ids)
            .await?;
        take();
        activity::record(&ws, issue, &before, Some(a.user.id)).await?;
        recorded.push(
            take()
                .iter()
                .filter(|statement| statement.starts_with("select"))
                .count(),
        );
    }

    // `labels-ensure`: the collation lookup of the names the lower-case match missed.
    let mut ensured = Vec::new();
    for names in [
        vec!["new 0"],
        vec!["new 1", "new 2", "new 3", "new 4", "new 5", "new 6"],
    ] {
        take();
        let answer = call_tool(
            &app,
            &a.user,
            "labels-ensure",
            json!({ "team_key": "AAA", "labels": names }),
        )
        .await;
        assert_eq!(payload(&answer)["created"], json!(names), "{answer}");
        let lookups = take()
            .iter()
            .filter(|statement| statement.starts_with("select") && statement.contains("lock in share mode"))
            .count();
        ensured.push(lookups);
    }
    eprintln!("label reads: PATCH {web:?}, activity::record {recorded:?}, labels-ensure lookups {ensured:?}");
    // Each pair: one label or name, then six (five for the record). Equal means one query for all.
    assert_eq!(
        [web[0], recorded[0], ensured[0]],
        [web[1], recorded[1], ensured[1]],
        "[PATCH label checks, activity::record label loads, labels-ensure lookups] grow with the labels"
    );
    Ok(())
}
