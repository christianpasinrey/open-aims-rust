//! Linking a branch or a pull request to an issue or a project by hand (Phase 5, Task 5.9):
//! `POST /github-links` and `DELETE /github-links/{id}`, PHP's `GithubLinkController`. PHP has no
//! test for them; the cases are read from its source.

mod support;

use app::modules::github::models::{
    GithubBranch, GithubInstallation, GithubLink, GithubPullRequest, GithubRepo, LINKABLE_ISSUE, LINKABLE_PROJECT,
    SOURCE_BRANCH, SOURCE_PULL_REQUEST,
};
use app::modules::issues::models::IssueActivity;
use app::modules::projects::models::{Project, ProjectActivity};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::{WsFixture, join, two_workspaces};

struct Sources {
    branch: GithubBranch,
    pull: GithubPullRequest,
}

async fn sources(fixture: &WsFixture, external: &str, github_id: u64) -> laravel::Result<Sources> {
    let installation = create!(GithubInstallation::factory() {
        workspace_id: fixture.workspace.id,
        installation_id: external,
    })
    .await?;
    let repo = create!(GithubRepo::factory() { installation_id: installation.id, github_id: github_id }).await?;
    let branch = create!(GithubBranch::factory() { repo_id: repo.id, name: "feature/login" }).await?;
    let pull = create!(GithubPullRequest::factory() {
        repo_id: repo.id,
        github_id: github_id,
        number: 12_u32,
        title: "Fix the login",
        head_branch_name: "feature/login".to_owned(),
        html_url: "https://github.com/acme/web/pull/12".to_owned(),
    })
    .await?;
    Ok(Sources { branch, pull })
}

fn form(source_type: &str, source_id: u64, linkable_type: &str, linkable_id: u64) -> Value {
    json!({ "source_type": source_type, "source_id": source_id, "linkable_type": linkable_type, "linkable_id": linkable_id })
}

async fn links() -> laravel::Result<Vec<GithubLink>> {
    laravel::db::query!("SELECT * FROM github_links ORDER BY id")
        .select_as::<GithubLink>()
        .await
}

async fn raw_link(source_type: &str, source_id: u64, linkable_type: &str, linkable_id: u64) -> laravel::Result<u64> {
    laravel::db::query!(
        "INSERT INTO github_links (source_type, source_id, linkable_type, linkable_id, auto, created_at, updated_at)
         VALUES ({source_type}, {source_id}, {linkable_type}, {linkable_id}, 0, NOW(), NOW())"
    )
    .insert()
    .await?;
    Ok(links().await?.last().unwrap().id)
}

#[laravel::test]
async fn a_member_links_a_pull_request_to_an_issue_once(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let found = sources(&a, "9101", 701).await?;
    let issue = &a.issues[0];
    let before = IssueActivity::query()
        .filter(IssueActivity::issue_id.eq(issue.id))
        .count()
        .await?;

    for _ in 0..2 {
        app.post("/github-links")
            .acting_as(&a.user)
            .header("referer", "http://localhost:8000/issues/x")
            .json(form("pull_request", found.pull.id, "issue", issue.id))
            .await
            .assert_redirect_to("/issues/x");
    }

    let links = links().await?;
    assert_eq!(links.len(), 1);
    let link = &links[0];
    assert_eq!(
        (
            link.source_type.as_str(),
            link.source_id,
            link.linkable_type.as_str(),
            link.linkable_id
        ),
        (SOURCE_PULL_REQUEST, found.pull.id, LINKABLE_ISSUE, issue.id)
    );
    assert_eq!((link.linked_by_user_id, link.auto), (Some(a.user.id), false));
    let activities = IssueActivity::query()
        .filter(IssueActivity::issue_id.eq(issue.id))
        .order_by(IssueActivity::id)
        .get()
        .await?;
    assert_eq!(
        activities.len() as u64,
        before + 1,
        "one row, for the first request only"
    );
    let activity = activities.last().unwrap();
    assert_eq!(activity.kind, "pull_request_linked");
    assert_eq!(activity.actor_user_id, Some(a.user.id));
    assert_eq!(
        activity.payload,
        Some(json!({
            "pr_number": 12,
            "pr_title": "Fix the login",
            "pr_url": "https://github.com/acme/web/pull/12",
            "branch_name": "feature/login",
        }))
    );
    Ok(())
}

#[laravel::test]
async fn a_guest_links_a_branch_to_a_project(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let found = sources(&a, "9102", 702).await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let guest = app::models::User::factory().create().await?;
    join(&a.workspace, &guest, "guest").await?;

    app.post("/github-links")
        .acting_as(&guest)
        .json(form("branch", found.branch.id, "project", project.id))
        .await
        .assert_redirect();

    let links = links().await?;
    assert_eq!(links.len(), 1);
    assert_eq!(
        (
            links[0].source_type.as_str(),
            links[0].linkable_type.as_str(),
            links[0].linkable_id
        ),
        (SOURCE_BRANCH, LINKABLE_PROJECT, project.id)
    );
    let activity = ProjectActivity::query()
        .filter(ProjectActivity::project_id.eq(project.id) & ProjectActivity::kind.eq("branch_linked"))
        .first()
        .await?
        .expect("the project's history says so");
    assert_eq!(activity.actor_user_id, Some(guest.id));
    assert_eq!(activity.payload, Some(json!({ "branch_name": "feature/login" })));
    Ok(())
}

