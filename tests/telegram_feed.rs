//! The Telegram feed's delivery (Phase 5, Task 5.3): the listeners on `Created<IssueActivity>`,
//! `Created<Comment>` and `Created<ProjectActivity>`, the batch (`enqueue`), `FlushTelegramBatch`
//! and `SendTelegramMessage` (`src/modules/telegram/notify.rs`). PHP's cases keep their names:
//! `TelegramBatcherTest` (4), `FlushTelegramBatchJobTest` (5), `IssueMentionResolverTest` (7) and the
//! delivery cases of `TelegramFeedTest` (its formatter cases are `tests/telegram_format.rs`).
//!
//! D92: a workspace has a chat only when it names one (no global channel), so the PHP cases that
//! rely on the global channel run here with the workspace's own chat.

mod support;

use app::core::workspace::EventScope;
use app::models::User;
use app::modules::issues::models::{Comment, IssueActivity};
use app::modules::projects::models::{Project, ProjectActivity};
use app::modules::telegram::models::{TelegramBatch, TelegramPendingEvent};
use app::modules::telegram::notify::{FlushTelegramBatch, SendTelegramMessage, enqueue};
use app::modules::workspaces::models::Workspace;
use laravel::http::client;
use laravel::model::{Fill, Model, create};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::mcp::call_tool;
use support::{WsFixture, join, two_workspaces};

const TOKEN: &str = "123456:fake-telegram-token-value";

fn configured() -> Application {
    app::testing::configure()
        .with_envs([("TELEGRAM_BOT_TOKEN", TOKEN)])
        .create()
}

#[derive(Fill)]
#[fills(Workspace)]
struct SettingsEdit {
    name: String,
    settings: Option<Value>,
}

/// Turns the feed on for the fixture's workspace, with a chat of its own.
async fn enable(fixture: &WsFixture, chat: &str) -> laravel::Result<()> {
    let chat = chat.to_owned();
    fixture
        .door()
        .await?
        .update_workspace_with(move |locked| SettingsEdit {
            name: locked.name.clone(),
            settings: Some(json!({ "telegram": { "enabled": true, "chat_id": chat } })),
        })
        .await?;
    Ok(())
}

fn at(text: &str) -> Timestamp {
    text.parse().expect("a timestamp")
}

/// The scope of the fixture's workspace, opened as a listener opens it: from one of its rows.
async fn scope_of(fixture: &WsFixture) -> laravel::Result<EventScope> {
    Ok(EventScope::for_row(&fixture.issues[0])
        .await?
        .expect("the issue's workspace"))
}

async fn batch_of(fixture: &WsFixture) -> laravel::Result<Option<TelegramBatch>> {
    fixture.door().await?.query::<TelegramBatch>().first().await
}

async fn events_of(fixture: &WsFixture) -> laravel::Result<Vec<TelegramPendingEvent>> {
    fixture
        .door()
        .await?
        .query::<TelegramPendingEvent>()
        .order_by(TelegramPendingEvent::id)
        .get()
        .await
}

// ---------------------------------------------------------------------------------------------
// PHP's TelegramBatcherTest.
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn creates_a_batch_and_a_pending_event_without_sending_immediately(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let queue = queue::fake();
    let http = client::fake().prevent_stray_requests();
    enqueue(scope_of(&a).await?, "-100WS", "🆕 evento", Some("@ana")).await?;

    let batch = batch_of(&a).await?.expect("a batch");
    assert_eq!(batch.chat_id, "-100WS");
    let events = events_of(&a).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].html, "🆕 evento");
    assert_eq!(events[0].mention.as_deref(), Some("@ana"));
    queue.assert_pushed_times::<FlushTelegramBatch>(1);
    queue.assert_pushed_where::<FlushTelegramBatch>(|job| job.batch_id == batch.id);
    queue.assert_not_pushed::<SendTelegramMessage>();
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = configured)]
async fn sets_flush_at_to_now_plus_window_for_the_first_event(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let _queue = queue::fake();
    app.travel_to(at("2026-05-30T12:00:00.700Z"));
    enqueue(scope_of(&a).await?, "-100WS", "a", None).await?;

    let batch = batch_of(&a).await?.expect("a batch");
    assert_eq!(batch.flush_at, at("2026-05-30T12:01:00Z"));
    assert_eq!(
        batch.first_event_at,
        at("2026-05-30T12:00:00Z"),
        "the second, never rounded up"
    );
    Ok(())
}

