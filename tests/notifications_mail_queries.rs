//! The statements one mail-producing activity costs (D105's budget): a small constant, not one per
//! membership. One test in its own binary: the query listener is process-wide.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::core::workspace::EventScope;
use app::models::User;
use app::modules::issues::models::{Comment, IssueActivity};
use app::modules::issues::notify::mail_issue_activity;
use app::modules::projects::models::{Project, ProjectActivity};
use app::modules::projects::notify::mail_project_activity;
use laravel::db;
use laravel::mail;
use laravel::model::{Created, create};
use laravel::testing::prelude::*;
use serde_json::json;
use support::{join, two_workspaces};

#[laravel::test]
async fn a_mail_costs_a_fixed_number_of_statements(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let member = User::factory().create().await?;
    join(&a.workspace, &member, "member").await?;
    let project = create!(Project::factory() {
        workspace: &a.workspace,
        state: "started",
        creator_user_id: a.user.id,
    })
    .await?;
    // Rows written quietly, so their own listeners do not run before they are measured.
    let assigned = create!(IssueActivity::factory() {
        issue_id: a.issues[0].id,
        actor_user_id: a.user.id,
        kind: "assigned",
        payload: json!({ "user_id": member.id, "user_name": null }),
    })
    .quietly()
    .await?;
    let status = create!(IssueActivity::factory() {
        issue_id: a.issues[0].id,
        actor_user_id: member.id,
        kind: "status_changed",
        payload: json!({ "from": { "name": "Backlog" }, "to": { "name": "Done" } }),
    })
    .quietly()
    .await?;
    let comment = create!(Comment::factory() { issue_id: a.issues[0].id, user_id: a.user.id })
        .quietly()
        .await?;
    let created = create!(ProjectActivity::factory() {
        project_id: project.id,
        actor_user_id: a.user.id,
        kind: "created",
    })
    .quietly()
    .await?;

    let queries = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&queries);
    db::listen(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let count = || queries.load(Ordering::SeqCst);
    let mail = mail::fake();

    let before = count();
    assert!(EventScope::for_row(&assigned).await?.is_some());
    let scope_of_activity = count() - before;
    let before = count();
    assert!(EventScope::for_row(&comment).await?.is_some());
    let scope_of_comment = count() - before;
    let before = count();
    assert!(EventScope::for_row(&created).await?.is_some());
    let scope_of_project = count() - before;
    assert_eq!(
        (scope_of_activity, scope_of_comment, scope_of_project),
        (3, 3, 3),
        "the parent by key, the row under its workspace, the workspace"
    );

    let before = count();
    app.listener(
        mail_issue_activity,
        Created {
            model: assigned.clone(),
        },
    )
    .await?;
    let assigned_mail = count() - before;
    let before = count();
    app.listener(mail_issue_activity, Created { model: status.clone() })
        .await?;
    let status_mail = count() - before;
    let before = count();
    app.listener(mail_project_activity, Created { model: created.clone() })
        .await?;
    let new_project_mails = count() - before;

    // Twenty more members: the new project mails cost the same statements.
    for _ in 0..20 {
        let user = User::factory().create().await?;
        join(&a.workspace, &user, "member").await?;
    }
    let before = count();
    app.listener(mail_project_activity, Created { model: created.clone() })
        .await?;
    let new_project_mails_21 = count() - before;

    assert_eq!(
        mail.queued::<app::modules::projects::mails::NewProjectMail>().len(),
        1 + 21
    );
    println!("assigned {assigned_mail}, status {status_mail}, new project {new_project_mails}/{new_project_mails_21}");
    assert_eq!(
        assigned_mail,
        3 + 1 + 2 + 1 + 1,
        "scope, issue, member ids + users, state, team key"
    );
    assert_eq!(status_mail, 3 + 1 + 2 + 1, "scope, issue, member ids + users, team key");
    assert_eq!(
        new_project_mails, new_project_mails_21,
        "the members in one chunk of 500, whatever their number"
    );
    assert_eq!(
        new_project_mails,
        3 + 1 + 2 + 2,
        "scope, project, actor's membership + user, one chunk (ids + users)"
    );
    Ok(())
}
