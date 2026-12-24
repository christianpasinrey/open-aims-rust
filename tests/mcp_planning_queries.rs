//! Three things about the planning tools that need the process-wide statement hooks, so they share
//! one test and one binary (a second test would see the first one's statements):
//!
//! * `board-overview`, `cycles-get`, `cycles-list`, `initiatives-list` and `views-list` run a fixed
//!   number of queries: more teams, states, projects, cycles, issues, members, labels, initiatives
//!   or views add none, and the numbers are the documented ones.
//! * Lock order of `cycles-create`: the team row is the first statement of the transaction;
//!   `initiatives-create` has no row to lock yet, its insert comes first.
//! * Atomicity: a failure of the insert leaves nothing, and releases the number it would have taken.

mod support;

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::initiatives::models::{Initiative, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectTeam};
use app::modules::teams::models::{Label, Team, WorkflowState};
use app::modules::views::models::IssueView;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, ZonedDateTime};
use serde_json::{Value, json};
use support::mcp::{call, call_tool, payload};
use support::{WsFixture, join, two_workspaces};

static QUERIES: AtomicUsize = AtomicUsize::new(0);
/// Every statement in order: `team lock`, `begin {level}`, `query: ..`.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
const OFF: u8 = 0;
const CYCLE_INSERT: u8 = 1;
const INITIATIVE_INSERT: u8 = 2;
/// The insert goes through and the statement after it is refused: the write is done when the call fails.
const CYCLE_AFTER_INSERT: u8 = 3;
const INITIATIVE_AFTER_INSERT: u8 = 4;
static INJECT: AtomicU8 = AtomicU8::new(OFF);
static REFUSE_NEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn now() -> ZonedDateTime {
    laravel::now()
}

/// Adds `rows` of everything the tools read to `a`: members, teams (with states, labels, cycles),
/// projects (with leads, teams, issues in several states), initiatives, views, and cycles of the
/// fixture's own team with issues assigned to the new members.
async fn grow(a: &WsFixture, start: usize, rows: usize) -> laravel::Result<()> {
    let ws = a.door().await?;
    for n in start..start + rows {
        let person = create!(User::factory() {}).await?;
        join(&a.workspace, &person, "member").await?;
        let team = create!(Team::factory() { workspace: &a.workspace, name: format!("T{n:03}"), key: format!("T{n}") })
            .await?;
        for (position, kind) in [(0_u16, "backlog"), (1, "started"), (2, "completed")] {
            create!(WorkflowState::factory() { team: &team, name: format!("S{n}-{position}"), kind: kind, position: position })
                .await?;
        }
        create!(Label::factory() { team: &team, name: format!("label-{n}") }).await?;
        for (number, from, to) in [(1_u32, -20, -10), (2, -2, 5), (3, 7, 14)] {
            create!(Cycle::factory() {
                team: &team, number: number, name: format!("C{n}-{number}"),
                starts_at: now() + from.days(), ends_at: now() + to.days(),
            })
            .await?;
        }
        let project = create!(Project::factory() {
            workspace: &a.workspace, name: format!("Project {n:03}"), slug: format!("project-{n:03}"),
            lead_user_id: person.id,
        })
        .await?;
        ws.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[team.id, a.team.id])
            .await?;
        // The cycle of the fixture's team: current, with issues in three states and three assignees.
        let cycle = create!(Cycle::factory() {
            team: &a.team, number: (100 + n) as u32, name: format!("Cycle {}", 100 + n),
            starts_at: now() - (n as i64 + 1).days(), ends_at: now() + 5.days(),
        })
        .await?;
        for (k, state) in [2_usize, 3, 4].into_iter().enumerate() {
            Issue::factory()
                .in_team(&a.team, &a.states[state], &a.user)
                .create()
                .number((1000 + n * 10 + k) as u64)
                .project_id(project.id)
                .cycle_id(cycle.id)
                .assignee_user_id(person.id)
                .estimate(1.5_f64)
                .await?;
        }
        let initiative = Initiative::factory()
            .create()
            .workspace_id(a.workspace.id)
            .name(format!("Initiative {n:03}"))
            .slug(format!("i-{n:03}"))
            .owner_user_id(person.id)
            .await?;
        create!(InitiativeProject::factory() { initiative_id: initiative.id, project_id: project.id }).await?;
        create!(IssueView::factory() {
            workspace_id: a.workspace.id, owner_user_id: person.id, name: format!("View {n:03}"),
            scope: if n % 2 == 0 { "workspace" } else { "team" },
        })
        .await?;
    }
    Ok(())
}

