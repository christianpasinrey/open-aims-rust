//! Each write tool is one transaction (decision D17): a database failure after its first write
//! leaves nothing of the call.
//!
//! The failure is injected with a `before_executing` hook that refuses one statement of the call:
//! the plan insert of `issues-update` (after its issue update, its label sync and its activity),
//! the activity insert of `issues-transition` (after the state moved and the stamps were written),
//! and the second delete of `issues-link --remove` (after the first). The hook is process-wide, so
//! this is its own test binary with one test.

mod support;

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

use app::modules::issues::models::{Issue, IssueActivity, IssueRelation};
use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
use app::modules::teams::models::IssueLabel;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::call;
use support::php_dataset::{PhpDataset, php_dataset};

const OFF: u8 = 0;
const PLAN_INSERT: u8 = 1;
const ACTIVITY_INSERT: u8 = 2;
const SECOND_RELATION_DELETE: u8 = 3;

static INJECT: AtomicU8 = AtomicU8::new(OFF);
static RELATION_DELETES: AtomicUsize = AtomicUsize::new(0);

fn failed() -> Value {
    json!({ "code": -32603, "message": "Something went wrong while processing the request." })
}

async fn issue(data: &PhpDataset, number: u64) -> laravel::Result<Issue> {
    let ws = data.a.door().await?;
    Ok(ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(data.a.team.id) & Issue::number.eq(number))
        .first()
        .await?
        .expect("the dump's issue"))
}

#[laravel::test]
async fn a_failure_after_the_first_write_leaves_nothing_of_the_call(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let ws = data.a.door().await?;
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        let refuse = match INJECT.load(Ordering::SeqCst) {
            PLAN_INSERT => sql.starts_with("insert into") && sql.contains("`plans`"),
            ACTIVITY_INSERT => sql.starts_with("insert into") && sql.contains("`issue_activities`"),
            SECOND_RELATION_DELETE => {
                sql.starts_with("delete from") && sql.contains("`issue_relations`") && {
                    RELATION_DELETES.fetch_add(1, Ordering::SeqCst) == 1
                }
            }
            _ => false,
        };
        if refuse {
            Err(laravel::Error::msg("injected failure"))
        } else {
            Ok(())
        }
    });

    // issues-update: the issue update, the label sync and the activity are written before the plan.
    let target = issue(&data, 1).await?;
    create!(Plan::factory() { planable_type: ISSUE_PLANABLE, planable_id: target.id, version: 1_u32, is_current: true })
        .await?;
    let activities = ws.query::<IssueActivity>().count().await?;
    INJECT.store(PLAN_INSERT, Ordering::SeqCst);
    let reply = call(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-1", "title": "Changed", "priority": 1, "labels": [], "plan_content": "new" }),
    )
    .await;
    INJECT.store(OFF, Ordering::SeqCst);
    assert_eq!(reply["error"], failed(), "{reply}");
    let after = issue(&data, 1).await?;
    assert_eq!(
        (after.title.as_str(), after.priority),
        (target.title.as_str(), target.priority),
        "the update is undone"
    );
    assert_eq!(ws.query::<IssueActivity>().count().await?, activities, "no activity");
    assert_eq!(
        IssueLabel::query()
            .filter(IssueLabel::issue_id.eq(target.id))
            .count()
            .await?,
        1,
        "the label sync is undone"
    );
    let plans = Plan::query().filter(Plan::planable_id.eq(target.id)).get().await?;
    assert_eq!(plans.len(), 1);
    assert!(plans[0].is_current, "the previous plan is still the current one");

    // issues-transition: the state and its stamps are written before the activity.
    let before = issue(&data, 2).await?;
    let activities = ws.query::<IssueActivity>().count().await?;
    INJECT.store(ACTIVITY_INSERT, Ordering::SeqCst);
    let reply = call(
        &app,
        &data.a.user,
        "issues-transition",
        json!({ "identifier": "ENG-2", "to": "Done" }),
    )
    .await;
    INJECT.store(OFF, Ordering::SeqCst);
    assert_eq!(reply["error"], failed(), "{reply}");
    let after = issue(&data, 2).await?;
    assert_eq!(
        after.workflow_state_id, before.workflow_state_id,
        "the state is not moved"
    );
    assert_eq!(after.completed_at, None, "nor stamped");
    assert_eq!(ws.query::<IssueActivity>().count().await?, activities);

    // issues-link --remove: two rows for one `related` edge, one each way; the second delete fails.
    let (one, two) = (issue(&data, 1).await?, issue(&data, 3).await?);
    for (source, target) in [(one.id, two.id), (two.id, one.id)] {
        create!(IssueRelation::factory() { source_issue_id: source, target_issue_id: target, kind: "related" }).await?;
    }
    RELATION_DELETES.store(0, Ordering::SeqCst);
    INJECT.store(SECOND_RELATION_DELETE, Ordering::SeqCst);
    let reply = call(
        &app,
        &data.a.user,
        "issues-link",
        json!({ "from": "ENG-1", "to": "ENG-3", "type": "related", "remove": true }),
    )
    .await;
    INJECT.store(OFF, Ordering::SeqCst);
    assert_eq!(reply["error"], failed(), "{reply}");
    assert_eq!(
        IssueRelation::query().count().await?,
        2,
        "the first delete is undone with the second"
    );

    // And with nothing injected, the same call goes through.
    let reply = call(
        &app,
        &data.a.user,
        "issues-link",
        json!({ "from": "ENG-1", "to": "ENG-3", "type": "related", "remove": true }),
    )
    .await;
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    assert_eq!(IssueRelation::query().count().await?, 0);
    Ok(())
}
