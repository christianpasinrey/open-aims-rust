mod support;

use app::core::workspace::{CurrentWorkspace, WorkspaceViolation};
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

/// A draft issue in A's team and first state, created by A's member.
fn draft_issue(a: &support::WsFixture, number: u64) -> app::modules::issues::models::IssueCreate {
    Issue::create()
        .team(&a.team)
        .workflow_state(&a.states[0])
        .creator(&a.user)
        .number(number)
        .title(format!("draft {number}"))
}

fn violation(error: &laravel::Error) -> &WorkspaceViolation {
    assert_eq!(error.status(), 403);
    error
        .downcast_ref::<WorkspaceViolation>()
        .expect("the error is a WorkspaceViolation, so MCP tools can map it without string matching")
}

#[laravel::test]
async fn create_rejects_a_parent_from_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a.create(draft_issue(&a, 50).team(&b.team)).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::ForeignParent {
            column: "team_id",
            model: "Team"
        }
    );

    let error = ws_a
        .create(draft_issue(&a, 51).workflow_state(&b.states[0]))
        .await
        .unwrap_err();
    assert!(matches!(
        violation(&error),
        WorkspaceViolation::ForeignParent {
            column: "workflow_state_id",
            ..
        }
    ));

    let error = ws_a
        .create(draft_issue(&a, 52).parent_issue_id(b.issues[0].id))
        .await
        .unwrap_err();
    assert!(matches!(
        violation(&error),
        WorkspaceViolation::ForeignParent {
            column: "parent_issue_id",
            ..
        }
    ));

    app.assert_database_missing("issues", json!({ "workspace_id": a.workspace.id, "number": 50 }))
        .await;
    app.assert_database_missing("issues", json!({ "workspace_id": a.workspace.id, "number": 51 }))
        .await;
    app.assert_database_missing("issues", json!({ "workspace_id": a.workspace.id, "number": 52 }))
        .await;

    Ok(())
}

#[laravel::test]
async fn create_rejects_a_soft_deleted_parent(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let trashed = create!(ProjectMilestone::factory() {
        project: &project,
        deleted_at: laravel::now(),
    })
    .await?;

    let error = ws_a
        .create(
            draft_issue(&a, 60)
                .project_id(project.id)
                .project_milestone_id(trashed.id),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        violation(&error),
        WorkspaceViolation::ForeignParent {
            column: "project_milestone_id",
            ..
        }
    ));
    app.assert_database_missing("issues", json!({ "workspace_id": a.workspace.id, "number": 60 }))
        .await;

    Ok(())
}

#[laravel::test]
async fn create_rejects_a_non_member_user_reference(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .create(draft_issue(&a, 70).assignee_user_id(b.user.id))
        .await
        .unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NotAMember {
            column: "assignee_user_id"
        }
    );

    let error = ws_a.create(draft_issue(&a, 71).creator(&b.user)).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NotAMember {
            column: "creator_user_id"
        }
    );

    let error = ws_a
        .create(
            Project::create()
                .name("Lead from B")
                .slug("lead-from-b")
                .lead_user_id(b.user.id),
        )
        .await
        .unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NotAMember { column: "lead_user_id" }
    );

    app.assert_database_missing("issues", json!({ "workspace_id": a.workspace.id, "number": 70 }))
        .await;
    app.assert_database_missing("projects", json!({ "slug": "lead-from-b" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn create_accepts_parents_of_the_same_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let colleague = User::factory().create().await?;
    join(&a.workspace, &colleague, "member").await?;
    join(&b.workspace, &colleague, "member").await?;
    let project = ws_a
        .create(
            Project::create()
                .name("Launch")
                .slug("launch")
                .lead_user_id(colleague.id)
                .creator_user_id(a.user.id),
        )
        .await?;
    let milestone = ws_a
        .create(ProjectMilestone::create().project(&project).name("Beta"))
        .await?;

    let issue = ws_a
        .create(
            draft_issue(&a, 80)
                .project_id(project.id)
                .project_milestone_id(milestone.id)
                .parent_issue_id(a.issues[0].id)
                .assignee_user_id(colleague.id),
        )
        .await?;

    assert_eq!(issue.workspace_id, a.workspace.id);
    assert_eq!(issue.project_milestone_id, Some(milestone.id));
    assert_eq!(issue.assignee_user_id, Some(colleague.id));

    Ok(())
}

#[laravel::test]
async fn issue_factory_never_invents_parents(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;

    let foreign_state = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Issue::factory().in_team(&a.team, &b.states[0], &a.user)
    }));
    assert!(foreign_state.is_err(), "a state of another team is refused");

    assert!(
        Issue::factory().create().await.is_err(),
        "without a team the factory refuses instead of inventing unrelated workspaces"
    );

    let issue = Issue::factory()
        .in_team(&a.team, &a.states[0], &a.user)
        .create()
        .await?;
    assert_eq!(
        (
            issue.workspace_id,
            issue.team_id,
            issue.workflow_state_id,
            issue.creator_user_id
        ),
        (a.workspace.id, a.team.id, a.states[0].id, a.user.id)
    );

    Ok(())
}