async fn queries_of(app: &Application, user: &User, tool: &str, arguments: Value) -> (usize, Value) {
    QUERIES.store(0, Ordering::SeqCst);
    let answer = call_tool(app, user, tool, arguments).await;
    assert_eq!(answer["isError"], false, "{tool}: {answer}");
    (QUERIES.swap(0, Ordering::SeqCst), payload(&answer))
}

/// The first statement after the start of the call's outermost transaction.
fn first_in_the_transaction(statements: &[String], what: &str) -> String {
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
    statements[begin + 1..]
        .iter()
        .find(|statement| level(statement).is_none())
        .unwrap_or_else(|| panic!("{what}: an empty transaction"))
        .clone()
}

#[laravel::test]
async fn the_planning_tools_run_a_fixed_number_of_queries_lock_the_team_first_and_write_atomically(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    db::listen(|_| {
        QUERIES.fetch_add(1, Ordering::SeqCst);
    });
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        if REFUSE_NEXT.swap(false, Ordering::SeqCst) {
            return Err(laravel::Error::msg("injected failure after the insert"));
        }
        let inserts = |table: &str| sql.starts_with("insert into") && sql.contains(table);
        match INJECT.load(Ordering::SeqCst) {
            CYCLE_AFTER_INSERT if inserts("`cycles`") => REFUSE_NEXT.store(true, Ordering::SeqCst),
            INITIATIVE_AFTER_INSERT if inserts("`initiatives`") => REFUSE_NEXT.store(true, Ordering::SeqCst),
            _ => {}
        }
        let refuse = match INJECT.load(Ordering::SeqCst) {
            CYCLE_INSERT => sql.starts_with("insert into") && sql.contains("`cycles`"),
            INITIATIVE_INSERT => sql.starts_with("insert into") && sql.contains("`initiatives`"),
            _ => false,
        };
        if refuse {
            return Err(laravel::Error::msg("injected failure"));
        }
        let entry = if sql.contains("for update") && sql.contains("from `teams`") {
            "team lock".to_owned()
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

    // ---- query counts: one set of rows, then twenty-one ----
    let tools: [(&str, Value); 5] = [
        ("board-overview", json!({})),
        ("cycles-get", json!({ "team_key": "AAA", "number": 100 })),
        ("cycles-list", json!({ "team_key": "AAA" })),
        ("initiatives-list", json!({})),
        ("views-list", json!({})),
    ];
    grow(&a, 0, 1).await?;
    let mut small = Vec::new();
    for (tool, arguments) in &tools {
        small.push(queries_of(&app, &a.user, tool, arguments.clone()).await);
    }
    grow(&a, 1, 20).await?;
    // The cycle itself grows too: more issues, more assignees.
    let cycle = Cycle::query().filter(Cycle::number.eq(100_u32)).first().await?.unwrap();
    for k in 0..20_u64 {
        let person = create!(User::factory() {}).await?;
        join(&a.workspace, &person, "member").await?;
        Issue::factory()
            .in_team(&a.team, &a.states[(2 + k % 3) as usize], &a.user)
            .create()
            .number(5000 + k)
            .cycle_id(cycle.id)
            .assignee_user_id(person.id)
            .await?;
    }
    let mut big = Vec::new();
    for (tool, arguments) in &tools {
        big.push(queries_of(&app, &a.user, tool, arguments.clone()).await);
    }
    let counts: Vec<(&str, usize, usize)> = tools
        .iter()
        .zip(small.iter().zip(&big))
        .map(|((tool, _), ((one, _), (many, _)))| (*tool, *one, *many))
        .collect();
    eprintln!("queries: {counts:?}");

    // The answers grew, the queries did not.
    assert_eq!(big[0].1["teams"].as_array().unwrap().len(), 22);
    assert_eq!(big[0].1["projects"].as_array().unwrap().len(), 21);
    assert_eq!(big[1].1["issues"].as_array().unwrap().len(), 23);
    assert_eq!(big[2].1["count"], 21);
    assert_eq!(big[3].1["count"], 21);
    assert_eq!(big[4].1["count"], 21);
    for (tool, one, many) in &counts {
        assert_eq!(one, many, "{tool}: the queries depend on the rows");
    }
    // The documented numbers (shared middleware and the note of when the user was seen included): a change that adds a fixed query shows here.
    assert_eq!(
        counts.iter().map(|(_, one, _)| *one).collect::<Vec<_>>(),
        [13, 15, 6, 8, 6],
        "the documented query counts: board-overview, cycles-get, cycles-list, initiatives-list, views-list"
    );

    // ---- lock order ----
    STATEMENTS.lock().unwrap().clear();
    let made = call_tool(
        &app,
        &a.user,
        "cycles-create",
        json!({ "team_key": "AAA", "starts_at": "2030-01-01", "ends_at": "2030-01-14" }),
    )
    .await;
    assert_eq!(made["isError"], false, "{made}");
    let statements = STATEMENTS.lock().unwrap().clone();
    assert_eq!(
        first_in_the_transaction(&statements, "cycles-create"),
        "team lock",
        "the team is the first statement of the transaction: {statements:#?}"
    );
    STATEMENTS.lock().unwrap().clear();
    let made = call_tool(&app, &a.user, "initiatives-create", json!({ "name": "Locked" })).await;
    assert_eq!(made["isError"], false, "{made}");
    let statements = STATEMENTS.lock().unwrap().clone();
    if statements.iter().any(|statement| statement.starts_with("begin ")) {
        assert!(
            first_in_the_transaction(&statements, "initiatives-create").starts_with("query: insert into `initiatives`"),
            "the insert is the only write: {statements:#?}"
        );
    }

    // ---- atomicity: a refused insert leaves nothing and holds no number ----
    let cycles = Cycle::query().count().await?;
    let initiatives = Initiative::query().count().await?;
    let highest = Cycle::query()
        .filter(Cycle::team_id.eq(a.team.id))
        .order_by(Cycle::number.desc())
        .value(Cycle::number)
        .await?
        .unwrap();
    INJECT.store(CYCLE_INSERT, Ordering::SeqCst);
    let refused = call(
        &app,
        &a.user,
        "cycles-create",
        json!({ "team_key": "AAA", "starts_at": "2031-01-01", "ends_at": "2031-01-14" }),
    )
    .await;
    INJECT.store(OFF, Ordering::SeqCst);
    assert_eq!(refused["error"]["code"], -32603, "{refused}");
    assert_eq!(Cycle::query().count().await?, cycles, "no cycle");
    let again = payload(
        &call_tool(
            &app,
            &a.user,
            "cycles-create",
            json!({ "team_key": "AAA", "starts_at": "2031-01-01", "ends_at": "2031-01-14" }),
        )
        .await,
    );
    assert_eq!(
        again["number"],
        highest + 1,
        "the number the failed call would have taken is free"
    );

    INJECT.store(INITIATIVE_INSERT, Ordering::SeqCst);
    let refused = call(&app, &a.user, "initiatives-create", json!({ "name": "Refused" })).await;
    INJECT.store(OFF, Ordering::SeqCst);
    assert_eq!(refused["error"]["code"], -32603, "{refused}");
    assert_eq!(Initiative::query().count().await?, initiatives, "no initiative");

    // The failure comes after the insert: the row is written when the call fails, and must not stay.
    INJECT.store(CYCLE_AFTER_INSERT, Ordering::SeqCst);
    let refused = call(
        &app,
        &a.user,
        "cycles-create",
        json!({ "team_key": "AAA", "starts_at": "2032-01-01", "ends_at": "2032-01-14" }),
    )
    .await;
    INJECT.store(OFF, Ordering::SeqCst);
    REFUSE_NEXT.store(false, Ordering::SeqCst);
    assert_eq!(refused["error"]["code"], -32603, "{refused}");
    assert_eq!(
        Cycle::query().count().await?,
        cycles + 1,
        "the failed create left no cycle (the earlier successful one is the only new row)"
    );
    INJECT.store(INITIATIVE_AFTER_INSERT, Ordering::SeqCst);
    let refused = call(&app, &a.user, "initiatives-create", json!({ "name": "Refused after" })).await;
    INJECT.store(OFF, Ordering::SeqCst);
    REFUSE_NEXT.store(false, Ordering::SeqCst);
    assert_eq!(refused["error"]["code"], -32603, "{refused}");
    assert_eq!(
        Initiative::query().count().await?,
        initiatives,
        "no initiative after a failure past the insert"
    );
    Ok(())
}