#[laravel::test(app = configured)]
async fn resets_flush_at_to_now_plus_window_on_a_second_event_within_the_window(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let queue = queue::fake();
    app.travel_to(at("2026-05-30T12:00:00Z"));
    enqueue(scope_of(&a).await?, "-100WS", "a", None).await?;
    app.travel_to(at("2026-05-30T12:00:30Z"));
    enqueue(scope_of(&a).await?, "-100OTHER", "b", None).await?;

    let batch = batch_of(&a).await?.expect("a batch");
    assert_eq!(batch.flush_at, at("2026-05-30T12:01:30Z"));
    assert_eq!(batch.first_event_at, at("2026-05-30T12:00:00Z"));
    assert_eq!(batch.chat_id, "-100OTHER", "the batch takes the latest chat, as PHP");
    assert_eq!(events_of(&a).await?.len(), 2);
    assert_eq!(
        a.door().await?.query::<TelegramBatch>().count().await?,
        1,
        "one batch per workspace"
    );
    queue.assert_pushed_times::<FlushTelegramBatch>(2);
    Ok(())
}

#[laravel::test(app = configured)]
async fn caps_flush_at_at_first_event_at_plus_max_wait_under_a_continuous_stream(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let _queue = queue::fake();
    app.travel_to(at("2026-05-30T12:00:00Z"));
    enqueue(scope_of(&a).await?, "-100WS", "a", None).await?;
    // 4m50s after the first event: now + 60s would be 12:05:50, but the cap is 12:05:00.
    app.travel_to(at("2026-05-30T12:04:50Z"));
    enqueue(scope_of(&a).await?, "-100WS", "b", None).await?;

    assert_eq!(
        batch_of(&a).await?.expect("a batch").flush_at,
        at("2026-05-30T12:05:00Z")
    );
    Ok(())
}