#[laravel::test]
async fn or_condition_cannot_escape_the_workspace_filter(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let escaped = ws_a
        .query::<Issue>()
        .filter(Issue::id.eq(b.issues[0].id) | Issue::workspace_id.eq(b.workspace.id))
        .get()
        .await?;

    assert!(
        escaped.is_empty(),
        "an `|` inside one filter never regroups the door's filter"
    );

    Ok(())
}

/// Documents why `src/` may not call `.create()` on a query builder: the framework's
/// `Builder::create` inserts through a fresh query and ignores the door's filter. If an upgrade
/// changes that, this test fails and the ban can be reconsidered.
#[laravel::test]
async fn builder_create_bypasses_the_door_and_is_therefore_banned(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let state = ws_a
        .query::<WorkflowState>()
        .create()
        .team_id(b.team.id)
        .name("Bypass")
        .await?;

    assert_eq!(state.team_id, b.team.id, "the insert landed in workspace B");

    Ok(())
}

/// The architecture test tells the door's `ws.create(input)` from the framework's builder create by
/// arity: a method call named `create` with one argument is allowed. This stops compiling if the
/// framework's `Builder::create` ever takes an argument, which would make that rule unsound.
#[test]
fn builder_create_takes_no_argument() {
    let builder_create: fn(&laravel::db::Builder<Issue>) -> <Issue as laravel::model::Model>::Create =
        laravel::db::Builder::<Issue>::create;
    let _ = builder_create;
}

#[laravel::test]
async fn memberships_of_lists_the_users_workspaces_first_membership_first(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let user = User::factory().create().await?;
    join(&b.workspace, &user, "member").await?;
    join(&a.workspace, &user, "admin").await?;

    let memberships = app::core::workspace::memberships_of(user.id).await?;

    let listed = memberships
        .iter()
        .map(|membership| (membership.workspace.id, membership.role.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(listed, vec![(b.workspace.id, "member"), (a.workspace.id, "admin")]);
    assert!(
        app::core::workspace::memberships_of(User::factory().create().await?.id)
            .await?
            .is_empty()
    );

    Ok(())
}

#[laravel::test]
async fn related_loads_relationships_of_door_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let issues = ws_a
        .query::<Issue>()
        .with(ws_a.related(Issue::team))
        .order_by(Issue::id)
        .get()
        .await?;

    assert_eq!(issues.len(), 3);
    assert!(issues.iter().all(|issue| issue.team.id == a.team.id));

    Ok(())
}

// --- The door's update and increment paths. ---

#[laravel::test]
async fn update_changes_a_row_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let issue = ws_a
        .update(&a.issues[0], |changes| changes.title("Renamed").priority(2))
        .await?;

    assert_eq!(
        (issue.id, issue.title.as_str(), issue.priority),
        (a.issues[0].id, "Renamed", 2)
    );
    app.assert_database_has("issues", json!({ "id": issue.id, "title": "Renamed", "priority": 2 }))
        .await;

    Ok(())
}

