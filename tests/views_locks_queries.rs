//! Two things about the views and favourites routes that need the process-wide statement hook, so
//! they share one test and one binary:
//!
//! * `GET /views` runs a fixed number of queries: more views, owners and teams add none.
//! * Lock order of `POST /favourites/toggle` (decision D41): the caller's membership row is the
//!   first statement of the transaction, before the favourite rows are read; a view edit and the
//!   flag flips lock the view's row first.
//!
//! A test shares one connection, so a race itself cannot happen here (`tests/real_server.rs` has the
//! live one); what can be checked is how the statements are ordered.

mod support;

use std::sync::Mutex;

use app::models::User;
use app::modules::views::models::IssueView;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use support::{WsFixture, join, two_workspaces};

/// Every statement in order: `member lock`, `view lock`, `begin {level}`, `query: ..`.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn statements() -> Vec<String> {
    STATEMENTS.lock().unwrap().clone()
}

fn queries(statements: &[String]) -> usize {
    statements
        .iter()
        .filter(|statement| statement.starts_with("query: ") || statement.ends_with(" lock"))
        .count()
}

/// The first statement after the start of the outermost transaction.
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

async fn grow(a: &WsFixture, start: usize, rows: usize) -> laravel::Result<()> {
    for n in start..start + rows {
        let member = create!(User::factory() {}).await?;
        join(&a.workspace, &member, "member").await?;
        let team = create!(app::modules::teams::models::Team::factory() {
            workspace: &a.workspace,
            key: format!("V{n}"),
        })
        .await?;
        for (scope, team_id) in [("personal", None), ("team", Some(team.id)), ("workspace", None)] {
            create!(IssueView::factory() {
                workspace_id: a.workspace.id,
                owner_user_id: if scope == "personal" { a.user.id } else { member.id },
                name: format!("{scope} {n}"),
                scope: scope,
                team_id: team_id,
            })
            .await?;
        }
    }
    Ok(())
}

#[laravel::test]
async fn the_index_runs_a_fixed_number_of_queries_and_the_writes_lock_in_order(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        let entry = if sql.contains("for update") && sql.contains("from `workspace_members`") {
            "member lock".to_owned()
        } else if sql.contains("for update") && sql.contains("from `issue_views`") {
            "view lock".to_owned()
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

    // ---- the list ----
    grow(&a, 0, 2).await?;
    STATEMENTS.lock().unwrap().clear();
    app.get("/views").acting_as(&a.user).await.assert_ok();
    let small = queries(&statements());
    grow(&a, 2, 20).await?;
    STATEMENTS.lock().unwrap().clear();
    app.get("/views").acting_as(&a.user).await.assert_ok();
    let large = queries(&statements());
    eprintln!("GET /views: {small} queries");
    assert_eq!(
        small,
        large,
        "the number of queries grew with the views: {:#?}",
        statements()
    );

    // ---- the toggle ----
    let mine = IssueView::query()
        .filter(IssueView::name.eq("personal 0"))
        .first()
        .await?
        .unwrap();
    let page = json!({ "kind": "inbox", "href": "/inbox", "label": "Inbox" });
    let view = json!({ "kind": "view", "href": "/views/1", "label": "V", "target_id": mine.id });
    for (what, body) in [
        ("page on", page.clone()),
        ("page off", page),
        ("view on", view.clone()),
        ("view off", view),
    ] {
        STATEMENTS.lock().unwrap().clear();
        let response = app.post("/favourites/toggle").acting_as(&a.user).json(body).await;
        response.assert_ok();
        let all = statements();
        assert_eq!(
            first_in_the_transaction(&all, what),
            "member lock",
            "{what}: the membership row is locked first: {all:#?}"
        );
        let lock = all.iter().position(|s| s == "member lock").unwrap();
        let reads_favourites = all.iter().position(|s| s.contains("from `user_favourites`")).unwrap();
        assert!(lock < reads_favourites, "{what}: lock, then read the rows: {all:#?}");
    }

    // ---- the favourite's removal and the views' own writes ----
    for (what, request, body) in [
        (
            "view edit",
            app.patch(format!("/views/{}", mine.id)),
            json!({ "name": "Renamed" }),
        ),
        ("view flag", app.post(format!("/views/{}/favorite", mine.id)), json!({})),
    ] {
        STATEMENTS.lock().unwrap().clear();
        let response = request.acting_as(&a.user).json(body).await;
        assert_eq!(response.status().as_u16(), 302, "{what}");
        let all = statements();
        assert_eq!(
            first_in_the_transaction(&all, what),
            "view lock",
            "{what}: the view's row is locked first: {all:#?}"
        );
    }

    // ---- the removal of a favourite: the membership first, then the row is read again under it ----
    let favourite = create!(app::modules::favourites::models::UserFavourite::factory() {
        workspace: &a.workspace,
        user: &a.user,
        label: "Gone soon",
        href: "/gone-soon",
    })
    .await?;
    STATEMENTS.lock().unwrap().clear();
    let response = app
        .delete(format!("/favourites/{}", favourite.id))
        .acting_as(&a.user)
        .await;
    assert_eq!(response.status().as_u16(), 302);
    let all = statements();
    assert_eq!(
        first_in_the_transaction(&all, "favourite removal"),
        "member lock",
        "the membership row is locked first: {all:#?}"
    );
    let lock = all.iter().position(|s| s == "member lock").unwrap();
    assert!(
        all[lock..].iter().any(|s| s.contains("from `user_favourites`")),
        "the favourite is read again under the lock: {all:#?}"
    );
    Ok(())
}
