//! `GET /issues/{identifier}` runs a fixed number of queries: adding comments, activities,
//! relations, children, labels or resources adds none (every related model is read once, with its
//! ids batched, and matched in memory).
//!
//! Its own test binary: the query listener is process-wide, so no other test may run beside it.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::{Comment, Issue, IssueActivity, IssueRelation, IssueResource};
use app::modules::media::models::Media;
use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{IssueLabel, Label};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use support::{WsFixture, join, two_workspaces};

static QUERIES: AtomicUsize = AtomicUsize::new(0);

/// Adds `rows` of every many-side the page lists to `AAA-1`.
async fn grow(a: &WsFixture, member: &User, start: usize, rows: usize) -> laravel::Result<()> {
    let issue = &a.issues[0];
    for n in start..start + rows {
        let label = create!(Label::factory() { team: &a.team, name: format!("label {n}" ) }).await?;
        create!(IssueLabel::factory() { issue_id: issue.id, label_id: label.id }).await?;
        create!(Comment::factory() { issue_id: issue.id, user_id: member.id }).await?;
        create!(IssueActivity::factory() { issue_id: issue.id, actor_user_id: member.id }).await?;
        // Payloads that name rows: each kind is checked in one query whatever the number of rows.
        let cycle = create!(Cycle::factory() { team: &a.team }).await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let milestone = create!(ProjectMilestone::factory() { project: &project }).await?;
        for (kind, payload) in [
            ("assigned", json!({ "user_id": member.id, "user_name": "x" })),
            (
                "label_added",
                json!({ "label_id": label.id, "label_name": "x", "label_color": "#fff" }),
            ),
            (
                "cycle_set",
                json!({ "cycle_id": cycle.id, "cycle_name": "x", "cycle_number": 1 }),
            ),
            (
                "milestone_set",
                json!({ "milestone_id": milestone.id, "milestone_name": "x" }),
            ),
            (
                "project_set",
                json!({ "project_id": project.id, "project_name": "x", "project_slug": "x" }),
            ),
        ] {
            create!(IssueActivity::factory() { issue_id: issue.id, kind: kind, payload: payload }).await?;
        }
        let child = Issue::factory()
            .in_team(&a.team, &a.states[2], &a.user)
            .create()
            .number(100 + n as u64)
            .parent_issue_id(issue.id)
            .assignee_user_id(member.id)
            .await?;
        let other = Issue::factory()
            .in_team(&a.team, &a.states[3], &a.user)
            .create()
            .number(500 + n as u64)
            .await?;
        for (source, target, kind) in [(issue.id, other.id, "blocks"), (child.id, issue.id, "related")] {
            create!(IssueRelation::factory() { source_issue_id: source, target_issue_id: target, kind: kind }).await?;
        }
        let resource = create!(IssueResource::factory() {
            issue_id: issue.id,
            kind: "file",
            url: Option::<String>::None,
            created_by_user_id: member.id,
        })
        .await?;
        create!(Media::factory() { model_id: resource.id }).await?;
    }
    Ok(())
}

async fn queries_of(app: &Application, user: &User) -> usize {
    QUERIES.store(0, Ordering::SeqCst);
    app.get("/issues/AAA-1").acting_as(user).await.assert_ok();
    QUERIES.swap(0, Ordering::SeqCst)
}

#[laravel::test]
async fn the_number_of_queries_does_not_grow_with_the_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let member = laravel::model::create!(User::factory() {}).await?;
    join(&a.workspace, &member, "member").await?;
    let project = create!(Project::factory() { workspace: &a.workspace, creator_user_id: a.user.id }).await?;
    let cycle = create!(Cycle::factory() { team: &a.team }).await?;
    create!(Plan::factory() {
        planable_type: ISSUE_PLANABLE,
        planable_id: a.issues[0].id,
        format: "html",
    })
    .await?;
    let mut issue = a.issues[0].clone();
    laravel::model::update!(issue {
        project_id: project.id,
        cycle_id: cycle.id,
        assignee_user_id: member.id,
        parent_issue_id: a.issues[1].id,
    })
    .await?;

    db::listen(|_| {
        QUERIES.fetch_add(1, Ordering::SeqCst);
    });

    grow(&a, &member, 0, 1).await?;
    let one = queries_of(&app, &a.user).await;
    grow(&a, &member, 1, 20).await?;
    let twenty_one = queries_of(&app, &a.user).await;

    assert_eq!(one, twenty_one, "the page's queries depend on the number of rows");
    // 31 since task 3.1: the shared `member_users` reads members and users in one query. 39 since
    // task 5.10: the GitHub panel reads the legacy rows, the links, their branches, pull requests
    // and repositories, and the picker's branches, pull requests and repositories. 40 with the fork's
    // epic picker.
    // One of them asks whether the issue came from a support form; seven more, for its review; one, what its
    // pull requests touched.
    assert_eq!(one, 49, "the page runs {one} queries");
    eprintln!("GET /issues/AAA-1 with every section filled: {one} queries");
    Ok(())
}