#[laravel::test]
async fn update_cannot_touch_a_row_of_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .update(&b.issues[0], |changes| changes.title("Hacked"))
        .await
        .unwrap_err();

    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_missing("issues", json!({ "title": "Hacked" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn update_cannot_change_workspace_id(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .update(&a.issues[0], |changes| changes.workspace_id(b.workspace.id))
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has(
        "issues",
        json!({ "id": a.issues[0].id, "workspace_id": a.workspace.id }),
    )
    .await;

    let error = ws_a
        .update(&a.states[0], |changes| changes.team_id(b.team.id))
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<WorkspaceViolation>().is_some(), "{error}");
    app.assert_database_has("workflow_states", json!({ "id": a.states[0].id, "team_id": a.team.id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn update_rejects_a_parent_from_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .update(&a.issues[0], |changes| changes.workflow_state_id(b.states[0].id))
        .await
        .unwrap_err();

    assert!(matches!(
        violation(&error),
        WorkspaceViolation::ForeignParent {
            column: "workflow_state_id",
            ..
        }
    ));
    app.assert_database_has(
        "issues",
        json!({ "id": a.issues[0].id, "workflow_state_id": a.issues[0].workflow_state_id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn update_rejects_a_non_member_user_reference(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .update(&a.issues[0], |changes| changes.assignee_user_id(b.user.id))
        .await
        .unwrap_err();

    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NotAMember {
            column: "assignee_user_id"
        }
    );
    app.assert_database_has("issues", json!({ "id": a.issues[0].id, "assignee_user_id": null }))
        .await;

    Ok(())
}

#[laravel::test]
async fn update_ignores_soft_deleted_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let trashed = ws_a.create(draft_issue(&a, 90).deleted_at(laravel::now())).await?;

    let error = ws_a
        .update(&trashed, |changes| changes.title("Revived"))
        .await
        .unwrap_err();

    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_missing("issues", json!({ "title": "Revived" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn update_touches_updated_at_like_php(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    app.travel(2.hours());

    let issue = ws_a.update(&a.issues[0], |changes| changes.title("Later")).await?;
    let team = ws_a.query::<Team>().find_or_fail(a.team.id).await?;
    ws_a.increment(&team, Team::issue_counter).await?;
    let team = ws_a.query::<Team>().find_or_fail(a.team.id).await?;

    let now = laravel::now().timestamp().as_second();
    assert_eq!(issue.updated_at.map(|at| at.as_second()), Some(now));
    assert_eq!(team.updated_at.map(|at| at.as_second()), Some(now));
    assert_ne!(team.updated_at, a.team.updated_at);

    Ok(())
}

#[laravel::test]
async fn increment_returns_consecutive_values(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let start = a.team.issue_counter;

    let first = ws_a.increment(&a.team, Team::issue_counter).await?;
    let second = ws_a.increment(&a.team, Team::issue_counter).await?;

    assert_eq!((first, second), (start + 1, start + 2));
    app.assert_database_has("teams", json!({ "id": a.team.id, "issue_counter": start + 2 }))
        .await;

    Ok(())
}

#[laravel::test]
async fn increment_cannot_touch_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a.increment(&b.team, Team::issue_counter).await.unwrap_err();

    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has(
        "teams",
        json!({ "id": b.team.id, "issue_counter": b.team.issue_counter }),
    )
    .await;

    Ok(())
}

/// The numbering flow `issues-create` needs: increment the team's counter and create the issue
/// with that number in one transaction, and a failed transaction gives the number back.
///
/// The test harness runs each test on one connection inside its own transaction, so two
/// concurrent transactions cannot be raced here. Concurrency rests on InnoDB: the increment is one
/// `UPDATE .. SET issue_counter = issue_counter + 1` that takes the row's exclusive lock until the
/// caller's transaction ends, and the value is read back inside that transaction, so a second
/// transaction blocks on the same row until the first commits or rolls back.
#[laravel::test]
async fn increment_is_atomic_within_a_transaction(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    // The fixture's issues are numbered 1..=3; start the counter past them...
    let team = ws_a.update(&a.team, |changes| changes.issue_counter(100_u64)).await?;
    let start = team.issue_counter;

    let issue = laravel::db::transaction(async |_| {
        let team = ws_a.query::<Team>().find_or_fail(a.team.id).await?;
        let number = ws_a.increment(&team, Team::issue_counter).await?;
        ws_a.create(draft_issue(&a, number)).await
    })
    .await?;
    assert_eq!(issue.number, start + 1);

    let failed: laravel::Result<()> = laravel::db::transaction(async |_| {
        ws_a.increment(&a.team, Team::issue_counter).await?;
        Err(laravel::abort(409))
    })
    .await;
    assert!(failed.is_err());
    app.assert_database_has("teams", json!({ "id": a.team.id, "issue_counter": start + 1 }))
        .await;

    Ok(())
}

fn ids<T>(rows: &[T], id: impl Fn(&T) -> u64) -> Vec<u64> {
    rows.iter().map(id).collect()
}
