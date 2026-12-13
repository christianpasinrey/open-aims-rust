//! The statements write paths run, seen through the process-wide query hooks.
//!
//! - Write paths read the labels they are given in one query, however many there are (whole-phase
//!   review M10): the web `PATCH /issues/{identifier}` checks every label id at once,
//!   `activity::record` loads the added and removed labels at once, and `labels-ensure` looks every
//!   name the case-insensitive match missed up in one query under the team lock. Only the
//!   statements on `labels` are counted: the rows each label adds (a join row, an activity row, a
//!   label) are writes PHP makes one by one too, and the door checks each written row.
//! - Team creation locks its workspace's row before it reads or writes any team (task 3.11, D54).
//! - The join rows of a row created in the same call go through `attach_new`: no locking read of
//!   the join table (task 3.11).
//!
//! Its own test binary: each test registers the hooks on its application and they all write to one
//! [`STATEMENTS`], so the tests take [`SERIAL`].

mod support;

use std::sync::Mutex;

use app::modules::issues::activity::{self, snapshot};
use app::modules::teams::models::{IssueLabel, Label, Team};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use support::mcp::{call_tool, payload};
use support::two_workspaces;

/// Every statement (lower case) since the last [`take`], and `begin {level}` when a transaction or a
/// savepoint starts.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// One test at a time: they share the hooks and [`STATEMENTS`].
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn install_hooks() {
    db::manager().before_executing(|query| {
        STATEMENTS.lock().unwrap().push(query.sql.to_lowercase());
        Ok(())
    });
    db::manager().before_starting_transaction(|_, level| {
        STATEMENTS.lock().unwrap().push(format!("begin {level}"));
        Ok(())
    });
}

fn take() -> Vec<String> {
    std::mem::take(&mut *STATEMENTS.lock().unwrap())
}

fn is_begin(statement: &str) -> bool {
    statement.starts_with("begin ")
}

fn on_labels(statements: Vec<String>) -> Vec<String> {
    statements
        .into_iter()
        .filter(|statement| is_begin(statement) || statement.contains("`labels`"))
        .collect()
}

/// The reads of `labels` before the first transaction of the request starts (the validation of the
/// ids, before `save_edit`).
fn reads_before_the_write(statements: &[String]) -> usize {
    statements
        .iter()
        .take_while(|statement| !is_begin(statement))
        .filter(|statement| statement.starts_with("select"))
        .count()
}

