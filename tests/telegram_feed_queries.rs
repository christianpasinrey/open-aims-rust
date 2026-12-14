//! The statements of the Telegram feed's batch (Phase 5, Task 5.11): which rows `enqueue` and the
//! flush lock, and in which order. One test in its own binary: the query listener is process-wide.

mod support;

use std::sync::{Arc, Mutex};

use app::core::workspace::EventScope;
use app::modules::telegram::models::TelegramBatch;
use app::modules::telegram::notify::{FlushTelegramBatch, enqueue};
use laravel::db;
use laravel::http::client;
use laravel::queue;
use laravel::testing::prelude::*;
use support::{WsFixture, two_workspaces};

fn configured() -> Application {
    app::testing::configure()
        .with_envs([("TELEGRAM_BOT_TOKEN", "123456:fake-telegram-token-value")])
        .create()
}

async fn scope_of(fixture: &WsFixture) -> laravel::Result<EventScope> {
    Ok(EventScope::for_row(&fixture.issues[0])
        .await?
        .expect("the issue's workspace"))
}

fn locks_workspace(sql: &str) -> bool {
    sql.to_lowercase().contains("for update") && sql.contains("from `workspaces`")
}

fn locks_batch(sql: &str) -> bool {
    sql.to_lowercase().contains("for update") && sql.contains("from `telegram_batches`")
}

#[laravel::test(app = configured)]
async fn only_the_first_event_of_a_batch_locks_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let _queue = queue::fake();
    let _http = client::fake().prevent_stray_requests();
    let statements = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = statements.clone();
    db::listen(move |query| log.lock().unwrap().push(query.sql.clone()));
    let taken = || std::mem::take(&mut *statements.lock().unwrap());

    // The first event: no batch yet, so the workspace row decides who creates it, before anything
    // else is read inside the transaction.
    let scope = scope_of(&a).await?;
    taken();
    enqueue(scope, "-100", "<b>one</b>", None).await?;
    let first = taken();
    let workspace_lock = first
        .iter()
        .position(|sql| locks_workspace(sql))
        .expect("a workspace lock");
    assert_eq!(first.iter().filter(|sql| locks_workspace(sql)).count(), 1, "{first:#?}");
    assert!(
        first[..workspace_lock]
            .iter()
            .filter(|sql| sql.contains("`telegram_batches`"))
            .count()
            <= 1,
        "only the look before the transaction comes first: {first:#?}"
    );
    assert!(
        first
            .iter()
            .any(|sql| sql.starts_with("insert into `telegram_batches`")),
        "{first:#?}"
    );

    // Every later event: the batch row, and never the workspace.
    for n in 0..2 {
        let scope = scope_of(&a).await?;
        taken();
        enqueue(scope, "-100", "<b>more</b>", None).await?;
        let later = taken();
        assert!(!later.iter().any(|sql| locks_workspace(sql)), "event {n}: {later:#?}");
        // The lock is the first statement after the look: nothing fixes the snapshot before it.
        let lock = later.iter().position(|sql| locks_batch(sql)).expect("a batch lock");
        let looks = later[..lock].iter().filter(|sql| sql.starts_with("select")).count();
        assert_eq!(looks, 1, "event {n}: {later:#?}");
    }

    // The flush: the batch row first, never the workspace.
    let batch = a
        .door()
        .await?
        .query::<TelegramBatch>()
        .first()
        .await?
        .expect("the batch");
    app.travel_to(batch.flush_at + laravel::time::ToSpan::seconds(1));
    taken();
    app.job(FlushTelegramBatch { batch_id: batch.id })
        .await
        .assert_succeeded();
    let flush = taken();
    assert!(!flush.iter().any(|sql| locks_workspace(sql)), "{flush:#?}");
    let lock = flush.iter().position(|sql| locks_batch(sql)).expect("a batch lock");
    assert!(
        !flush[..lock]
            .iter()
            .any(|sql| sql.contains("`telegram_pending_events`")),
        "the events are read after the lock: {flush:#?}"
    );
    assert!(a.door().await?.query::<TelegramBatch>().first().await?.is_none());
    Ok(())
}