#[laravel::test]
async fn nothing_of_another_workspace_can_be_linked(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ours = sources(&a, "9103", 703).await?;
    let theirs = sources(&b, "9104", 704).await?;
    let their_project = create!(Project::factory() { workspace: &b.workspace }).await?;

    for body in [
        form("branch", theirs.branch.id, "issue", a.issues[0].id),
        form("pull_request", theirs.pull.id, "issue", a.issues[0].id),
        form("branch", ours.branch.id, "issue", b.issues[0].id),
        form("pull_request", ours.pull.id, "project", their_project.id),
        form("branch", ours.branch.id + 9999, "issue", a.issues[0].id),
        form("branch", ours.branch.id, "issue", a.issues[0].id + 9999),
    ] {
        app.post("/github-links")
            .acting_as(&a.user)
            .json(body)
            .await
            .assert_not_found();
    }
    assert!(links().await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_trashed_issue_or_branch_cannot_be_linked(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let found = sources(&a, "9105", 705).await?;
    let door = a.door().await?;
    door.trash(&a.issues[1]).await?;

    app.post("/github-links")
        .acting_as(&a.user)
        .json(form("pull_request", found.pull.id, "issue", a.issues[1].id))
        .await
        .assert_not_found();
    door.trash(&found.branch).await?;
    app.post("/github-links")
        .acting_as(&a.user)
        .json(form("branch", found.branch.id, "issue", a.issues[0].id))
        .await
        .assert_not_found();
    assert!(links().await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn the_form_is_validated_as_php_validates_it(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    app.post("/github-links")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .json(json!({}))
        .await
        .assert_invalid(&["source_type", "source_id", "linkable_type", "linkable_id"]);
    let response = app
        .post("/github-links")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .json(json!({ "source_type": "commit", "source_id": 0, "linkable_type": "cycle", "linkable_id": "x" }))
        .await;
    response.assert_status(422);
    let errors = response.json()["errors"].clone();
    assert_eq!(
        errors,
        json!({
            "source_type": ["The selected source type is invalid."],
            "source_id": ["The source id field must be at least 1."],
            "linkable_type": ["The selected linkable type is invalid."],
            "linkable_id": ["The linkable id field must be an integer."],
        })
    );
    app.post("/github-links").await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn any_member_unlinks_and_an_unknown_id_is_not_an_error(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let found = sources(&a, "9106", 706).await?;
    let id = raw_link(SOURCE_PULL_REQUEST, found.pull.id, LINKABLE_ISSUE, a.issues[0].id).await?;
    let member = app::models::User::factory().create().await?;
    join(&a.workspace, &member, "member").await?;

    app.delete(format!("/github-links/{}", id + 500))
        .acting_as(&a.user)
        .header("referer", "http://localhost:8000/issues/x")
        .await
        .assert_redirect_to("/issues/x");
    assert_eq!(links().await?.len(), 1);
    app.delete(format!("/github-links/{id}"))
        .acting_as(&member)
        .await
        .assert_redirect();
    assert!(links().await?.is_empty());
    app.delete("/github-links/abc")
        .acting_as(&a.user)
        .await
        .assert_not_found();
    app.delete(format!("/github-links/{id}"))
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn a_link_of_a_branch_github_deleted_can_still_be_removed(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let found = sources(&a, "9107", 707).await?;
    let id = raw_link(SOURCE_BRANCH, found.branch.id, LINKABLE_ISSUE, a.issues[0].id).await?;
    a.door().await?.trash(&found.branch).await?;

    app.delete(format!("/github-links/{id}"))
        .acting_as(&a.user)
        .await
        .assert_redirect();
    assert!(links().await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_link_of_a_trashed_issue_is_not_found_as_in_php(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let found = sources(&a, "9108", 708).await?;
    let id = raw_link(SOURCE_PULL_REQUEST, found.pull.id, LINKABLE_ISSUE, a.issues[0].id).await?;
    a.door().await?.trash(&a.issues[0]).await?;

    app.delete(format!("/github-links/{id}"))
        .acting_as(&a.user)
        .await
        .assert_not_found();
    assert_eq!(links().await?.len(), 1);
    Ok(())
}

/// PHP answers `404` for another workspace's link (which tells it exists) and deletes a link whose
/// `linkable_type` is no class without asking whose it is. Here neither is touched nor told apart
/// from an id that does not exist (D102).
#[laravel::test]
async fn a_link_this_workspace_cannot_judge_is_left_alone(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ours = sources(&a, "9109", 709).await?;
    let theirs = sources(&b, "9110", 710).await?;
    let foreign = raw_link(SOURCE_PULL_REQUEST, theirs.pull.id, LINKABLE_ISSUE, b.issues[0].id).await?;
    let corrupt = raw_link(SOURCE_PULL_REQUEST, ours.pull.id, "App\\Gone", a.issues[0].id).await?;
    let mixed = raw_link(SOURCE_BRANCH, theirs.branch.id, LINKABLE_ISSUE, a.issues[0].id).await?;

    for id in [foreign, corrupt, mixed] {
        app.delete(format!("/github-links/{id}"))
            .acting_as(&a.user)
            .header("referer", "http://localhost:8000/issues/x")
            .await
            .assert_redirect_to("/issues/x");
    }
    assert_eq!(links().await?.len(), 3);
    Ok(())
}
