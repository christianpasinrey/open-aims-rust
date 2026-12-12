//! `board-issues` and `issues-get` run a fixed number of queries: more issues, labels, comments,
//! relations, children, projects or cycles add none (every related model is read once, with its
//! ids batched, and matched in memory).
//!
//! Its own test binary: the query listener is process-wide, so no other test may run beside it.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::{Comment, Issue, IssueRelation};
use app::modules::projects::models::Project;
use app::modules::teams::models::{IssueLabel, Label};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call_tool, payload};
use support::{WsFixture, join, two_workspaces};

static QUERIES: AtomicUsize = AtomicUsize::new(0);

/// Adds `rows` issues to `AAA`, each with its own assignee, project, cycle, label, comment and
/// relations to `AAA-1`, and makes each a child of `AAA-1`.
async fn grow(a: &WsFixture, start: usize, rows: usize) -> laravel::Result<()> {
    let first = &a.issues[0];
    for n in start..start + rows {
        let member = create!(User::factory() {}).await?;
        join(&a.workspace, &member, "member").await?;
        let project = create!(Project::factory() { workspace: &a.workspace, creator_user_id: a.user.id }).await?;
        let cycle = create!(Cycle::factory() { team: &a.team }).await?;
        let label = create!(Label::factory() { team: &a.team, name: format!("label {n}") }).await?;
        let issue = Issue::factory()
            .in_team(&a.team, &a.states[(n % 5) + 1], &a.user)
            .create()
            .number(100 + n as u64)
            .assignee_user_id(member.id)
            .project_id(project.id)
            .cycle_id(cycle.id)
            .parent_issue_id(first.id)
            .await?;
        for issue_id in [issue.id, first.id] {
            create!(IssueLabel::factory() { issue_id: issue_id, label_id: label.id }).await?;
        }
        create!(Comment::factory() { issue_id: first.id, user_id: member.id }).await?;
        for (source, target, kind) in [(first.id, issue.id, "blocks"), (issue.id, first.id, "related")] {
            create!(IssueRelation::factory() { source_issue_id: source, target_issue_id: target, kind: kind }).await?;
        }
    }
    Ok(())
}

async fn queries_of(app: &Application, user: &User, tool: &str, arguments: Value) -> (usize, Value) {
    QUERIES.store(0, Ordering::SeqCst);
    let answer = call_tool(app, user, tool, arguments).await;
    (QUERIES.swap(0, Ordering::SeqCst), payload(&answer))
}

/// The queries of `GET /issues` (the team's page) and the number of issues it lists.
async fn page_queries(app: &Application, user: &User) -> (usize, usize) {
    QUERIES.store(0, Ordering::SeqCst);
    let response = app.get("/issues").acting_as(user).await;
    let queries = QUERIES.swap(0, Ordering::SeqCst);
    assert_eq!(response.status().as_u16(), 200, "{}", response.text());
    let listed = response.assert_inertia().page().props["issues"]
        .as_array()
        .expect("the issues prop")
        .len();
    (queries, listed)
}

#[laravel::test]
async fn the_number_of_queries_does_not_grow_with_the_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    db::listen(|_| {
        QUERIES.fetch_add(1, Ordering::SeqCst);
    });

    grow(&a, 0, 1).await?;
    let (board_one, listed_one) = queries_of(&app, &a.user, "board-issues", json!({})).await;
    let (get_one, got_one) = queries_of(&app, &a.user, "issues-get", json!({ "identifier": "AAA-1" })).await;
    let (inbox_one, _) = queries_of(&app, &a.user, "inbox-list", json!({})).await;
    let (search_one, _) = queries_of(&app, &a.user, "search", json!({ "query": "AAA" })).await;
    let (list_one, list_rows_one) = queries_of(&app, &a.user, "issues-list", json!({})).await;
    let (index_one, index_rows_one) = page_queries(&app, &a.user).await;
    grow(&a, 1, 20).await?;
    let (board_many, listed_many) = queries_of(&app, &a.user, "board-issues", json!({})).await;
    let (get_many, got_many) = queries_of(&app, &a.user, "issues-get", json!({ "identifier": "AAA-1" })).await;
    let (inbox_many, _) = queries_of(&app, &a.user, "inbox-list", json!({})).await;
    let (search_many, _) = queries_of(&app, &a.user, "search", json!({ "query": "AAA" })).await;
    let (list_many, list_rows_many) = queries_of(&app, &a.user, "issues-list", json!({})).await;
    let (index_many, index_rows_many) = page_queries(&app, &a.user).await;

    assert_eq!(
        (list_rows_one["count"].clone(), list_rows_many["count"].clone()),
        (json!(4), json!(24))
    );
    // Review 2.11 N4: the page listed the grown rows too.
    assert_eq!((index_rows_one, index_rows_many), (4, 24), "GET /issues lists the rows");
    assert_eq!(listed_one["count"], 4);
    assert_eq!(listed_many["count"], 24, "the rows are there");
    assert_eq!(got_one["children"].as_array().unwrap().len(), 1);
    assert_eq!(got_many["children"].as_array().unwrap().len(), 21);
    assert_eq!(got_many["comments"].as_array().unwrap().len(), 21);

    assert_eq!(board_one, board_many, "board-issues: the queries depend on the rows");
    assert_eq!(get_one, get_many, "issues-get: the queries depend on the rows");
    assert_eq!(inbox_one, inbox_many, "inbox-list: the queries depend on the rows");
    assert_eq!(search_one, search_many, "search: the queries depend on the rows");
    // Close-out fix wave (task review M2): the two surfaces whose assignee loading changed.
    assert_eq!(list_one, list_many, "issues-list: the queries depend on the rows");
    assert_eq!(index_one, index_many, "GET /issues: the queries depend on the rows");
    eprintln!(
        "queries: board-issues {board_one}, issues-get {get_one}, inbox-list {inbox_one}, search {search_one}, \
         issues-list {list_one}, GET /issues {index_one}"
    );
    Ok(())
}