#[laravel::test]
async fn label_reads_do_not_grow_with_the_labels(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    let (a, _b) = two_workspaces(&app).await?;
    let mut labels = Vec::new();
    for n in 0..6 {
        labels.push(create!(Label::factory() { team: &a.team, name: format!("label {n}") }).await?);
    }
    let ids: Vec<u64> = labels.iter().map(|label| label.id).collect();
    install_hooks();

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
        web.push(reads_before_the_write(&on_labels(take())));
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
            on_labels(take())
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
        let lookups = on_labels(take())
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

/// The position of the workspace lock (`select .. from workspaces .. for update`) in `statements`,
/// after checking that no statement on `teams` comes before it.
fn workspace_lock(statements: &[String], what: &str) -> usize {
    let lock = statements
        .iter()
        .position(|statement| statement.contains("from `workspaces`") && statement.contains("for update"))
        .unwrap_or_else(|| panic!("{what}: no workspace lock: {statements:#?}"));
    let teams_first = statements[..lock]
        .iter()
        .find(|statement| statement.contains("`teams`"));
    assert!(
        teams_first.is_none(),
        "{what}: a teams statement before the workspace lock: {teams_first:?}"
    );
    lock
}

/// For a team creation that is its own transaction: nothing but transaction starts runs in it before
/// the workspace lock (its snapshot opens after the lock).
fn assert_workspace_lock_comes_first(statements: &[String], what: &str) {
    let lock = workspace_lock(statements, what);
    let begin = statements[..lock]
        .iter()
        .position(|statement| is_begin(statement))
        .unwrap_or_else(|| panic!("{what}: the lock is outside a transaction: {statements:#?}"));
    let between: Vec<&String> = statements[begin..lock]
        .iter()
        .filter(|statement| !is_begin(statement))
        .collect();
    assert!(
        between.is_empty(),
        "{what}: statements before the workspace lock: {between:#?}"
    );
}

/// Task 3.11 (D54): every caller of `create_team_with` locks the workspace row before any statement
/// on `teams`: `POST /teams` and `teams-create` as the first statement of their transaction, and
/// onboarding (`POST /workspaces`) right after `create_workspace`, on the row its own transaction
/// has just inserted.
#[laravel::test]
async fn team_creation_locks_the_workspace_first(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    let (a, _b) = two_workspaces(&app).await?;
    install_hooks();

    take();
    let response = app
        .post("/teams")
        .acting_as(&a.user)
        .from("/workspace/teams")
        .json(json!({ "name": "Design" }))
        .await;
    assert_eq!(response.status().as_u16(), 302, "{}", response.text());
    assert_workspace_lock_comes_first(&take(), "POST /teams");

    take();
    let created = call_tool(&app, &a.user, "teams-create", json!({ "name": "Marketing" })).await;
    assert_eq!(payload(&created)["key"], "MAR", "{created}");
    assert_workspace_lock_comes_first(&take(), "teams-create");

    take();
    let response = app
        .post("/workspaces")
        .acting_as(&a.user)
        .json(json!({ "name": "Acme" }))
        .await;
    assert_eq!(response.status().as_u16(), 302, "{}", response.text());
    let statements = take();
    let lock = workspace_lock(&statements, "onboarding");
    let inserted = statements[..lock]
        .iter()
        .position(|statement| statement.starts_with("insert into `workspaces`"));
    assert!(
        inserted.is_some(),
        "onboarding: the workspace is inserted before its lock"
    );
    Ok(())
}

/// Task 3.11: `issues-create` with labels and `POST /projects` with teams attach the join rows of
/// the row they just created through `attach_new`: no locking read of `issue_labels` or
/// `project_teams` (the gap lock concurrent creates deadlocked on).
#[laravel::test]
async fn new_rows_get_their_join_rows_without_a_locking_read(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    let (a, _b) = two_workspaces(&app).await?;
    create!(Label::factory() { team: &a.team, name: "bug" }).await?;
    // The fixture's issues AAA-1 to AAA-3 were made by the factory, not through the counter.
    let mut team = a.team.clone();
    update!(team { issue_counter: 3_u64 }).await?;
    install_hooks();

    take();
    let created = call_tool(
        &app,
        &a.user,
        "issues-create",
        json!({ "team_key": "AAA", "title": "labelled", "labels": ["bug"], "skip_scrum": true, "skip_plan": true }),
    )
    .await;
    assert_eq!(payload(&created)["labels_applied"], json!(["bug"]), "{created}");
    let issue_labels = take()
        .into_iter()
        .filter(|statement| statement.contains("from `issue_labels`") && statement.contains("for update"))
        .collect::<Vec<_>>();

    take();
    let response = app
        .post("/projects")
        .acting_as(&a.user)
        .json(json!({ "name": "Roadmap", "team_keys": ["AAA"] }))
        .await;
    assert_eq!(response.status().as_u16(), 302, "{}", response.text());
    let project_teams = take()
        .into_iter()
        .filter(|statement| statement.contains("from `project_teams`") && statement.contains("for update"))
        .collect::<Vec<_>>();

    assert_eq!(
        (issue_labels, project_teams),
        (Vec::<String>::new(), Vec::<String>::new()),
        "locking reads of the join tables"
    );
    Ok(())
}

/// Task 4.1 (D73): a label edit of an existing issue (web `PATCH /issues/{identifier}`, `issues-update`)
/// locks the issue as the first statement of its outermost transaction, then reads the issue's links
/// plainly under that lock (`sync_locked`): no `FOR UPDATE` on `issue_labels`, whose gap every
/// label-less issue above the highest labelled one shares.
#[laravel::test]
async fn label_edits_read_the_links_plainly_under_the_issue_lock(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    let (a, _b) = two_workspaces(&app).await?;
    let bug = create!(Label::factory() { team: &a.team, name: "bug" }).await?;
    install_hooks();

    let mut runs = Vec::new();
    take();
    let response = app
        .patch(format!("/issues/AAA-{}", a.issues[0].number))
        .acting_as(&a.user)
        .json(json!({ "labels": [bug.id] }))
        .await;
    assert_eq!(response.status().as_u16(), 302, "{}", response.text());
    runs.push(("PATCH", take()));
    let updated = call_tool(
        &app,
        &a.user,
        "issues-update",
        json!({ "identifier": format!("AAA-{}", a.issues[1].number), "labels": ["bug"], "skip_plan": true }),
    )
    .await;
    assert_eq!(updated["isError"], false, "{updated}");
    runs.push(("issues-update", take()));

    for (what, statements) in runs {
        // The outermost transaction that writes the link.
        let insert = statements
            .iter()
            .position(|statement| statement.starts_with("insert into `issue_labels`"))
            .unwrap_or_else(|| panic!("{what}: no link written: {statements:#?}"));
        let begin = statements[..insert]
            .iter()
            .rposition(|statement| statement == "begin 0")
            .unwrap_or_else(|| panic!("{what}: no transaction: {statements:#?}"));
        let first = statements[begin + 1..]
            .iter()
            .find(|statement| !is_begin(statement))
            .unwrap_or_else(|| panic!("{what}: an empty transaction"));
        assert!(
            first.contains("from `issues`") && first.contains("for update"),
            "{what}: the issue lock comes first: {statements:#?}"
        );
        let locking: Vec<&String> = statements
            .iter()
            .filter(|statement| statement.contains("from `issue_labels`") && statement.contains("for update"))
            .collect();
        assert!(locking.is_empty(), "{what}: a locking read of the links: {locking:#?}");
        assert!(
            statements
                .iter()
                .any(|statement| statement.starts_with("insert into `issue_labels`")),
            "{what}: the link is written: {statements:#?}"
        );
    }
    Ok(())
}

/// Task 4.1 (D76): `DELETE /issues/{identifier}/resources/{id}` locks the issue as the first statement
/// of its transaction, and reads the resource inside it, after the lock.
#[laravel::test]
async fn an_issue_resource_delete_locks_the_issue_first(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    let (a, _b) = two_workspaces(&app).await?;
    let issue = format!("AAA-{}", a.issues[0].number);
    app.post(format!("/issues/{issue}/resources"))
        .acting_as(&a.user)
        .json(json!({ "type": "link", "name": "x", "url": "https://example.test/x" }))
        .await
        .assert_redirect();
    let resource = a
        .door()
        .await?
        .query::<app::modules::issues::models::IssueResource>()
        .first()
        .await?
        .expect("the resource");
    install_hooks();
    take();
    let response = app
        .delete(format!("/issues/{issue}/resources/{}", resource.id))
        .acting_as(&a.user)
        .await;
    assert_eq!(response.status().as_u16(), 302, "{}", response.text());
    let statements = take();
    let delete = statements
        .iter()
        .position(|statement| statement.starts_with("delete from `issue_resources`"))
        .unwrap_or_else(|| panic!("no delete: {statements:#?}"));
    let begin = statements[..delete]
        .iter()
        .rposition(|statement| statement == "begin 0")
        .unwrap_or_else(|| panic!("the delete is outside a transaction: {statements:#?}"));
    let inside = statements[begin + 1..delete]
        .iter()
        .filter(|statement| !is_begin(statement))
        .collect::<Vec<_>>();
    assert!(
        inside.first().is_some_and(|first| first.contains("from `issues`") && first.contains("for update")),
        "the issue lock comes first: {statements:#?}"
    );
    assert!(
        inside
            .iter()
            .skip(1)
            .any(|statement| {
                statement.starts_with("select")
                    && statement.contains("from `issue_resources`")
                    && !statement.contains("for update")
            }),
        "the resource is read after the lock: {statements:#?}"
    );
    Ok(())
}

/// Task 3.11 fix round 1 (review m4): the key of a team created without one is chosen with ONE read
/// of the workspace's keys that start with the base, under the workspace lock, however many suffixes
/// are taken (PHP's sequence probes each candidate: up to 999 reads while the workspace waits).
#[laravel::test]
async fn a_generated_team_key_is_chosen_with_one_read(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    let (a, _b) = two_workspaces(&app).await?;
    for n in 1..=20 {
        let key = if n == 1 { "DES".to_owned() } else { format!("DES{n}") };
        create!(Team::factory() { workspace: &a.workspace, key: key.as_str(), name: key.as_str() }).await?;
    }
    install_hooks();

    take();
    let created = call_tool(&app, &a.user, "teams-create", json!({ "name": "Design" })).await;
    assert_eq!(payload(&created)["key"], "DES21", "{created}");
    let statements = take();
    let lock = workspace_lock(&statements, "teams-create");
    let insert = statements
        .iter()
        .position(|statement| statement.starts_with("insert into `teams`"))
        .expect("the team insert");
    let key_reads = statements[lock..insert]
        .iter()
        .filter(|statement| statement.starts_with("select") && statement.contains("from `teams`"))
        .count();
    assert_eq!(
        key_reads,
        1,
        "key reads under the workspace lock: {:#?}",
        &statements[lock..insert]
    );
    Ok(())
}
