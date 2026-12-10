mod support;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::workspaces::models::Workspace;
use laravel::auth::Authenticate;
use laravel::model::create;
use laravel::prelude::{Json, Router};
use laravel::testing::prelude::*;
use support::{join, two_workspaces};

const NOT_A_MEMBER: &str = "You are not a member of this workspace.";

/// The app plus two test-only web routes that answer with the workspace the request resolved to.
fn app_with_probe() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.web(probe_routes).routes(bare_routes);
        })
        .create()
}

fn probe_routes(route: &mut Router) {
    route.middleware(Authenticate).group(|route| {
        route.get("/__probe/workspace", probe);
        route.get("/__probe/{workspace}/workspace", probe);
    });
}

/// Outside the `web` group, so the workspace middleware never runs.
fn bare_routes(route: &mut Router) {
    route.get("/__bare/workspace", probe);
}

async fn probe(workspace: CurrentWorkspace) -> Json<serde_json::Value> {
    Json(json!({ "workspace_id": workspace.workspace().id }))
}

#[laravel::test(app = app_with_probe)]
async fn route_slug_wins_over_session(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    join(&b.workspace, &a.user, "member").await?;

    app.get(format!("/__probe/{}/workspace", b.workspace.slug))
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": a.workspace.id }))
        .await
        .assert_ok()
        .assert_json(json!({ "workspace_id": b.workspace.id }));

    Ok(())
}

#[laravel::test(app = app_with_probe)]
async fn session_workspace_is_used_when_no_slug(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    join(&b.workspace, &a.user, "member").await?;

    app.get("/__probe/workspace")
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": b.workspace.id }))
        .await
        .assert_json(json!({ "workspace_id": b.workspace.id }));

    Ok(())
}

/// PHP's `ResolveWorkspace` falls through to the session when the slug names no workspace.
#[laravel::test(app = app_with_probe)]
async fn unknown_slug_falls_through_to_the_session(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    join(&b.workspace, &a.user, "member").await?;

    app.get("/__probe/no-such-workspace/workspace")
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": b.workspace.id }))
        .await
        .assert_json(json!({ "workspace_id": b.workspace.id }));

    Ok(())
}

/// A session id whose workspace no longer exists falls through to the first membership, as in PHP.
#[laravel::test(app = app_with_probe)]
async fn missing_session_workspace_falls_through_to_first_membership(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let gone = Workspace::factory().create().await?;
    let gone_id = gone.id;
    gone.delete().await?;

    app.get("/__probe/workspace")
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": gone_id }))
        .await
        .assert_json(json!({ "workspace_id": a.workspace.id }));

    Ok(())
}

#[laravel::test(app = app_with_probe)]
async fn first_membership_is_the_default(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let user = User::factory().create().await?;
    join(&b.workspace, &user, "member").await?;
    join(&a.workspace, &user, "member").await?;

    app.get("/__probe/workspace")
        .acting_as(&user)
        .await
        .assert_json(json!({ "workspace_id": b.workspace.id }));

    Ok(())
}

#[laravel::test(app = app_with_probe)]
async fn resolution_stores_the_workspace_in_session(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    join(&b.workspace, &a.user, "member").await?;

    app.get("/__probe/workspace")
        .acting_as(&a.user)
        .await
        .assert_session_has("current_workspace_id", a.workspace.id);

    app.get(format!("/__probe/{}/workspace", b.workspace.slug))
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": a.workspace.id }))
        .await
        .assert_session_has("current_workspace_id", b.workspace.id);

    Ok(())
}

#[laravel::test(app = app_with_probe)]
async fn non_member_gets_403(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;

    app.get(format!("/__probe/{}/workspace", b.workspace.slug))
        .acting_as(&a.user)
        .header("accept", "application/json")
        .await
        .assert_status(403)
        .assert_see(NOT_A_MEMBER)
        .assert_session_missing("current_workspace_id");

    Ok(())
}

#[laravel::test(app = app_with_probe)]
async fn stale_session_workspace_gets_403(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;

    app.get("/__probe/workspace")
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": b.workspace.id }))
        .header("accept", "application/json")
        .await
        .assert_status(403)
        .assert_see(NOT_A_MEMBER);

    Ok(())
}