/// Each workspace has its own batch, and one's events never land in the other's.
#[laravel::test(app = configured)]
async fn leak_a_workspaces_events_go_to_its_own_batch(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let _queue = queue::fake();
    enqueue(scope_of(&a).await?, "-100A", "from a", None).await?;
    enqueue(scope_of(&b).await?, "-100B", "from b", None).await?;
    enqueue(scope_of(&a).await?, "-100A", "from a again", None).await?;

    let (batch_a, batch_b) = (batch_of(&a).await?.unwrap(), batch_of(&b).await?.unwrap());
    assert_ne!(batch_a.id, batch_b.id);
    assert_eq!(
        (batch_a.workspace_id, batch_b.workspace_id),
        (a.workspace.id, b.workspace.id)
    );
    let html = |events: Vec<TelegramPendingEvent>| events.into_iter().map(|event| event.html).collect::<Vec<_>>();
    assert_eq!(html(events_of(&a).await?), ["from a", "from a again"]);
    assert_eq!(html(events_of(&b).await?), ["from b"]);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// PHP's FlushTelegramBatchJobTest.
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn is_a_no_op_when_the_batch_no_longer_exists(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    app.job(FlushTelegramBatch { batch_id: 999_999 })
        .await
        .assert_succeeded();
    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test(app = configured)]
async fn reschedules_itself_when_the_window_has_not_elapsed_yet(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    app.travel_to(at("2026-05-30T12:00:00Z"));
    {
        let _queue = queue::fake();
        enqueue(scope_of(&a).await?, "-100WS", "a", None).await?;
    }
    let batch = batch_of(&a).await?.expect("a batch");
    let queue = queue::fake();
    app.travel_to(at("2026-05-30T12:00:20Z"));
    app.job(FlushTelegramBatch { batch_id: batch.id })
        .await
        .assert_succeeded();

    queue.assert_pushed_times::<FlushTelegramBatch>(1);
    queue.assert_pushed_where::<FlushTelegramBatch>(|job| job.batch_id == batch.id && job.delay() == 40.seconds());
    queue.assert_not_pushed::<SendTelegramMessage>();
    assert!(batch_of(&a).await?.is_some(), "the batch waits");
    assert_eq!(events_of(&a).await?.len(), 1);
    Ok(())
}

#[laravel::test(app = configured)]
async fn flushes_a_single_event_as_one_message_and_deletes_the_batch(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    app.travel_to(at("2026-05-30T12:00:00Z"));
    {
        let _queue = queue::fake();
        enqueue(scope_of(&a).await?, "-100WS", "🆕 <b>ENG-1</b> — Bug", Some("@ana")).await?;
    }
    let batch = batch_of(&a).await?.expect("a batch");
    let queue = queue::fake();
    app.travel_to(at("2026-05-30T12:01:00Z"));
    app.job(FlushTelegramBatch { batch_id: batch.id })
        .await
        .assert_succeeded();

    queue.assert_pushed_times::<SendTelegramMessage>(1);
    queue.assert_pushed_where::<SendTelegramMessage>(|job| {
        job.html == "🆕 <b>ENG-1</b> — Bug\n🔔 @ana" && job.chat_id == "-100WS"
    });
    queue.assert_not_pushed::<FlushTelegramBatch>();
    assert!(batch_of(&a).await?.is_none());
    assert!(events_of(&a).await?.is_empty());
    Ok(())
}

#[laravel::test(app = configured)]
async fn flushes_multiple_events_as_one_combined_message(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    app.travel_to(at("2026-05-30T12:00:00Z"));
    {
        let _queue = queue::fake();
        enqueue(scope_of(&a).await?, "-100WS", "first", None).await?;
        enqueue(scope_of(&a).await?, "-100WS", "second", Some("@ana")).await?;
        enqueue(scope_of(&b).await?, "-100B", "of b", None).await?;
    }
    let batch = batch_of(&a).await?.expect("a batch");
    let queue = queue::fake();
    app.travel_to(at("2026-05-30T12:10:00Z"));
    app.job(FlushTelegramBatch { batch_id: batch.id })
        .await
        .assert_succeeded();

    let expected = format!(
        "📦 <b>2 novedades</b> · {}\n\nfirst\n\nsecond\n🔔 @ana",
        a.workspace.name
    );
    queue.assert_pushed_times::<SendTelegramMessage>(1);
    queue.assert_pushed_where::<SendTelegramMessage>(|job| job.html == expected && job.chat_id == "-100WS");
    assert!(batch_of(&a).await?.is_none());
    assert_eq!(events_of(&b).await?.len(), 1, "B's batch is B's flush's");
    assert!(batch_of(&b).await?.is_some());
    Ok(())
}

/// PHP's `does nothing when telegram token is not configured`: the default test application has
/// no token.
#[laravel::test]
async fn does_nothing_when_telegram_token_is_not_configured(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let batch = create!(TelegramBatch::factory() {
        workspace_id: a.workspace.id,
        flush_at: at("2020-01-01T00:00:00Z"),
    })
    .await?;
    create!(TelegramPendingEvent::factory() { telegram_batch_id: batch.id }).await?;
    let queue = queue::fake();
    let http = client::fake().prevent_stray_requests();
    app.job(FlushTelegramBatch { batch_id: batch.id })
        .await
        .assert_succeeded();
    app.job(SendTelegramMessage {
        html: "x".to_owned(),
        chat_id: "-100WS".to_owned(),
    })
    .await
    .assert_succeeded();

    queue.assert_nothing_pushed();
    http.assert_nothing_sent();
    assert!(batch_of(&a).await?.is_some(), "kept for when a token is set");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// SendTelegramMessage (PHP's TelegramFeedTest: "posts the message...", "posts to an explicit chat
// id when given") and D98.
// ---------------------------------------------------------------------------------------------

fn message() -> SendTelegramMessage {
    SendTelegramMessage {
        html: "🆕 <b>ENG-1</b> — Bug".to_owned(),
        chat_id: "-100WS".to_owned(),
    }
}

#[laravel::test(app = configured)]
async fn posts_the_message_to_the_telegram_send_message_endpoint(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("api.telegram.org/*", json!({ "ok": true }))
        .prevent_stray_requests();
    app.job(message()).await.assert_succeeded();

    http.assert_sent_count(1);
    http.assert_sent(|request| {
        request.method() == laravel::http::Method::POST
            && request.url() == format!("https://api.telegram.org/bot{TOKEN}/sendMessage")
            && request.data()
                == json!({
                    "chat_id": "-100WS",
                    "text": "🆕 <b>ENG-1</b> — Bug",
                    "parse_mode": "HTML",
                    "disable_web_page_preview": true,
                })
    });
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_failure_that_may_pass_is_tried_again_after_ten_seconds(app: Application) -> laravel::Result<()> {
    for answer in [500, 502, 429] {
        let http = client::fake()
            .with("api.telegram.org/*", answer)
            .prevent_stray_requests();
        app.job(message()).await.assert_released_after(10.seconds());
        http.assert_sent_count(1);
    }
    let _http = client::fake().with("api.telegram.org/*", client::failed_connection());
    app.job(message()).await.assert_released_after(10.seconds());
    Ok(())
}

/// D98: a chat the bot is not in, HTML Telegram cannot parse.
#[laravel::test(app = configured)]
async fn an_answer_that_will_not_change_ends_the_job(app: Application) -> laravel::Result<()> {
    for answer in [400, 401, 403, 404] {
        let http = client::fake()
            .with("api.telegram.org/*", answer)
            .prevent_stray_requests();
        app.job(message()).await.assert_succeeded();
        http.assert_sent_count(1);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The listeners (PHP's TelegramFeedTest delivery cases and IssueMentionResolverTest).
// ---------------------------------------------------------------------------------------------

async fn activity(issue_id: u64, actor: Option<u64>, kind: &str, payload: Value) -> laravel::Result<IssueActivity> {
    create!(IssueActivity::factory() {
        issue_id: issue_id,
        actor_user_id: actor,
        kind: kind,
        payload: payload,
    })
    .await
}

#[laravel::test(app = configured)]
async fn dispatches_a_telegram_job_when_an_issue_activity_is_recorded(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let queue = queue::fake();
    let http = client::fake().prevent_stray_requests();
    activity(
        a.issues[0].id,
        Some(a.user.id),
        "status_changed",
        json!({ "from": { "name": "Todo" }, "to": { "name": "Done" } }),
    )
    .await?;

    let events = events_of(&a).await?;
    assert_eq!(events.len(), 1);
    let html = &events[0].html;
    let identifier = format!("{}-{}", a.team.key, a.issues[0].number);
    assert!(html.starts_with(&format!("🔄 <b>{identifier}</b> — ")), "{html}");
    assert!(html.contains("Estado: <code>Todo</code> → <code>Done</code>"), "{html}");
    assert!(
        html.contains(&format!("/issues/{identifier}\">ver incidencia</a> · ")),
        "{html}"
    );
    assert_eq!(events[0].mention, None);
    assert_eq!(batch_of(&a).await?.unwrap().chat_id, "-100WS");
    queue.assert_pushed_times::<FlushTelegramBatch>(1);
    http.assert_nothing_sent();
    Ok(())
}

/// PHP's `does not dispatch when telegram is not configured`: no token, nothing read or written.
#[laravel::test]
async fn does_not_dispatch_when_telegram_is_not_configured(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let queue = queue::fake();
    activity(a.issues[0].id, Some(a.user.id), "created", Value::Null).await?;
    assert!(batch_of(&a).await?.is_none());
    queue.assert_not_pushed::<FlushTelegramBatch>();
    Ok(())
}

#[laravel::test(app = configured)]
async fn does_not_post_issue_activity_when_the_workspace_has_telegram_disabled(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    // B has the feed; A does not, or has it without a chat of its own (D92: no global channel).
    enable(&b, "-100B").await?;
    let queue = queue::fake();
    activity(a.issues[0].id, Some(a.user.id), "created", Value::Null).await?;
    a.door()
        .await?
        .update_workspace_with(|locked| SettingsEdit {
            name: locked.name.clone(),
            settings: Some(json!({ "telegram": { "enabled": true } })),
        })
        .await?;
    activity(a.issues[0].id, Some(a.user.id), "created", Value::Null).await?;

    assert!(batch_of(&a).await?.is_none());
    assert!(batch_of(&b).await?.is_none(), "A's activity never reaches B's chat");
    queue.assert_not_pushed::<FlushTelegramBatch>();
    Ok(())
}

#[laravel::test(app = configured)]
async fn posts_issue_activity_with_the_resolved_chat_id_when_the_workspace_enables_telegram(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    enable(&a, "-100A").await?;
    enable(&b, "-100B").await?;
    let _queue = queue::fake();
    activity(a.issues[0].id, Some(a.user.id), "created", Value::Null).await?;
    activity(b.issues[0].id, Some(b.user.id), "archived", Value::Null).await?;

    assert_eq!(batch_of(&a).await?.unwrap().chat_id, "-100A");
    assert_eq!(batch_of(&b).await?.unwrap().chat_id, "-100B");
    let (of_a, of_b) = (events_of(&a).await?, events_of(&b).await?);
    assert_eq!((of_a.len(), of_b.len()), (1, 1));
    assert!(of_a[0].html.contains("Nueva incidencia") && of_b[0].html.contains("Archivada"));
    Ok(())
}

/// The kinds the formatter leaves out queue nothing.
#[laravel::test(app = configured)]
async fn an_activity_the_feed_does_not_word_queues_nothing(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let queue = queue::fake();
    for kind in ["branch_linked", "pull_request_linked", "branch_merged", "restored"] {
        activity(a.issues[0].id, Some(a.user.id), kind, json!({})).await?;
    }
    assert!(batch_of(&a).await?.is_none());
    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test(app = configured)]
async fn dispatches_a_telegram_job_when_a_comment_is_created(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let queue = queue::fake();
    let identifier = format!("{}-{}", a.team.key, a.issues[0].number);
    let result = call_tool(
        &app,
        &a.user,
        "issues-comment",
        json!({ "identifier": identifier, "body": "<p>Looks <b>good</b> & done</p>" }),
    )
    .await;
    assert_ne!(result["isError"], true, "{result}");

    let events = events_of(&a).await?;
    assert_eq!(events.len(), 1, "one event for one comment");
    let html = &events[0].html;
    assert!(html.starts_with(&format!("💬 <b>{identifier}</b> — ")), "{html}");
    assert!(html.contains("\n<i>Comentario:</i> Looks good &amp; done\n"), "{html}");
    assert!(html.ends_with(&format!(" · {}", a.user.name)), "{html}");
    queue.assert_pushed_times::<FlushTelegramBatch>(1);
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_project_activity_is_posted_to_the_feed(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    let project = a
        .door()
        .await?
        .create(
            Project::create()
                .name("Launch <1>")
                .slug("launch-1")
                .creator_user_id(a.user.id),
        )
        .await?;
    create!(ProjectActivity::factory() {
        project_id: project.id,
        actor_user_id: Some(a.user.id),
        kind: "milestone_added",
        payload: json!({ "milestone_name": "Alpha" }),
    })
    .await?;
    create!(ProjectActivity::factory() {
        project_id: project.id,
        actor_user_id: None,
        kind: "state_changed",
        payload: json!({ "from": "planned", "to": "started" }),
    })
    .await?;

    let events = events_of(&a).await?;
    assert_eq!(events.len(), 2);
    assert!(
        events[0]
            .html
            .starts_with("🎯 <b>Launch &lt;1&gt;</b>\nHito añadido: <b>Alpha</b>\n"),
        "{}",
        events[0].html
    );
    assert!(
        events[0]
            .html
            .ends_with(&format!("/projects/launch-1\">ver proyecto</a> · {}", a.user.name)),
        "{}",
        events[0].html
    );
    assert!(
        events[1]
            .html
            .contains("Estado: <code>Planificado</code> → <code>En curso</code>")
            && events[1].html.ends_with("ver proyecto</a>"),
        "{}",
        events[1].html
    );
    Ok(())
}

/// A member of `fixture`'s workspace with this stored Telegram handle.
async fn member_with_handle(fixture: &WsFixture, handle: Option<&str>) -> laravel::Result<User> {
    let user = create!(User::factory() {
        telegram_username: handle.map(str::to_owned),
    })
    .await?;
    join(&fixture.workspace, &user, "member").await?;
    Ok(user)
}

async fn only_mention(fixture: &WsFixture) -> laravel::Result<Option<String>> {
    let mut events = events_of(fixture).await?;
    assert_eq!(events.len(), 1);
    Ok(events.remove(0).mention)
}

#[laravel::test(app = configured)]
async fn mentions_the_assignee_on_an_assigned_activity_when_they_have_a_handle(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    let ana = member_with_handle(&a, Some("ana_dev")).await?;
    activity(
        a.issues[0].id,
        Some(a.user.id),
        "assigned",
        json!({ "user_id": ana.id, "user_name": ana.name }),
    )
    .await?;
    assert_eq!(only_mention(&a).await?.as_deref(), Some("@ana_dev"));
    Ok(())
}

#[laravel::test(app = configured)]
async fn does_not_mention_on_self_assignment(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    let ana = member_with_handle(&a, Some("ana_dev")).await?;
    activity(
        a.issues[0].id,
        Some(ana.id),
        "assigned",
        json!({ "user_id": ana.id, "user_name": ana.name }),
    )
    .await?;
    assert_eq!(only_mention(&a).await?, None);
    Ok(())
}

#[laravel::test(app = configured)]
async fn does_not_mention_an_assignee_without_a_handle(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    let ana = member_with_handle(&a, None).await?;
    activity(
        a.issues[0].id,
        Some(a.user.id),
        "assigned",
        json!({ "user_id": ana.id, "user_name": ana.name }),
    )
    .await?;
    assert_eq!(only_mention(&a).await?, None);
    Ok(())
}

#[laravel::test(app = configured)]
async fn returns_null_for_non_assignment_activities(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    let ana = member_with_handle(&a, Some("ana_dev")).await?;
    activity(
        a.issues[0].id,
        Some(a.user.id),
        "status_changed",
        json!({ "user_id": ana.id, "to": { "name": "Done" } }),
    )
    .await?;
    assert_eq!(only_mention(&a).await?, None);
    Ok(())
}

/// A handle belongs to the workspace's feed only while its owner is a member; a stored value that
/// is not a handle pings nobody and does not fail the event.
#[laravel::test(app = configured)]
async fn only_a_current_member_with_a_real_handle_is_mentioned(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    let outsider = member_with_handle(&b, Some("outsider_1")).await?;
    let broken = member_with_handle(&a, Some("no")).await?;
    for user in [&outsider, &broken] {
        activity(
            a.issues[0].id,
            Some(a.user.id),
            "assigned",
            json!({ "user_id": user.id, "user_name": "x" }),
        )
        .await?;
    }
    let mentions: Vec<Option<String>> = events_of(&a).await?.into_iter().map(|event| event.mention).collect();
    assert_eq!(mentions, [None, None]);
    Ok(())
}

async fn comment(issue_id: u64, user: &User, parent: Option<u64>) -> laravel::Result<Comment> {
    create!(Comment::factory() {
        issue_id: issue_id,
        user_id: user.id,
        parent_comment_id: parent,
        body: "A reply",
    })
    .await
}

#[laravel::test(app = configured)]
async fn mentions_the_parent_comment_author_on_a_reply(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ana = member_with_handle(&a, Some("@ana_dev")).await?;
    let parent = comment(a.issues[0].id, &ana, None).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    comment(a.issues[0].id, &a.user, Some(parent.id)).await?;

    let events = events_of(&a).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].mention.as_deref(), Some("@ana_dev"));
    assert!(
        events[0].html.contains("<i>Respuesta:</i> A reply"),
        "{}",
        events[0].html
    );
    Ok(())
}

#[laravel::test(app = configured)]
async fn returns_null_for_a_top_level_comment(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    let ana = member_with_handle(&a, Some("ana_dev")).await?;
    comment(a.issues[0].id, &ana, None).await?;
    assert_eq!(only_mention(&a).await?, None);
    Ok(())
}

#[laravel::test(app = configured)]
async fn does_not_mention_on_a_self_reply(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ana = member_with_handle(&a, Some("ana_dev")).await?;
    let parent = comment(a.issues[0].id, &ana, None).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    comment(a.issues[0].id, &ana, Some(parent.id)).await?;
    assert_eq!(only_mention(&a).await?, None);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The listener never costs the user's write.
// ---------------------------------------------------------------------------------------------

fn configured_with_a_failing_queue() -> Application {
    app::testing::configure()
        .with_envs([
            ("TELEGRAM_BOT_TOKEN", TOKEN),
            ("QUEUE_CONNECTION", "database"),
            ("DB_QUEUE_TABLE", "no_such_jobs_table"),
        ])
        .create()
}

#[laravel::test(app = configured_with_a_failing_queue)]
async fn a_failing_feed_does_not_fail_the_write(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    // The control: queueing the flush fails in this application.
    assert!(enqueue(scope_of(&a).await?, "-100WS", "x", None).await.is_err());
    // The flush is pushed after the commit, as PHP's `afterCommit`: the batch stays, and the next
    // event queues a flush for it again.
    assert_eq!(events_of(&a).await?.len(), 1);

    let identifier = format!("{}-{}", a.team.key, a.issues[0].number);
    let result = call_tool(
        &app,
        &a.user,
        "issues-comment",
        json!({ "identifier": identifier, "body": "kept" }),
    )
    .await;
    assert_ne!(result["isError"], true, "{result}");
    assert_eq!(
        a.door()
            .await?
            .query::<Comment>()
            .filter(Comment::body.eq("kept"))
            .count()
            .await?,
        1
    );
    assert_eq!(events_of(&a).await?.len(), 2);
    Ok(())
}

/// The whole road with a real (sync) queue is not walked in tests: the flush of a batch whose time
/// has not come queues itself again, and the sync connection would run it at once, for ever.
#[laravel::test(app = configured)]
async fn the_event_row_is_all_a_listener_needs(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    enable(&a, "-100WS").await?;
    let _queue = queue::fake();
    let recorded = activity(a.issues[0].id, None, "created", Value::Null).await?;
    let scope = EventScope::for_key::<IssueActivity>(recorded.id)
        .await?
        .expect("a scope");
    assert_eq!(scope.workspace().id, a.workspace.id);
    assert!(EventScope::for_key::<IssueActivity>(u64::MAX).await?.is_none());
    assert!(EventScope::for_key::<TelegramBatch>(u64::MAX).await?.is_none());
    let batch = batch_of(&a).await?.expect("a batch");
    assert_eq!(
        EventScope::for_key::<TelegramBatch>(batch.id)
            .await?
            .map(|scope| scope.workspace().id),
        Some(a.workspace.id)
    );
    assert_eq!(<TelegramBatch as Model>::META.name, "TelegramBatch");
    Ok(())
}
