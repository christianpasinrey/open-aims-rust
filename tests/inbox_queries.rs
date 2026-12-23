//! `GET /inbox` reads a fixed number of rows' worth of queries whatever the feed's size. One test in
//! its own binary: the query listener is process-wide, so no other test may run beside it.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::User;
use app::modules::issues::models::{Comment, Issue, IssueActivity};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::{join, two_workspaces};

#[laravel::test]
async fn the_inbox_runs_the_same_queries_for_one_row_and_for_twenty_one(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let queries = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&queries);
    db::listen(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let other = User::factory().create().await?;
    join(&a.workspace, &other, "member").await?;

    // Row one: a comment by someone else on an assigned issue, a change on an issue created for them.
    let mut number = 100;
    let mut add = async |count: usize| -> laravel::Result<()> {
        for _ in 0..count {
            number += 1;
            let assigned = Issue::factory()
                .in_team(&a.team, &a.states[1], &other)
                .create()
                .number(number)
                .assignee_user_id(a.user.id)
                .await?;
            number += 1;
            let created = Issue::factory()
                .in_team(&a.team, &a.states[2], &a.user)
                .create()
                .number(number)
                .assignee_user_id(other.id)
                .await?;
            create!(IssueActivity::factory() {
                issue_id: created.id,
                actor_user_id: other.id,
                kind: "status_changed",
                payload: serde_json::json!({ "to": { "id": a.states[3].id } }),
            })
            .await?;
            create!(Comment::factory() { issue_id: assigned.id, user_id: other.id, body: "<b>hi</b>" }).await?;
        }
        Ok(())
    };

    add(1).await?;
    let count = async |preview: &str| {
        // The first time an issue is opened its read mark is inserted; from then on it is updated.
        app.get(format!("/inbox{preview}")).acting_as(&a.user).await.assert_ok();
        let before = queries.load(Ordering::SeqCst);
        let response = app.get(format!("/inbox{preview}")).acting_as(&a.user).await;
        response.assert_ok();
        queries.load(Ordering::SeqCst) - before
    };
    let one = count("").await;
    let one_with_preview = count("?preview=AAA-101").await;
    add(20).await?;
    let twenty_one = count("").await;
    let twenty_one_with_preview = count("?preview=AAA-101").await;

    assert!(one > 0, "the listener sees the queries");
    assert_eq!(one, twenty_one, "the feed's queries do not grow with its rows");
    assert_eq!(one_with_preview, twenty_one_with_preview);
    Ok(())
}