/// PHP redirects to onboarding (Phase 1); Phase 0 answers 403.
#[laravel::test(app = app_with_probe)]
async fn user_without_workspace_gets_403(app: Application) -> laravel::Result<()> {
    let loner = User::factory().create().await?;

    app.get("/__probe/workspace").acting_as(&loner).await.assert_status(403);

    Ok(())
}

#[laravel::test(app = app_with_probe)]
async fn guests_are_left_to_the_auth_middleware(app: Application) {
    app.get("/__probe/workspace").await.assert_redirect_to("/login");
}

#[laravel::test(app = app_with_probe)]
async fn extractor_without_the_middleware_fails_loudly(app: Application) -> laravel::Result<()> {
    app.get("/__bare/workspace").await.assert_status(500);

    Ok(())
}

#[laravel::test]
async fn query_only_returns_rows_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let ws_b = b.door().await?;

    let issues = ws_a.query::<Issue>().order_by(Issue::id).get().await?;
    assert_eq!(ids(&issues, |issue| issue.id), a.issue_ids());
    let issues = ws_b.query::<Issue>().order_by(Issue::id).get().await?;
    assert_eq!(ids(&issues, |issue| issue.id), b.issue_ids());

    let teams = ws_a.query::<Team>().get().await?;
    assert_eq!(ids(&teams, |team| team.id), vec![a.team.id]);

    let states = ws_a.query::<WorkflowState>().order_by(WorkflowState::id).get().await?;
    assert_eq!(ids(&states, |state| state.id), a.state_ids());

    let b_issue = b.issues[0].id;
    assert!(ws_a.query::<Issue>().find(b_issue).await?.is_none());
    assert!(
        ws_a.query::<Issue>()
            .filter(Issue::workspace_id.eq(b.workspace.id))
            .get()
            .await?
            .is_empty(),
        "a caller's own filter cannot widen the door"
    );

    Ok(())
}

#[laravel::test]
async fn create_fills_workspace_id(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let issue = ws_a
        .create(
            Issue::create()
                .team(&a.team)
                .workflow_state(&a.states[0])
                .creator(&a.user)
                .number(99)
                .title("filled"),
        )
        .await?;
    assert_eq!(issue.workspace_id, a.workspace.id);

    let smuggled = ws_a
        .create(
            Issue::create()
                .workspace(&b.workspace)
                .team(&a.team)
                .workflow_state(&a.states[0])
                .creator(&a.user)
                .number(100)
                .title("smuggled"),
        )
        .await?;
    assert_eq!(
        smuggled.workspace_id, a.workspace.id,
        "a draft's workspace_id is overwritten by the door's"
    );

    let foreign_state = ws_a.create(WorkflowState::create().team(&b.team).name("Sneaky")).await;
    assert_eq!(foreign_state.unwrap_err().status(), 403);
    app.assert_database_missing("workflow_states", json!({ "name": "Sneaky" }))
        .await;

    let own_state = ws_a
        .create(WorkflowState::create().team(&a.team).name("Review"))
        .await?;
    assert_eq!(own_state.team_id, a.team.id);

    Ok(())
}

#[laravel::test]
async fn query_excludes_soft_deleted_rows(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let kept = create!(ProjectMilestone::factory() { project: &project }).await?;
    let trashed = create!(ProjectMilestone::factory() {
        project: &project,
        deleted_at: laravel::now(),
    })
    .await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    create!(ProjectMilestone::factory() { project: &b_project }).await?;

    let visible = ws_a.query::<ProjectMilestone>().get().await?;
    assert_eq!(ids(&visible, |m| m.id), vec![kept.id]);

    let all = ws_a
        .query_with_trashed::<ProjectMilestone>()
        .order_by(ProjectMilestone::id)
        .get()
        .await?;
    assert_eq!(ids(&all, |m| m.id), vec![kept.id, trashed.id]);

    Ok(())
}

fn ids<T>(rows: &[T], id: impl Fn(&T) -> u64) -> Vec<u64> {
    rows.iter().map(id).collect()
}
