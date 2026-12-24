mod support;

use app::core::workspace::{
    CurrentWorkspace, JoinRow, Operator, OperatorRole, Reference, Synced, WorkspaceOwned, WorkspaceViolation,
    add_member_as_operator, list_workspaces_for_operator, memberships_of, owned_through,
};
use app::core::workspace::{
    InvitationError, InvitationPreview, InvitationRef, InviteCandidate, InviteRole, JoinError, JoinOutcome,
    PendingInvitation, PublicWorkspace, Relationship, accept_invitation, decline_invitation, discover_workspaces,
    invitation_preview, join_workspace, pending_invitations,
};
use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::issues::models::{Attachment, Comment, IssueRelation, IssueResource, IssueSubscription, Reaction};
use app::modules::media::models::{ISSUE_RESOURCE_MEDIA, Media};
use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectLabel, ProjectMilestone, ProjectTeam};
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use app::modules::workspaces::models::{Workspace, WorkspaceInvitation, WorkspaceJoinRequest, WorkspaceMember};
use laravel::auth::Authenticate;
use laravel::db::Condition;
use laravel::model::{Column, Fill, create, model};
use laravel::prelude::{Json, Router};
use laravel::testing::prelude::*;
use laravel::time::SignedDuration;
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

/// PHP's `RequireWorkspace` sends a user with no workspace to onboarding (`tests/workspaces.rs` covers the rest).
#[laravel::test(app = app_with_probe)]
async fn user_without_workspace_is_sent_to_onboarding(app: Application) -> laravel::Result<()> {
    let loner = User::factory().create().await?;

    app.get("/__probe/workspace")
        .acting_as(&loner)
        .await
        .assert_redirect_to("/onboarding");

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

// --- The door's update, trash and increment paths. ---

/// The fill structs a handler would declare: each lists exactly the columns its form may change.
#[derive(Fill)]
#[fills(Issue)]
struct Rename {
    title: String,
    priority: u8,
}

#[derive(Fill)]
#[fills(Issue)]
struct Retitle {
    title: String,
}

#[derive(Fill)]
#[fills(Issue)]
struct MoveToWorkspace {
    workspace_id: u64,
}

#[derive(Fill)]
#[fills(Issue)]
struct ChangeState {
    workflow_state_id: u64,
}

#[derive(Fill)]
#[fills(Issue)]
struct Reassign {
    assignee_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Issue)]
struct Untrash {
    deleted_at: Option<laravel::time::Timestamp>,
}

#[derive(Fill)]
#[fills(Issue)]
struct Renumber {
    number: u64,
    team_id: u64,
}

#[derive(Fill)]
#[fills(WorkflowState)]
struct MoveState {
    team_id: u64,
}

#[derive(Fill)]
#[fills(WorkspaceMember)]
struct HandOver {
    user_id: u64,
}

#[derive(Fill)]
#[fills(Team)]
struct SetCounter {
    issue_counter: u64,
}

fn retitle(title: &str) -> Retitle {
    Retitle { title: title.into() }
}

#[laravel::test]
async fn update_changes_a_row_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let issue = ws_a
        .update(
            &a.issues[0],
            Rename {
                title: "Renamed".into(),
                priority: 2,
            },
        )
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

    let error = ws_a.update(&b.issues[0], retitle("Hacked")).await.unwrap_err();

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
        .update(
            &a.issues[0],
            MoveToWorkspace {
                workspace_id: b.workspace.id,
            },
        )
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<WorkspaceViolation>().is_some(), "{error}");
    app.assert_database_has(
        "issues",
        json!({ "id": a.issues[0].id, "workspace_id": a.workspace.id }),
    )
    .await;

    let error = ws_a
        .update(&a.states[0], MoveState { team_id: b.team.id })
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
        .update(
            &a.issues[0],
            ChangeState {
                workflow_state_id: b.states[0].id,
            },
        )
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
async fn update_to_a_non_member_reference_is_refused(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .update(
            &a.issues[0],
            Reassign {
                assignee_user_id: Some(b.user.id),
            },
        )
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
async fn update_with_a_stale_member_reference_still_edits_other_fields(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let colleague = User::factory().create().await?;
    let membership = join(&a.workspace, &colleague, "member").await?;
    let issue = ws_a
        .update(
            &a.issues[0],
            Reassign {
                assignee_user_id: Some(colleague.id),
            },
        )
        .await?;
    membership.delete().await?;

    let issue = ws_a.update(&issue, retitle("Still editable")).await?;

    assert_eq!(
        (issue.title.as_str(), issue.assignee_user_id),
        ("Still editable", Some(colleague.id))
    );

    Ok(())
}

#[laravel::test]
async fn update_with_a_trashed_parent_still_edits_other_fields(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project }).await?;
    let issue = ws_a
        .create(
            draft_issue(&a, 91)
                .project_id(project.id)
                .project_milestone_id(milestone.id),
        )
        .await?;
    ws_a.trash(&milestone).await?;

    let issue = ws_a.update(&issue, retitle("Still editable")).await?;

    assert_eq!(issue.project_milestone_id, Some(milestone.id));

    Ok(())
}

#[laravel::test]
async fn update_ignores_soft_deleted_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let trashed = ws_a.create(draft_issue(&a, 90).deleted_at(laravel::now())).await?;

    let error = ws_a.update(&trashed, retitle("Revived")).await.unwrap_err();

    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_missing("issues", json!({ "title": "Revived" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn update_cannot_set_deleted_at(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .update(
            &a.issues[0],
            Untrash {
                deleted_at: Some(laravel::now().timestamp()),
            },
        )
        .await
        .unwrap_err();

    assert_eq!(
        violation(&error),
        &WorkspaceViolation::Immutable { column: "deleted_at" }
    );
    app.assert_database_has("issues", json!({ "id": a.issues[0].id, "deleted_at": null }))
        .await;

    Ok(())
}

#[laravel::test]
async fn update_refuses_immutable_columns(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let membership = ws_a
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(a.user.id))
        .first_or_fail()
        .await?;

    let error = ws_a
        .update(&membership, HandOver { user_id: b.user.id })
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::Immutable { column: "user_id" });
    app.assert_database_has(
        "workspace_members",
        json!({ "id": membership.id, "user_id": a.user.id }),
    )
    .await;

    let error = ws_a
        .update(&a.team, SetCounter { issue_counter: 500 })
        .await
        .unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::Immutable {
            column: "issue_counter"
        }
    );

    // PHP never renumbers an issue or moves it to another team (`Issue::IMMUTABLE`).
    let error = ws_a
        .update(
            &a.issues[0],
            Renumber {
                number: 700,
                team_id: a.team.id,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::Immutable { column: "number" });

    Ok(())
}

#[laravel::test]
async fn update_touches_updated_at_like_php(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    // At a whole second, the framework's remedy for stores without fractions: the stamp, the stored
    // `timestamp` and `now()` cannot land on two sides of a second boundary, however each is
    // rounded or cut (the test was off by one second under load; close-out item 8).
    app.travel(2.hours()).freeze_second();

    let unchanged = ws_a.update(&a.issues[0], retitle(&a.issues[0].title)).await?;
    assert_eq!(
        unchanged.updated_at, a.issues[0].updated_at,
        "nothing dirty, nothing stamped, as PHP's save"
    );

    let issue = ws_a.update(&a.issues[0], retitle("Later")).await?;
    let team = ws_a.query::<Team>().find_or_fail(a.team.id).await?;
    ws_a.increment(&team, Team::issue_counter).await?;
    let team = ws_a.query::<Team>().find_or_fail(a.team.id).await?;

    let now = laravel::now().timestamp().as_second();
    assert_eq!(issue.updated_at.map(|at| at.as_second()), Some(now));
    assert_eq!(team.updated_at.map(|at| at.as_second()), Some(now));
    assert_ne!(team.updated_at, a.team.updated_at);

    Ok(())
}

/// A failed door write inside the caller's transaction is undone even when the caller ignores
/// the error and commits: the door's own transaction is a savepoint that rolls back.
#[laravel::test]
async fn failed_update_inside_a_caller_transaction_is_undone(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    laravel::db::transaction(async |_| {
        let moved = ws_a
            .update(
                &a.issues[0],
                MoveToWorkspace {
                    workspace_id: b.workspace.id,
                },
            )
            .await;
        let repointed = ws_a
            .update(
                &a.issues[1],
                ChangeState {
                    workflow_state_id: b.states[0].id,
                },
            )
            .await;
        assert!(moved.is_err() && repointed.is_err());
        ws_a.update(&a.issues[2], retitle("Committed")).await?;
        Ok(())
    })
    .await?;

    app.assert_database_has(
        "issues",
        json!({ "id": a.issues[0].id, "workspace_id": a.workspace.id }),
    )
    .await;
    app.assert_database_has(
        "issues",
        json!({ "id": a.issues[1].id, "workflow_state_id": a.issues[1].workflow_state_id }),
    )
    .await;
    app.assert_database_has("issues", json!({ "id": a.issues[2].id, "title": "Committed" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn unknown_and_foreign_parent_ids_are_indistinguishable(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let unknown = b.team.id + 1_000_000;

    let foreign = ws_a.create(draft_issue(&a, 92).team_id(b.team.id)).await.unwrap_err();
    let missing = ws_a.create(draft_issue(&a, 93).team_id(unknown)).await.unwrap_err();
    assert_eq!(violation(&foreign), violation(&missing));

    let foreign = ws_a
        .update(
            &a.issues[0],
            ChangeState {
                workflow_state_id: b.states[0].id,
            },
        )
        .await
        .unwrap_err();
    let missing = ws_a
        .update(
            &a.issues[0],
            ChangeState {
                workflow_state_id: b.states[0].id + 1_000_000,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(violation(&foreign), violation(&missing));

    let foreign = ws_a
        .update(
            &a.issues[0],
            Reassign {
                assignee_user_id: Some(b.user.id),
            },
        )
        .await
        .unwrap_err();
    let missing = ws_a
        .update(
            &a.issues[0],
            Reassign {
                assignee_user_id: Some(b.user.id + 1_000_000),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(violation(&foreign), violation(&missing));

    Ok(())
}

#[laravel::test]
async fn trash_soft_deletes_a_row_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    app.travel(1.hours()).freeze_second(); // whole second, as in `update_touches_updated_at_like_php`

    ws_a.trash(&a.issues[0]).await?;

    assert!(ws_a.query::<Issue>().find(a.issues[0].id).await?.is_none());
    let trashed = ws_a.query_with_trashed::<Issue>().find_or_fail(a.issues[0].id).await?;
    let now = laravel::now().timestamp().as_second();
    assert_eq!(trashed.deleted_at.map(|at| at.as_second()), Some(now));
    assert_eq!(trashed.updated_at.map(|at| at.as_second()), Some(now));

    let again = ws_a.trash(&trashed).await.unwrap_err();
    assert_eq!(violation(&again), &WorkspaceViolation::OutsideWorkspace);

    Ok(())
}

#[laravel::test]
async fn trash_cannot_touch_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a.trash(&b.issues[0]).await.unwrap_err();

    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has("issues", json!({ "id": b.issues[0].id, "deleted_at": null }))
        .await;
    assert!(
        ws_a.trash(&a.team).await.is_err(),
        "a model without soft deletes cannot be trashed"
    );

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
async fn increment_refuses_undeclared_columns(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let membership = ws_a
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(a.user.id))
        .first_or_fail()
        .await?;

    let error = ws_a.increment(&a.issues[0], Issue::team_id).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NotACounter { column: "team_id" }
    );
    let error = ws_a.increment(&membership, WorkspaceMember::user_id).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NotACounter { column: "user_id" }
    );

    app.assert_database_has("issues", json!({ "id": a.issues[0].id, "team_id": a.team.id }))
        .await;
    app.assert_database_has(
        "workspace_members",
        json!({ "id": membership.id, "user_id": a.user.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn trash_cannot_touch_a_parent_owned_row_of_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project }).await?;

    let error = ws_a.trash(&milestone).await.unwrap_err();

    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has("project_milestones", json!({ "id": milestone.id, "deleted_at": null }))
        .await;

    Ok(())
}

/// PHP's semantics: a save fires `updated`, a soft delete fires `deleting`/`deleted`/`trashed` (never
/// `updated`), an increment through the query builder fires nothing, a create fires `created`.
/// The door emits `Updated` once for an update, `Created` once for a create, and nothing for a
/// trash or an increment.
#[laravel::test]
async fn the_door_emits_model_events_like_php(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let events = laravel::event::fake();

    ws_a.update(&a.issues[0], retitle("Evented")).await?;
    events.assert_dispatched_times::<laravel::model::Updated<Issue>>(1);

    ws_a.trash(&a.issues[1]).await?;
    ws_a.increment(&a.team, Team::issue_counter).await?;
    events.assert_dispatched_times::<laravel::model::Updated<Issue>>(1);
    events.assert_not_dispatched::<laravel::model::Updated<Team>>();
    events.assert_not_dispatched::<laravel::model::Deleted<Issue>>();

    ws_a.create(draft_issue(&a, 95)).await?;
    events.assert_dispatched_times::<laravel::model::Created<Issue>>(1);

    Ok(())
}

/// `workflow_states` declaring its key and its reference to the team as counters, which the
/// architecture test forbids for `src/`, so only `increment`'s own guard stands in the way here.
#[model(table = "workflow_states")]
struct MisdeclaredState {
    id: u64,
    team_id: u64,
}

impl WorkspaceOwned for MisdeclaredState {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<Team, _>(MisdeclaredState::team_id)];
    const COUNTERS: &'static [Column<Self, u64>] = &[MisdeclaredState::id, MisdeclaredState::team_id];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Team>(MisdeclaredState::team_id, workspace_id)
    }
}

#[laravel::test]
async fn increment_refuses_keys_and_references_even_if_declared(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let state = ws_a
        .query::<MisdeclaredState>()
        .find(a.states[0].id)
        .await?
        .expect("the fixture's state");

    let error = ws_a.increment(&state, MisdeclaredState::id).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::NotACounter { column: "id" });
    let error = ws_a.increment(&state, MisdeclaredState::team_id).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NotACounter { column: "team_id" }
    );
    app.assert_database_has("workflow_states", json!({ "id": a.states[0].id, "team_id": a.team.id }))
        .await;

    Ok(())
}

#[test]
fn issue_counter_is_the_only_declared_counter() {
    assert_eq!(
        Team::COUNTERS.iter().map(|counter| counter.name()).collect::<Vec<_>>(),
        ["issue_counter"]
    );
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
    let mut team = a.team.clone();
    laravel::model::update!(team { issue_counter: 100_u64 }).await?;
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

#[laravel::test]
async fn for_member_by_slug_opens_the_door_for_members_only(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;

    let door = CurrentWorkspace::for_member_by_slug(&a.workspace.slug, a.user.id)
        .await?
        .expect("a member gets the door");
    assert_eq!(door.workspace().id, a.workspace.id);

    assert!(
        CurrentWorkspace::for_member_by_slug(&b.workspace.slug, a.user.id)
            .await?
            .is_none()
    );
    assert!(
        CurrentWorkspace::for_member_by_slug("no-such-workspace", a.user.id)
            .await?
            .is_none()
    );

    Ok(())
}

fn ids<T>(rows: &[T], id: impl Fn(&T) -> u64) -> Vec<u64> {
    rows.iter().map(id).collect()
}

// ---------------------------------------------------------------------------------------------
// The tenant root: creating a workspace and editing the door's own.

#[laravel::test]
async fn create_workspace_makes_the_creator_its_owner(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let door = CurrentWorkspace::create_workspace(user.id, "Café Ñandú", "open").await?;

    let workspace = door.workspace();
    assert_eq!(door.role(), "owner");
    assert_eq!(door.user_id(), user.id);
    assert_eq!(workspace.name, "Café Ñandú");
    assert_eq!(workspace.owner_user_id, user.id);
    assert_eq!(workspace.join_policy, "open");
    let suffix = workspace
        .slug
        .strip_prefix("cafe-nandu-")
        .expect("PHP's Str::slug of the name, then a suffix");
    assert_eq!(suffix.len(), 6);
    assert!(
        suffix.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()),
        "{suffix}"
    );
    app.assert_database_has(
        "workspace_members",
        json!({ "workspace_id": workspace.id, "user_id": user.id, "role": "owner" }),
    )
    .await;
    // The returned door works at once, for provisioning the first team in the same transaction.
    assert_eq!(door.query::<Team>().count().await?, 0);

    let unnamed = CurrentWorkspace::create_workspace(user.id, "¡¡!!", "private").await?;
    assert!(unnamed.workspace().slug.starts_with("workspace-"));

    Ok(())
}

#[laravel::test]
async fn create_workspace_refuses_an_unknown_policy_and_rolls_back_with_its_caller(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    assert!(
        CurrentWorkspace::create_workspace(user.id, "Acme", "public")
            .await
            .is_err()
    );
    let failed: laravel::Result<()> = laravel::db::transaction(async |_| {
        CurrentWorkspace::create_workspace(user.id, "Acme", "request").await?;
        Err(laravel::Error::msg("the caller's next step failed"))
    })
    .await;
    assert!(failed.is_err());

    app.assert_database_missing("workspaces", json!({ "owner_user_id": user.id }))
        .await;
    app.assert_database_missing("workspace_members", json!({ "user_id": user.id }))
        .await;

    Ok(())
}

#[derive(Fill)]
#[fills(Workspace)]
struct WorkspaceSettings {
    name: String,
    settings: Option<serde_json::Value>,
}

#[derive(Fill)]
#[fills(Workspace)]
struct ReSlug {
    slug: String,
}

#[derive(Fill)]
#[fills(Workspace)]
struct HandOverWorkspace {
    owner_user_id: u64,
}

#[laravel::test]
async fn update_workspace_changes_only_its_editable_columns(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let updated = ws_a
        .update_workspace(WorkspaceSettings {
            name: "Renamed".into(),
            settings: Some(json!({ "color": "#ff0000" })),
        })
        .await?;
    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.slug, a.workspace.slug);

    let error = ws_a
        .update_workspace(ReSlug {
            slug: "taken-over".into(),
        })
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::Immutable { column: "slug" });
    let error = ws_a
        .update_workspace(HandOverWorkspace {
            owner_user_id: b.user.id,
        })
        .await
        .unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::Immutable {
            column: "owner_user_id"
        }
    );

    app.assert_database_has(
        "workspaces",
        json!({ "id": a.workspace.id, "name": "Renamed", "slug": a.workspace.slug, "owner_user_id": a.user.id }),
    )
    .await;
    app.assert_database_has("workspaces", json!({ "id": b.workspace.id, "name": b.workspace.name }))
        .await;

    Ok(())
}

#[laravel::test]
async fn create_workspace_takes_the_next_suffix_when_a_slug_is_taken(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    create!(Workspace::factory() { slug: "acme-aaaaaa" }).await?;
    let mut suffixes = ["aaaaaa", "aaaaaa", "bbbbbb"].into_iter();

    let door = CurrentWorkspace::__create_workspace_with_suffixes(user.id, "Acme", "open", || {
        suffixes.next().unwrap_or("zzzzzz").to_owned()
    })
    .await?;

    assert_eq!(door.workspace().slug, "acme-bbbbbb");
    app.assert_database_has("workspace_members", json!({ "user_id": user.id, "role": "owner" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn create_workspace_refuses_an_owner_that_is_no_user(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let error = CurrentWorkspace::create_workspace(user.id + 1000, "Ghost", "open")
        .await
        .unwrap_err();

    assert_eq!(
        violation(&error),
        &WorkspaceViolation::ForeignParent {
            column: "owner_user_id",
            model: "User"
        }
    );
    app.assert_database_missing("workspaces", json!({ "name": "Ghost" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn update_workspace_with_builds_the_changes_from_the_locked_row(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    ws_a.update_workspace(WorkspaceSettings {
        name: a.workspace.name.clone(),
        settings: Some(json!({ "telegram": { "enabled": true } })),
    })
    .await?;

    // `ws_a.workspace()` still holds the row the door opened with: the closure sees the stored one.
    let updated = ws_a
        .update_workspace_with(|locked| {
            let mut settings = locked.settings.clone().unwrap_or_else(|| json!({}));
            settings["color"] = json!("#00ff00");
            WorkspaceSettings {
                name: locked.name.clone(),
                settings: Some(settings),
            }
        })
        .await?;

    assert_eq!(
        updated.settings,
        Some(json!({ "telegram": { "enabled": true }, "color": "#00ff00" }))
    );

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Console operators.

/// What a running command is handed; `src/` cannot build one, tests can through the console crate.
fn captured_console() -> laravel_console::console::Console {
    use laravel_console::console::{Console, ConsoleInternals};
    Console::captured()
}

#[laravel::test]
async fn operators_list_every_workspace_by_name(_app: Application) -> laravel::Result<()> {
    let console = captured_console();
    let operator = Operator::of(&console);
    let zeta = create!(Workspace::factory() { name: "Zeta" }).await?;
    let alpha = create!(Workspace::factory() { name: "Alpha" }).await?;

    assert_eq!(
        list_workspaces_for_operator(&operator).await?,
        [(alpha.id, "Alpha".to_owned()), (zeta.id, "Zeta".to_owned())]
    );

    Ok(())
}

#[laravel::test]
async fn operators_add_a_member_once_and_never_touch_an_existing_one(app: Application) -> laravel::Result<()> {
    let console = captured_console();
    let operator = Operator::of(&console);
    let (a, _b) = two_workspaces(&app).await?;
    let newcomer = User::factory().create().await?;

    add_member_as_operator(&operator, a.workspace.id, newcomer.id, OperatorRole::Guest).await?;
    add_member_as_operator(&operator, a.workspace.id, newcomer.id, OperatorRole::Admin).await?;
    add_member_as_operator(&operator, a.workspace.id, a.user.id, OperatorRole::Member).await?;

    let roles = memberships_of(newcomer.id)
        .await?
        .into_iter()
        .map(|membership| (membership.workspace_id, membership.role, membership.joined_at.is_some()))
        .collect::<Vec<_>>();
    assert_eq!(roles, [(a.workspace.id, "guest".to_owned(), true)]);
    app.assert_database_has(
        "workspace_members",
        json!({ "workspace_id": a.workspace.id, "user_id": a.user.id, "role": "owner" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn operators_cannot_add_to_a_missing_workspace_or_a_missing_user(app: Application) -> laravel::Result<()> {
    let console = captured_console();
    let operator = Operator::of(&console);
    let (a, _b) = two_workspaces(&app).await?;
    let newcomer = User::factory().create().await?;

    assert!(
        add_member_as_operator(&operator, a.workspace.id + 1000, newcomer.id, OperatorRole::Member)
            .await
            .is_err()
    );
    assert!(
        add_member_as_operator(&operator, a.workspace.id, newcomer.id + 1000, OperatorRole::Member)
            .await
            .is_err()
    );
    let failed: laravel::Result<()> = laravel::db::transaction(async |_| {
        add_member_as_operator(&operator, a.workspace.id, newcomer.id, OperatorRole::Member).await?;
        Err(laravel::Error::msg("the user creation failed after the membership"))
    })
    .await;
    assert!(failed.is_err());

    assert!(memberships_of(newcomer.id).await?.is_empty());

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Join rows.

async fn labels(fixture: &support::WsFixture, names: &[&str]) -> laravel::Result<Vec<Label>> {
    let door = fixture.door().await?;
    let mut labels = Vec::new();
    for name in names {
        labels.push(
            door.create(create!(Label {
                team_id: fixture.team.id,
                name: *name,
            }))
            .await?,
        );
    }
    Ok(labels)
}

async fn label_ids_of(door: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<u64>> {
    let mut ids = door
        .query::<IssueLabel>()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .get()
        .await?
        .into_iter()
        .map(|row| row.label_id)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    Ok(ids)
}

#[laravel::test]
async fn pivot_attach_sync_and_detach_join_rows_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let [bug, ux, docs] = <[Label; 3]>::try_from(labels(&a, &["bug", "ux", "docs"]).await?).unwrap();
    let issue = &a.issues[0];
    let labels_of = ws_a.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id);
    let events = laravel::event::fake();

    assert_eq!(labels_of.attach(&[bug.id, ux.id, bug.id]).await?, [bug.id, ux.id]);
    assert_eq!(labels_of.attach(&[bug.id]).await?, Vec::<u64>::new());
    assert_eq!(label_ids_of(&ws_a, issue).await?, [bug.id, ux.id]);

    let synced = labels_of.sync(&[ux.id, docs.id]).await?;
    assert_eq!(
        synced,
        Synced {
            attached: vec![docs.id],
            detached: vec![bug.id]
        }
    );
    assert_eq!(label_ids_of(&ws_a, issue).await?, [ux.id, docs.id]);

    assert_eq!(labels_of.detach(&[ux.id, bug.id]).await?, [ux.id]);
    assert_eq!(label_ids_of(&ws_a, issue).await?, [docs.id]);

    // PHP's `attach`/`detach`/`sync` write the join table directly: no model events.
    events.assert_not_dispatched::<laravel::model::Created<IssueLabel>>();
    events.assert_not_dispatched::<laravel::model::Deleted<IssueLabel>>();

    Ok(())
}

#[laravel::test]
async fn pivot_refuses_a_row_of_another_workspace_at_either_end(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let [own] = <[Label; 1]>::try_from(labels(&a, &["own"]).await?).unwrap();
    let [foreign] = <[Label; 1]>::try_from(labels(&b, &["foreign"]).await?).unwrap();
    let issue = &a.issues[0];
    let labels_of = ws_a.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id);

    let error = labels_of.attach(&[own.id, foreign.id]).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::ForeignParent {
            column: "label_id",
            model: "Label"
        }
    );
    let error = labels_of.sync(&[own.id, foreign.id]).await.unwrap_err();
    assert!(matches!(
        violation(&error),
        WorkspaceViolation::ForeignParent { column: "label_id", .. }
    ));
    let error = labels_of.attach(&[own.id + 10_000]).await.unwrap_err();
    assert!(matches!(
        violation(&error),
        WorkspaceViolation::ForeignParent { column: "label_id", .. }
    ));
    assert_eq!(
        label_ids_of(&ws_a, issue).await?,
        Vec::<u64>::new(),
        "the whole call rolled back"
    );

    // B's issue, with B's own label: A's door cannot attach, sync or detach on it.
    let ws_b = b.door().await?;
    ws_b.pivot(IssueLabel::issue_id, b.issues[0].id, IssueLabel::label_id)
        .attach(&[foreign.id])
        .await?;
    let theirs = ws_a.pivot(IssueLabel::issue_id, b.issues[0].id, IssueLabel::label_id);
    for error in [
        theirs.attach(&[foreign.id]).await.unwrap_err(),
        theirs.sync(&[]).await.unwrap_err(),
        theirs.detach(&[foreign.id]).await.unwrap_err(),
    ] {
        assert!(matches!(
            violation(&error),
            WorkspaceViolation::ForeignParent { column: "issue_id", .. }
        ));
    }
    assert_eq!(label_ids_of(&ws_b, &b.issues[0]).await?, [foreign.id]);

    // A trashed issue is not a parent either.
    ws_a.trash(&a.issues[1]).await?;
    let error = ws_a
        .pivot(IssueLabel::issue_id, a.issues[1].id, IssueLabel::label_id)
        .attach(&[own.id])
        .await
        .unwrap_err();
    assert!(matches!(
        violation(&error),
        WorkspaceViolation::ForeignParent { column: "issue_id", .. }
    ));

    Ok(())
}

/// `team_members` (PHP's `TeamMember`): owned through the team, and its user must be a member.
#[model(table = "team_members")]
struct TeamMemberRow {
    id: u64,
    team_id: u64,
    user_id: u64,
}

impl WorkspaceOwned for TeamMemberRow {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Team, _>(TeamMemberRow::team_id),
        Reference::member(TeamMemberRow::user_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Team>(TeamMemberRow::team_id, workspace_id)
    }
}

impl JoinRow for TeamMemberRow {
    const JOINED: [&'static str; 2] = [TeamMemberRow::team_id.name(), TeamMemberRow::user_id.name()];
}

#[laravel::test]
async fn pivot_to_users_takes_only_members_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let colleague = User::factory().create().await?;
    join(&a.workspace, &colleague, "member").await?;
    let members_of = ws_a.pivot(TeamMemberRow::team_id, a.team.id, TeamMemberRow::user_id);

    assert_eq!(members_of.attach(&[colleague.id]).await?, [colleague.id]);
    let error = members_of.attach(&[b.user.id]).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::NotAMember { column: "user_id" });
    app.assert_database_missing("team_members", json!({ "user_id": b.user.id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn pivot_needs_declared_references_at_both_ends(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    for pivot in [
        ws_a.pivot(IssueLabel::issue_id, a.issues[0].id, IssueLabel::id),
        ws_a.pivot(IssueLabel::id, a.issues[0].id, IssueLabel::label_id),
    ] {
        let error = pivot.attach(&[1]).await.unwrap_err();
        assert!(error.to_string().contains("`IssueLabel` joins"), "{error}");
    }
    let error = ws_a
        .pivot(IssueLabel::issue_id, a.issues[0].id, IssueLabel::issue_id)
        .sync(&[])
        .await
        .unwrap_err();
    assert!(error.to_string().contains("cannot be both ends of a join"), "{error}");
    assert_eq!(ws_a.query::<IssueLabel>().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn pivot_detach_reports_each_id_once(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let [bug] = <[Label; 1]>::try_from(labels(&a, &["bug"]).await?).unwrap();
    let labels_of = ws_a.pivot(IssueLabel::issue_id, a.issues[0].id, IssueLabel::label_id);
    labels_of.attach(&[bug.id]).await?;

    assert_eq!(labels_of.detach(&[bug.id, bug.id]).await?, [bug.id]);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Restore and hard delete.

#[derive(Fill)]
#[fills(Issue)]
struct AttachMilestone {
    project_milestone_id: Option<u64>,
}

/// A row copied from PHP may point across workspaces. `ON DELETE SET NULL` would then null B's
/// column when A deletes its milestone: the delete is refused and nothing changes.
#[laravel::test]
async fn force_delete_refuses_when_a_set_null_would_reach_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let b_first = b.issues[0].id;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project }).await?;
    laravel::db::query!("UPDATE issues SET project_milestone_id = {milestone.id} WHERE id = {b_first}")
        .statement()
        .await?;

    let error = ws_a.force_delete(&milestone).await.unwrap_err();

    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has("project_milestones", json!({ "id": milestone.id }))
        .await;
    app.assert_database_has(
        "issues",
        json!({ "id": b.issues[0].id, "project_milestone_id": milestone.id }),
    )
    .await;

    // Without the corrupt row, A's own issue follows the schema's SET NULL, as in PHP.
    laravel::db::query!("UPDATE issues SET project_milestone_id = NULL WHERE id = {b_first}")
        .statement()
        .await?;
    ws_a.update(
        &a.issues[0],
        AttachMilestone {
            project_milestone_id: Some(milestone.id),
        },
    )
    .await?;
    ws_a.force_delete(&milestone).await?;
    app.assert_database_has("issues", json!({ "id": a.issues[0].id, "project_milestone_id": null }))
        .await;

    Ok(())
}

/// `ON DELETE CASCADE` from a team reaches B's issue that points at it, directly or through a
/// cascaded issue of A (B's sub-issue whose parent is A's issue would be nulled).
#[laravel::test]
async fn force_delete_refuses_when_a_cascade_would_reach_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let (a_first, b_first, b_second) = (a.issues[0].id, b.issues[0].id, b.issues[1].id);

    // B's issue is moved onto A's team under a number A does not use (`team_id`+`number` is unique).
    laravel::db::query!("UPDATE issues SET team_id = {a.team.id}, number = 999 WHERE id = {b_first}")
        .statement()
        .await?;
    let error = ws_a.force_delete(&a.team).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has("issues", json!({ "id": b.issues[0].id, "team_id": a.team.id }))
        .await;
    app.assert_database_has("teams", json!({ "id": a.team.id })).await;
    laravel::db::query!("UPDATE issues SET team_id = {b.team.id}, number = 1 WHERE id = {b_first}")
        .statement()
        .await?;

    laravel::db::query!("UPDATE issues SET parent_issue_id = {a_first} WHERE id = {b_second}")
        .statement()
        .await?;
    let error = ws_a.force_delete(&a.team).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has(
        "issues",
        json!({ "id": b.issues[1].id, "parent_issue_id": a.issues[0].id }),
    )
    .await;
    app.assert_database_has("issues", json!({ "id": a.issues[0].id })).await;

    Ok(())
}

/// `github_linked_pull_requests` has two owners with a foreign key each, the issue and the
/// installation (Phase 5). Classified, its rows are judged on an issue's force delete: the
/// workspace's own rows go with the issue, and a row whose installation is another workspace's
/// refuses the delete, as any foreign dependant. (Until Task 5.0 the table had no model and every
/// such row answered `Unjudged`; no unclassified table points at a workspace table any more.)
#[laravel::test]
async fn force_delete_judges_github_linked_pull_requests_by_both_owners(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let own = installation(a.workspace.id).await?;
    let foreign = installation(b.workspace.id).await?;
    let kept = linked_pull_request(a.issues[0].id, own.id).await?;
    let corrupt = linked_pull_request(a.issues[1].id, foreign.id).await?;

    ws_a.force_delete(&a.issues[0]).await?;
    app.assert_database_missing("issues", json!({ "id": a.issues[0].id }))
        .await;
    app.assert_database_missing("github_linked_pull_requests", json!({ "id": kept.id }))
        .await;

    let error = ws_a.force_delete(&a.issues[1]).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has("issues", json!({ "id": a.issues[1].id })).await;
    app.assert_database_has(
        "github_linked_pull_requests",
        json!({ "id": corrupt.id, "issue_id": a.issues[1].id, "installation_id": foreign.id }),
    )
    .await;

    // An issue's own children (here a subscription) are judged and go with it.
    let (issue_id, user_id) = (a.issues[2].id, a.user.id);
    laravel::db::query!("INSERT INTO issue_subscriptions (issue_id, user_id) VALUES ({issue_id}, {user_id})")
        .statement()
        .await?;
    ws_a.force_delete(&a.issues[2]).await?;
    app.assert_database_missing("issues", json!({ "id": a.issues[2].id }))
        .await;
    app.assert_database_missing("issue_subscriptions", json!({ "issue_id": a.issues[2].id }))
        .await;

    Ok(())
}

#[laravel::test]
async fn restore_untrashes_only_a_trashed_row_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let ws_b = b.door().await?;
    ws_a.trash(&a.issues[0]).await?;
    ws_b.trash(&b.issues[0]).await?;
    let events = laravel::event::fake();

    let restored = ws_a.restore(&a.issues[0]).await?;
    assert!(restored.deleted_at.is_none());
    assert!(ws_a.query::<Issue>().find(a.issues[0].id).await?.is_some());
    events.assert_dispatched_times::<laravel::model::Updated<Issue>>(1);

    for row in [&b.issues[0], &a.issues[1]] {
        let error = ws_a.restore(row).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    }
    assert!(
        ws_b.query::<Issue>().find(b.issues[0].id).await?.is_none(),
        "B's row stays trashed"
    );

    Ok(())
}

#[laravel::test]
async fn force_delete_removes_only_a_row_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    ws_a.trash(&a.issues[1]).await?;
    let events = laravel::event::fake();

    ws_a.force_delete(&a.issues[0]).await?;
    ws_a.force_delete(&a.issues[1]).await?;
    events.assert_dispatched_times::<laravel::model::Deleted<Issue>>(2);
    app.assert_database_missing("issues", json!({ "id": a.issues[0].id }))
        .await;
    app.assert_database_missing("issues", json!({ "id": a.issues[1].id }))
        .await;

    let error = ws_a.force_delete(&b.issues[0]).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has("issues", json!({ "id": b.issues[0].id })).await;

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Join models of projects.

/// PHP deletes a label and `project_labels` cascades. With its model classified, the door judges
/// those rows: one of another workspace still refuses, the workspace's own cascade.
#[laravel::test]
async fn force_delete_judges_project_labels(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let [bug] = <[Label; 1]>::try_from(labels(&a, &["bug"]).await?).unwrap();
    let project_a = create!(Project::factory() { workspace: &a.workspace }).await?;
    let project_b = create!(Project::factory() { workspace: &b.workspace }).await?;
    ws_a.pivot(ProjectLabel::project_id, project_a.id, ProjectLabel::label_id)
        .attach(&[bug.id])
        .await?;
    let (project_b_id, bug_id) = (project_b.id, bug.id);
    laravel::db::query!("INSERT INTO project_labels (project_id, label_id) VALUES ({project_b_id}, {bug_id})")
        .statement()
        .await?;

    let error = ws_a.force_delete(&bug).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has(
        "project_labels",
        json!({ "project_id": project_b.id, "label_id": bug.id }),
    )
    .await;

    laravel::db::query!("DELETE FROM project_labels WHERE project_id = {project_b_id}")
        .statement()
        .await?;
    ws_a.force_delete(&bug).await?;
    app.assert_database_missing("project_labels", json!({ "label_id": bug.id }))
        .await;
    app.assert_database_missing("labels", json!({ "id": bug.id })).await;

    Ok(())
}

#[laravel::test]
async fn project_teams_join_only_teams_of_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let teams_of = ws_a.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id);

    assert_eq!(teams_of.attach(&[a.team.id]).await?, [a.team.id]);
    let error = teams_of.attach(&[b.team.id]).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::ForeignParent {
            column: "team_id",
            model: "Team"
        }
    );

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Invitations, join requests and discovery.

/// An invitation of `fixture`'s workspace, made through its owner's door as a handler would.
async fn invite(
    fixture: &support::WsFixture,
    email: &str,
    role: &str,
    token: &str,
) -> laravel::Result<WorkspaceInvitation> {
    let door = fixture.door().await?;
    let invited = door
        .invite(email, InviteRole::parse(role).expect("a role PHP accepts"))
        .await?;
    // A known token instead of the random one, so a test can name it (test setup only).
    let (id, token) = (invited.invitation.id, token.to_owned());
    laravel::db::query!("UPDATE workspace_invitations SET token = {token} WHERE id = {id}")
        .statement()
        .await?;
    Ok(door
        .query::<WorkspaceInvitation>()
        .find(id)
        .await?
        .expect("the invitation"))
}

fn token(seed: char) -> String {
    std::iter::repeat_n(seed, 64).collect()
}

#[laravel::test]
async fn an_invitation_token_shows_only_its_workspaces_public_fields(app: Application) -> laravel::Result<()> {
    let (_a, b) = two_workspaces(&app).await?;
    let invited = User::factory().create().await?;
    invite(&b, &invited.email.to_lowercase(), "admin", &token('b')).await?;

    let preview = invitation_preview(&token('b')).await?.expect("a usable token");

    assert_eq!(
        preview,
        InvitationPreview {
            email: invited.email.to_lowercase(),
            workspace_name: b.workspace.name.clone(),
            account_exists: true,
        }
    );
    let shown = serde_json::to_value(&preview)?;
    assert_eq!(
        shown.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["email", "workspace_name", "account_exists"]
    );
    assert!(invitation_preview(&token('z')).await?.is_none());

    // No account yet with that email.
    invite(&b, "nobody-yet@example.com", "member", &token('n')).await?;
    let preview = invitation_preview(&token('n')).await?.expect("a usable token");
    assert!(!preview.account_exists);

    Ok(())
}

#[laravel::test]
async fn an_unusable_invitation_is_unavailable_whatever_the_reason(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let invited = User::factory().create().await?;
    let expired = invite(&a, &invited.email, "member", &token('e')).await?;
    let accepted = invite(&a, "accepted@example.com", "member", &token('c')).await?;
    let declined = invite(&a, "declined@example.com", "member", &token('d')).await?;
    let (past, now) = (
        laravel::now().timestamp() - SignedDuration::from_hours(1),
        laravel::now().timestamp(),
    );
    let (expired_id, accepted_id, declined_id) = (expired.id, accepted.id, declined.id);
    laravel::db::query!("UPDATE workspace_invitations SET expires_at = {past} WHERE id = {expired_id}")
        .statement()
        .await?;
    laravel::db::query!("UPDATE workspace_invitations SET accepted_at = {now} WHERE id = {accepted_id}")
        .statement()
        .await?;
    laravel::db::query!("UPDATE workspace_invitations SET declined_at = {now} WHERE id = {declined_id}")
        .statement()
        .await?;

    for seed in ['e', 'c', 'd', 'x'] {
        assert!(invitation_preview(&token(seed)).await?.is_none(), "{seed}");
        let error = accept_invitation(InvitationRef::Token(&token(seed)), invited.id)
            .await
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<InvitationError>(),
            Some(&InvitationError::Unavailable)
        );
        assert_eq!(error.status(), 404);
    }
    assert!(memberships_of(invited.id).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn accepting_an_invitation_makes_a_member_with_its_role_once(app: Application) -> laravel::Result<()> {
    let (_a, b) = two_workspaces(&app).await?;
    let invited = create!(User::factory() { email: "Invited@Example.com" }).await?;
    let invitation = invite(&b, "invited@example.com", "admin", &token('b')).await?;

    let door = accept_invitation(InvitationRef::Token(&token('b')), invited.id).await?;

    assert_eq!(door.workspace().id, b.workspace.id);
    assert_eq!(door.role(), "admin");
    app.assert_database_has(
        "workspace_invitations",
        json!({ "id": invitation.id, "declined_at": null }),
    )
    .await;
    let stored = b
        .door()
        .await?
        .query::<WorkspaceInvitation>()
        .find(invitation.id)
        .await?
        .expect("the invitation");
    assert!(stored.accepted_at.is_some());
    // Consumed: a second use is unavailable, and the membership stays single.
    let error = accept_invitation(InvitationRef::Id(invitation.id), invited.id)
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<InvitationError>(),
        Some(&InvitationError::Unavailable)
    );
    assert_eq!(memberships_of(invited.id).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn an_invitation_is_only_for_its_email(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let invitation = invite(&b, "someone@example.com", "member", &token('b')).await?;

    // A's owner holding B's token, or B's invitation id, gets nothing in B. By id the answer is
    // the same as for no invitation at all, so pending ids cannot be enumerated.
    for (reference, refusal) in [
        (InvitationRef::Token(&token('b')), InvitationError::NotAddressedToYou),
        (InvitationRef::Id(invitation.id), InvitationError::Unavailable),
    ] {
        let error = accept_invitation(reference, a.user.id).await.unwrap_err();
        assert_eq!(error.downcast_ref::<InvitationError>(), Some(&refusal));
        let error = decline_invitation(reference, a.user.id).await.unwrap_err();
        assert_eq!(error.downcast_ref::<InvitationError>(), Some(&refusal));
    }
    assert!(
        CurrentWorkspace::for_member(b.workspace.clone(), a.user.id)
            .await?
            .is_none()
    );
    app.assert_database_has(
        "workspace_invitations",
        json!({ "id": invitation.id, "accepted_at": null, "declined_at": null }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn the_inbox_lists_only_usable_invitations_to_the_users_email(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let invited = create!(User::factory() { email: "Inbox@Example.com" }).await?;
    let to_b = invite(&b, "inbox@example.com", "guest", &token('b')).await?;
    let to_a = invite(&a, "inbox@example.com", "member", &token('a')).await?;
    invite(&a, "other@example.com", "member", &token('o')).await?;
    decline_invitation(InvitationRef::Id(to_a.id), invited.id).await?;

    let inbox = pending_invitations(invited.id).await?;

    assert_eq!(
        inbox,
        [PendingInvitation {
            id: to_b.id,
            role: "guest".into(),
            expires_at: to_b.expires_at,
            workspace: PublicWorkspace::from(&b.workspace),
            invited_by: Some(b.user.name.clone()),
        }]
    );

    Ok(())
}

#[laravel::test]
async fn a_member_of_a_cannot_list_bs_invitations_or_requests(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let outsider = User::factory().create().await?;
    invite(&b, "x@example.com", "member", &token('b')).await?;
    let ws_b = b.door().await?;
    let b_id = b.workspace.id;
    laravel::db::query!("UPDATE workspaces SET join_policy = 'request' WHERE id = {b_id}")
        .statement()
        .await?;
    join_workspace(&b.workspace.slug, outsider.id).await?;

    let ws_a = a.door().await?;
    assert_eq!(ws_a.query::<WorkspaceInvitation>().count().await?, 0);
    assert_eq!(ws_a.query::<WorkspaceJoinRequest>().count().await?, 0);
    assert_eq!(ws_b.query::<WorkspaceInvitation>().count().await?, 1);
    assert_eq!(ws_b.query::<WorkspaceJoinRequest>().count().await?, 1);

    // A's door cannot decide B's request: it is not a row of A.
    let request = ws_b.query::<WorkspaceJoinRequest>().first().await?.unwrap();
    let error = ws_a.decide_join_request(&request, true).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    assert!(memberships_of(outsider.id).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn joining_follows_the_join_policy(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let joiner = User::factory().create().await?;
    let set_policy = async |policy: &str| {
        let id = a.workspace.id;
        laravel::db::query!("UPDATE workspaces SET join_policy = {policy} WHERE id = {id}")
            .statement()
            .await
    };

    set_policy("private").await?;
    let error = join_workspace(&a.workspace.slug, joiner.id).await.unwrap_err();
    assert_eq!(error.downcast_ref::<JoinError>(), Some(&JoinError::Private));
    let error = join_workspace("no-such-slug", joiner.id).await.unwrap_err();
    assert_eq!(error.downcast_ref::<JoinError>(), Some(&JoinError::NotFound));

    set_policy("request").await?;
    let JoinOutcome::Requested { workspace, notify } = join_workspace(&a.workspace.slug, joiner.id).await? else {
        panic!("a request workspace takes a join request");
    };
    assert_eq!(workspace, PublicWorkspace::from(&a.workspace));
    assert_eq!(
        notify.iter().map(|recipient| recipient.id).collect::<Vec<_>>(),
        [a.user.id]
    );
    assert!(memberships_of(joiner.id).await?.is_empty());

    // The owner rejects, the user asks again (reset to pending), the owner approves.
    let ws_a = a.door().await?;
    let request = ws_a.query::<WorkspaceJoinRequest>().first().await?.unwrap();
    ws_a.decide_join_request(&request, false).await?;
    join_workspace(&a.workspace.slug, joiner.id).await?;
    let request = ws_a.query::<WorkspaceJoinRequest>().first().await?.unwrap();
    assert_eq!(
        (request.status.as_str(), request.responded_by_user_id),
        ("pending", None)
    );
    let decision = ws_a
        .decide_join_request(&request, true)
        .await?
        .expect("a pending request");
    assert!(decision.approved);
    assert_eq!(decision.requester.map(|user| user.id), Some(joiner.id));
    assert!(
        ws_a.decide_join_request(&request, false).await?.is_none(),
        "decided once"
    );
    let roles = memberships_of(joiner.id)
        .await?
        .into_iter()
        .map(|membership| (membership.workspace_id, membership.role))
        .collect::<Vec<_>>();
    assert_eq!(roles, [(a.workspace.id, "member".to_owned())]);

    // Open: straight in as a member; joining again is a no-op.
    let newcomer = User::factory().create().await?;
    set_policy("open").await?;
    let JoinOutcome::Member(door) = join_workspace(&a.workspace.slug, newcomer.id).await? else {
        panic!("an open workspace lets the user in");
    };
    assert_eq!(door.role(), "member");
    assert!(matches!(
        join_workspace(&a.workspace.slug, newcomer.id).await?,
        JoinOutcome::Member(_)
    ));
    assert_eq!(memberships_of(newcomer.id).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn only_owners_and_admins_decide_join_requests_or_search_users(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let member = User::factory().create().await?;
    join(&a.workspace, &member, "member").await?;
    let guest = User::factory().create().await?;
    join(&a.workspace, &guest, "guest").await?;
    let joiner = User::factory().create().await?;
    let id = a.workspace.id;
    laravel::db::query!("UPDATE workspaces SET join_policy = 'request' WHERE id = {id}")
        .statement()
        .await?;
    join_workspace(&a.workspace.slug, joiner.id).await?;

    for user in [&member, &guest] {
        let door = CurrentWorkspace::for_member(a.workspace.clone(), user.id)
            .await?
            .unwrap();
        let error = door.users_to_invite("someone").await.unwrap_err();
        assert_eq!(error.status(), 403);
        let request = door.query::<WorkspaceJoinRequest>().first().await?.unwrap();
        let error = door.decide_join_request(&request, true).await.unwrap_err();
        assert_eq!(error.status(), 403);
    }
    assert!(memberships_of(joiner.id).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn user_search_finds_non_members_and_marks_the_invited(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ana = create!(User::factory() { name: "Zana Uno", email: "zana1@example.com" }).await?;
    let bea = create!(User::factory() { name: "Zana Dos", email: "zana2@example.com" }).await?;
    join(&a.workspace, &ana, "member").await?;
    invite(&a, "zana2@example.com", "member", &token('a')).await?;
    // The search finds only people of the searcher's other workspaces.
    join(&b.workspace, &a.user, "guest").await?;
    join(&b.workspace, &bea, "member").await?;
    let ws_a = a.door().await?;

    assert_eq!(ws_a.users_to_invite("z").await?, Vec::<InviteCandidate>::new());
    let found = ws_a.users_to_invite("  zana ").await?;

    assert_eq!(
        found,
        [InviteCandidate {
            id: bea.id,
            name: "Zana Dos".into(),
            email: "zana2@example.com".into(),
            invited: true,
        }]
    );
    // B's invitation to the same email does not count for A.
    let ws_b = b.door().await?;
    let in_b = ws_b.users_to_invite("zana").await?;
    assert!(in_b.iter().all(|candidate| !candidate.invited), "{in_b:?}");

    Ok(())
}

#[laravel::test]
async fn discovery_lists_open_and_request_workspaces_with_the_users_relationship(
    _app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let mine = create!(Workspace::factory() { name: "Qx Mine", join_policy: "open" }).await?;
    join(&mine, &user, "member").await?;
    let asked = create!(Workspace::factory() { name: "Qx Asked", join_policy: "request" }).await?;
    let open = create!(Workspace::factory() { name: "Qx Open", join_policy: "open" }).await?;
    let request = create!(Workspace::factory() { name: "Qx Request", join_policy: "request" }).await?;
    create!(Workspace::factory() { name: "Qx Private", join_policy: "private" }).await?;
    join_workspace(&asked.slug, user.id).await?;

    let found = discover_workspaces(user.id, " qx ").await?;

    assert_eq!(
        found
            .iter()
            .map(|row| (row.name.as_str(), row.relationship))
            .collect::<Vec<_>>(),
        [
            ("Qx Asked", Relationship::Pending),
            ("Qx Mine", Relationship::Member),
            ("Qx Open", Relationship::Open),
            ("Qx Request", Relationship::Request),
        ]
    );
    assert_eq!(found[2].slug, open.slug);
    assert_eq!(found[3].slug, request.slug);
    assert!(discover_workspaces(user.id, "   ").await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn memberships_are_written_only_through_the_named_paths(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let guest = User::factory().create().await?;
    let membership = join(&a.workspace, &guest, "guest").await?;
    let ws_guest = CurrentWorkspace::for_member(a.workspace.clone(), guest.id)
        .await?
        .unwrap();

    let error = ws_guest
        .create(
            WorkspaceMember::create()
                .user_id(b.user.id)
                .role("owner")
                .joined_at(laravel::now()),
        )
        .await
        .unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NamedPathsOnly {
            model: "WorkspaceMember"
        }
    );
    let error = ws_guest
        .update(&membership, Promote { role: "owner".into() })
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::Immutable { column: "role" });
    for error in [
        ws_guest.force_delete(&membership).await.unwrap_err(),
        ws_guest.trash(&membership).await.unwrap_err(),
    ] {
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::NamedPathsOnly {
                model: "WorkspaceMember"
            }
        );
    }
    app.assert_database_has("workspace_members", json!({ "id": membership.id, "role": "guest" }))
        .await;
    assert!(
        memberships_of(b.user.id)
            .await?
            .iter()
            .all(|m| m.workspace_id != a.workspace.id)
    );

    Ok(())
}

#[derive(Fill)]
#[fills(WorkspaceMember)]
struct Promote {
    role: String,
}

/// PHP lets a signed-in user change their email without proving it; the inbox and the id paths
/// therefore want a verified email. The token path proves the mailbox and stays open.
#[laravel::test]
async fn the_inbox_and_id_paths_want_a_verified_email(app: Application) -> laravel::Result<()> {
    let (_a, b) = two_workspaces(&app).await?;
    let unverified = create!(User::factory().unverified() { email: "claimed@example.com" }).await?;
    let invitation = invite(&b, "claimed@example.com", "member", &token('b')).await?;

    assert!(pending_invitations(unverified.id).await?.is_empty());
    for result in [
        accept_invitation(InvitationRef::Id(invitation.id), unverified.id)
            .await
            .map(|_| ()),
        decline_invitation(InvitationRef::Id(invitation.id), unverified.id).await,
    ] {
        let error = result.unwrap_err();
        assert_eq!(
            error.downcast_ref::<InvitationError>(),
            Some(&InvitationError::Unavailable)
        );
    }
    assert!(memberships_of(unverified.id).await?.is_empty());

    let door = accept_invitation(InvitationRef::Token(&token('b')), unverified.id).await?;
    assert_eq!(door.workspace().id, b.workspace.id);

    Ok(())
}

/// The database's collation calls `josé` and `jose` equal; PHP's `strtolower` (and the door) do not.
#[laravel::test]
async fn invitation_emails_compare_like_php_not_like_the_collation(app: Application) -> laravel::Result<()> {
    let (_a, b) = two_workspaces(&app).await?;
    let accented = create!(User::factory() { email: "josé@example.com" }).await?;
    invite(&b, "jose@example.com", "admin", &token('b')).await?;

    assert!(pending_invitations(accented.id).await?.is_empty());
    let error = accept_invitation(InvitationRef::Token(&token('b')), accented.id)
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<InvitationError>(),
        Some(&InvitationError::NotAddressedToYou)
    );
    let preview = invitation_preview(&token('b')).await?.unwrap();
    assert!(!preview.account_exists, "josé@ is not an account for jose@");

    Ok(())
}

#[laravel::test]
async fn a_short_token_is_refused_before_any_lookup(app: Application) -> laravel::Result<()> {
    let (_a, b) = two_workspaces(&app).await?;
    let invited = User::factory().create().await?;
    let short = "s".repeat(20);
    invite(&b, &invited.email, "member", &short).await?;

    assert!(invitation_preview(&short).await?.is_none());
    let error = accept_invitation(InvitationRef::Token(&short), invited.id)
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<InvitationError>(),
        Some(&InvitationError::Unavailable)
    );

    Ok(())
}

#[laravel::test]
async fn accepting_as_a_member_keeps_the_role_and_consumes_the_invitation(app: Application) -> laravel::Result<()> {
    let (_a, b) = two_workspaces(&app).await?;
    let existing = User::factory().create().await?;
    join(&b.workspace, &existing, "guest").await?;
    let invitation = invite(&b, &existing.email, "admin", &token('b')).await?;
    let events = laravel::event::fake();

    let door = accept_invitation(InvitationRef::Token(&token('b')), existing.id).await?;

    assert_eq!(door.role(), "guest");
    events.assert_dispatched_times::<laravel::model::Updated<WorkspaceInvitation>>(1);
    let stored = b
        .door()
        .await?
        .query::<WorkspaceInvitation>()
        .find(invitation.id)
        .await?
        .unwrap();
    assert!(stored.accepted_at.is_some());

    Ok(())
}

#[laravel::test]
async fn the_inbox_skips_expired_and_accepted_invitations(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let invited = User::factory().create().await?;
    let expired = invite(&a, &invited.email, "member", &token('e')).await?;
    invite(&b, &invited.email, "member", &token('b')).await?;
    accept_invitation(InvitationRef::Token(&token('b')), invited.id).await?;
    let (past, expired_id) = (laravel::now().timestamp() - SignedDuration::from_hours(1), expired.id);
    laravel::db::query!("UPDATE workspace_invitations SET expires_at = {past} WHERE id = {expired_id}")
        .statement()
        .await?;

    assert!(pending_invitations(invited.id).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_join_request_notifies_owners_and_admins_only(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let admin = User::factory().create().await?;
    join(&a.workspace, &admin, "admin").await?;
    let member = User::factory().create().await?;
    join(&a.workspace, &member, "member").await?;
    let joiner = User::factory().create().await?;
    let id = a.workspace.id;
    laravel::db::query!("UPDATE workspaces SET join_policy = 'request' WHERE id = {id}")
        .statement()
        .await?;

    let JoinOutcome::Requested { notify, .. } = join_workspace(&a.workspace.slug, joiner.id).await? else {
        panic!("a request workspace takes a join request");
    };

    let mut ids = notify.iter().map(|recipient| recipient.id).collect::<Vec<_>>();
    ids.sort_unstable();
    let mut expected = vec![a.user.id, admin.id];
    expected.sort_unstable();
    assert_eq!(ids, expected);

    Ok(())
}

#[laravel::test]
async fn user_search_returns_at_most_ten(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    join(&b.workspace, &a.user, "guest").await?;
    for number in 0..12 {
        let person = create!(User::factory() { name: format!("Limit Person {number:02}") }).await?;
        join(&b.workspace, &person, "member").await?;
    }

    assert_eq!(a.door().await?.users_to_invite("limit person").await?.len(), 10);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Inviting: only through `ws.invite`.

#[laravel::test]
async fn only_owners_and_admins_invite(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    for role in ["member", "guest"] {
        let user = User::factory().create().await?;
        join(&a.workspace, &user, role).await?;
        let door = CurrentWorkspace::for_member(a.workspace.clone(), user.id)
            .await?
            .unwrap();
        let error = door.invite("friend@example.com", InviteRole::Admin).await.unwrap_err();
        assert_eq!(error.status(), 403);
        assert!(
            error.to_string().contains("Only owners or admins can invite."),
            "{error}"
        );
    }
    let admin = User::factory().create().await?;
    join(&a.workspace, &admin, "admin").await?;
    let door = CurrentWorkspace::for_member(a.workspace.clone(), admin.id)
        .await?
        .unwrap();

    let invited = door.invite("friend@example.com", InviteRole::Admin).await?;

    assert_eq!(
        invited.invitation.role, "admin",
        "an admin may invite admins, as in PHP"
    );
    assert_eq!(invited.invitation.invited_by_user_id, admin.id);
    assert_eq!(
        door.query::<WorkspaceInvitation>().count().await?,
        1,
        "the members' attempts wrote nothing"
    );

    Ok(())
}

#[laravel::test]
async fn invite_writes_phps_invitation_and_returns_the_token_once(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let before = laravel::now().timestamp();

    let invited = ws_a.invite("  Mixed@Case.Example ", InviteRole::Guest).await?;

    let invitation = &invited.invitation;
    assert_eq!(invitation.email, "mixed@case.example");
    assert_eq!(invitation.role, "guest");
    assert_eq!(invitation.invited_by_user_id, a.user.id);
    assert_eq!(invited.workspace_name, a.workspace.name);
    assert_eq!(invited.inviter_name, a.user.name);
    assert_eq!(invited.token.len(), 64);
    assert!(invited.token.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    assert_eq!(
        invitation.token.as_str(),
        invited.token,
        "the row holds the token the mail carries"
    );
    let lifetime = invitation.expires_at.duration_since(before);
    assert!(
        lifetime > SignedDuration::from_hours(72) - SignedDuration::from_secs(2)
            && lifetime < SignedDuration::from_hours(73),
        "{lifetime:?}"
    );
    assert!(invitation.accepted_at.is_none() && invitation.declined_at.is_none());
    let shown = serde_json::to_value(invitation)?;
    assert!(shown.get("token").is_none(), "{shown}");
    assert!(!format!("{invitation:?}").contains(&invited.token));

    let other = ws_a.invite("other@example.com", InviteRole::Member).await?;
    assert_ne!(other.token, invited.token);

    for email in ["", "   ", &format!("{}@example.com", "x".repeat(250))] {
        let error = ws_a.invite(email, InviteRole::Member).await.unwrap_err();
        assert_eq!(error.status(), 422, "{email:?}");
    }

    Ok(())
}

/// PHP's `updateOrCreate` on (workspace, email): re-inviting re-issues the one invitation, whatever
/// its state, with a new token, role, inviter and expiry, and clears accepted/declined. An email that
/// is already a member's is invited all the same.
#[laravel::test]
async fn reinviting_reissues_the_invitation(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let invited_user = User::factory().create().await?;
    let first = ws_a.invite(&invited_user.email, InviteRole::Guest).await?;
    accept_invitation(InvitationRef::Token(&first.token), invited_user.id).await?;
    let admin = User::factory().create().await?;
    join(&a.workspace, &admin, "admin").await?;
    let ws_admin = CurrentWorkspace::for_member(a.workspace.clone(), admin.id)
        .await?
        .unwrap();

    let second = ws_admin
        .invite(&invited_user.email.to_uppercase(), InviteRole::Admin)
        .await?;

    assert_eq!(second.invitation.id, first.invitation.id);
    assert_ne!(second.token, first.token);
    assert_eq!(second.invitation.role, "admin");
    assert_eq!(second.invitation.invited_by_user_id, admin.id);
    assert!(second.invitation.accepted_at.is_none() && second.invitation.declined_at.is_none());
    assert!(
        invitation_preview(&first.token).await?.is_none(),
        "the old link is dead"
    );
    assert!(invitation_preview(&second.token).await?.is_some());
    assert_eq!(ws_a.query::<WorkspaceInvitation>().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn invitations_and_join_requests_are_not_written_through_the_generic_door(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let invitation = ws_a.invite("x@example.com", InviteRole::Member).await?.invitation;
    let joiner = User::factory().create().await?;
    let id = a.workspace.id;
    laravel::db::query!("UPDATE workspaces SET join_policy = 'request' WHERE id = {id}")
        .statement()
        .await?;
    join_workspace(&a.workspace.slug, joiner.id).await?;
    let request = ws_a.query::<WorkspaceJoinRequest>().first().await?.unwrap();

    let refusals = [
        ws_a.create(
            WorkspaceInvitation::create()
                .email("y@example.com")
                .role("admin")
                .token(token('y'))
                .invited_by_user_id(a.user.id)
                .expires_at(laravel::now().timestamp()),
        )
        .await
        .map(|_| ())
        .unwrap_err(),
        ws_a.update(&invitation, InvitationRole { role: "admin".into() })
            .await
            .map(|_| ())
            .unwrap_err(),
        ws_a.force_delete(&invitation).await.unwrap_err(),
        ws_a.create(WorkspaceJoinRequest::create().user_id(b.user.id).status("approved"))
            .await
            .map(|_| ())
            .unwrap_err(),
        ws_a.update(
            &request,
            RequestStatus {
                status: "approved".into(),
            },
        )
        .await
        .map(|_| ())
        .unwrap_err(),
        ws_a.force_delete(&request).await.unwrap_err(),
    ];
    for error in refusals {
        assert!(
            matches!(violation(&error), WorkspaceViolation::NamedPathsOnly { .. }),
            "{error}"
        );
    }
    let stored = ws_a.query::<WorkspaceInvitation>().find(invitation.id).await?.unwrap();
    assert_eq!(stored.role, "member");
    let stored = ws_a.query::<WorkspaceJoinRequest>().find(request.id).await?.unwrap();
    assert_eq!(stored.status, "pending");

    Ok(())
}

#[derive(Fill)]
#[fills(WorkspaceInvitation)]
struct InvitationRole {
    role: String,
}

#[derive(Fill)]
#[fills(WorkspaceJoinRequest)]
struct RequestStatus {
    status: String,
}

/// A's admin inviting the address B invited writes A's own invitation; B's stays as it was.
#[laravel::test]
async fn inviting_in_a_never_touches_bs_invitation(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let in_b = b.door().await?.invite("shared@example.com", InviteRole::Guest).await?;

    let in_a = a.door().await?.invite("shared@example.com", InviteRole::Admin).await?;

    assert_ne!(in_a.invitation.id, in_b.invitation.id);
    let stored = b
        .door()
        .await?
        .query::<WorkspaceInvitation>()
        .find(in_b.invitation.id)
        .await?
        .unwrap();
    assert_eq!(
        (stored.role.as_str(), stored.token.as_str()),
        ("guest", in_b.token.as_str())
    );
    assert!(
        a.door()
            .await?
            .query::<WorkspaceInvitation>()
            .find(in_b.invitation.id)
            .await?
            .is_none()
    );

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Phase 2: the issues module's children, `Issue::IMMUTABLE`, `ws.lock`.

#[laravel::test]
async fn comments_stay_in_their_issues_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let outsider = User::factory().create().await?;
    let b_comment = create!(Comment::factory() { issue_id: b.issues[0].id, user_id: b.user.id }).await?;

    assert_eq!(ws_a.query::<Comment>().count().await?, 0);
    let own = ws_a
        .create(Comment::create().issue_id(a.issues[0].id).user_id(a.user.id).body("hi"))
        .await?;
    for (draft, expected) in [
        (
            Comment::create().issue_id(b.issues[0].id).user_id(a.user.id).body("x"),
            WorkspaceViolation::ForeignParent {
                column: "issue_id",
                model: "Issue",
            },
        ),
        (
            Comment::create()
                .issue_id(a.issues[0].id)
                .user_id(a.user.id)
                .parent_comment_id(b_comment.id)
                .body("x"),
            WorkspaceViolation::ForeignParent {
                column: "parent_comment_id",
                model: "Comment",
            },
        ),
        (
            Comment::create()
                .issue_id(a.issues[0].id)
                .user_id(outsider.id)
                .body("x"),
            WorkspaceViolation::NotAMember { column: "user_id" },
        ),
    ] {
        let error = ws_a.create(draft).await.unwrap_err();
        assert_eq!(violation(&error), &expected);
    }
    assert_eq!(ws_a.query::<Comment>().count().await?, 1);

    // The author left the workspace: the comment stays readable and editable (its body).
    let author = User::factory().create().await?;
    join(&a.workspace, &author, "member").await?;
    let theirs = ws_a
        .create(
            Comment::create()
                .issue_id(a.issues[0].id)
                .user_id(author.id)
                .body("before"),
        )
        .await?;
    let author_id = author.id;
    laravel::db::query!("DELETE FROM workspace_members WHERE user_id = {author_id}")
        .statement()
        .await?;
    assert!(ws_a.query::<Comment>().find(theirs.id).await?.is_some());
    let edited = ws_a.update(&theirs, CommentBody { body: "after".into() }).await?;
    assert_eq!(edited.body, "after");
    let error = ws_a
        .update(&own, CommentAuthor { user_id: b.user.id })
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::Immutable { column: "user_id" });

    Ok(())
}

#[derive(Fill)]
#[fills(Comment)]
struct CommentBody {
    body: String,
}

#[derive(Fill)]
#[fills(Comment)]
struct CommentAuthor {
    user_id: u64,
}

#[laravel::test]
async fn relations_need_both_issues_in_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let outsider = User::factory().create().await?;
    // An incoming relation from B's issue to A's issue (a corrupt row): A's door never returns it.
    create!(IssueRelation::factory() {
        source_issue_id: b.issues[0].id,
        target_issue_id: a.issues[0].id,
    })
    .await?;

    let incoming = ws_a
        .query::<IssueRelation>()
        .filter(IssueRelation::target_issue_id.eq(a.issues[0].id))
        .get()
        .await?;
    assert!(incoming.is_empty());
    let own = ws_a
        .create(
            IssueRelation::create()
                .source_issue_id(a.issues[0].id)
                .target_issue_id(a.issues[1].id)
                .kind("blocks")
                .created_by_user_id(a.user.id),
        )
        .await?;
    for (draft, expected) in [
        (
            IssueRelation::create()
                .source_issue_id(a.issues[0].id)
                .target_issue_id(b.issues[1].id)
                .kind("related"),
            WorkspaceViolation::ForeignParent {
                column: "target_issue_id",
                model: "Issue",
            },
        ),
        (
            IssueRelation::create()
                .source_issue_id(b.issues[0].id)
                .target_issue_id(a.issues[1].id)
                .kind("related"),
            WorkspaceViolation::ForeignParent {
                column: "source_issue_id",
                model: "Issue",
            },
        ),
        (
            IssueRelation::create()
                .source_issue_id(a.issues[1].id)
                .target_issue_id(a.issues[2].id)
                .kind("related")
                .created_by_user_id(outsider.id),
            WorkspaceViolation::NotAMember {
                column: "created_by_user_id",
            },
        ),
    ] {
        let error = ws_a.create(draft).await.unwrap_err();
        assert_eq!(violation(&error), &expected);
    }

    ws_a.force_delete(&own).await?;
    assert_eq!(ws_a.query::<IssueRelation>().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn resources_and_their_media_stay_in_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let outsider = User::factory().create().await?;
    let b_resource = create!(IssueResource::factory() { issue_id: b.issues[0].id }).await?;
    create!(Media::factory() { model_id: b_resource.id }).await?;
    let a_resource = ws_a
        .create(
            IssueResource::create()
                .issue_id(a.issues[0].id)
                .kind("file")
                .name("spec.pdf")
                .created_by_user_id(a.user.id),
        )
        .await?;
    // A media row of A's resource, and one of an unknown owner type with the same id: only the
    // first is in A.
    let a_media = create!(Media::factory() { model_id: a_resource.id }).await?;
    create!(Media::factory() { model_type: r"App\Models\Something", model_id: a_resource.id }).await?;

    assert_eq!(ws_a.query::<IssueResource>().count().await?, 1);
    let visible = ws_a.query::<Media>().get().await?;
    assert_eq!(visible.iter().map(|media| media.id).collect::<Vec<_>>(), [a_media.id]);

    for (draft, expected) in [
        (
            IssueResource::create().issue_id(b.issues[0].id).kind("link").name("x"),
            WorkspaceViolation::ForeignParent {
                column: "issue_id",
                model: "Issue",
            },
        ),
        (
            IssueResource::create()
                .issue_id(a.issues[0].id)
                .kind("link")
                .name("x")
                .created_by_user_id(outsider.id),
            WorkspaceViolation::NotAMember {
                column: "created_by_user_id",
            },
        ),
    ] {
        let error = ws_a.create(draft).await.unwrap_err();
        assert_eq!(violation(&error), &expected);
    }

    // A handler attaching a file reads the resource through the door first: B's is not there.
    assert!(ws_a.query::<IssueResource>().find(b_resource.id).await?.is_none());
    // And a media row for B's resource is refused even if written straight away.
    let error = ws_a
        .create(
            Media::create()
                .model_type(ISSUE_RESOURCE_MEDIA)
                .model_id(b_resource.id)
                .collection_name("attachment")
                .name("x")
                .file_name("x.pdf")
                .disk("public")
                .size(1_u64)
                .manipulations(json!([]))
                .custom_properties(json!([]))
                .generated_conversions(json!([]))
                .responsive_images(json!([])),
        )
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);

    // The resource still has a media row: deleting it would orphan the row and its file.
    let error = ws_a.force_delete(&a_resource).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::PolymorphicDependants { table: "media" }
    );
    ws_a.force_delete(&a_media).await?;
    ws_a.force_delete(&a_resource).await?;
    assert_eq!(ws_a.query::<IssueResource>().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_dead_models_are_judged_but_never_written(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let a_comment = create!(Comment::factory() { issue_id: a.issues[0].id, user_id: a.user.id }).await?;
    let b_comment = create!(Comment::factory() { issue_id: b.issues[0].id, user_id: b.user.id }).await?;
    create!(IssueSubscription::factory() { issue_id: b.issues[0].id, user_id: b.user.id }).await?;
    create!(Attachment::factory() { issue_id: b.issues[0].id, uploaded_by_user_id: b.user.id }).await?;
    create!(Reaction::factory() { comment_id: b_comment.id, user_id: b.user.id }).await?;

    assert_eq!(ws_a.query::<IssueSubscription>().count().await?, 0);
    assert_eq!(ws_a.query::<Attachment>().count().await?, 0);
    assert_eq!(ws_a.query::<Reaction>().count().await?, 0);
    let error = ws_a
        .create(
            Reaction::create()
                .comment_id(a_comment.id)
                .user_id(a.user.id)
                .emoji("👍"),
        )
        .await
        .unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::NamedPathsOnly { model: "Reaction" }
    );

    Ok(())
}

/// Deleting an issue follows `CASCADE` into its comments (and their replies and reactions),
/// relations, resources and subscriptions inside the workspace, and no longer answers `Unjudged`.
/// A row of B reached by the cascade still refuses.
#[laravel::test]
async fn force_delete_of_an_issue_judges_its_new_children(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let issue = &a.issues[0];
    let comment = create!(Comment::factory() { issue_id: issue.id, user_id: a.user.id }).await?;
    let reply = create!(Comment::factory() {
        issue_id: issue.id,
        user_id: a.user.id,
        parent_comment_id: comment.id,
    })
    .await?;
    create!(Reaction::factory() { comment_id: reply.id, user_id: a.user.id }).await?;
    create!(IssueRelation::factory() { source_issue_id: issue.id, target_issue_id: a.issues[1].id }).await?;
    create!(IssueRelation::factory() { source_issue_id: a.issues[2].id, target_issue_id: issue.id }).await?;
    create!(IssueResource::factory() { issue_id: issue.id }).await?;
    create!(IssueSubscription::factory() { issue_id: issue.id, user_id: a.user.id }).await?;
    create!(Attachment::factory() { issue_id: issue.id, comment_id: comment.id, uploaded_by_user_id: a.user.id })
        .await?;

    // A corrupt relation of B pointing at A's issue (CASCADE on target) refuses the delete.
    let corrupt =
        create!(IssueRelation::factory() { source_issue_id: b.issues[0].id, target_issue_id: issue.id }).await?;
    let error = ws_a.force_delete(issue).await.unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    app.assert_database_has("issue_relations", json!({ "id": corrupt.id }))
        .await;
    app.assert_database_has("comments", json!({ "id": comment.id })).await;

    let corrupt_id = corrupt.id;
    laravel::db::query!("DELETE FROM issue_relations WHERE id = {corrupt_id}")
        .statement()
        .await?;
    ws_a.force_delete(issue).await?;

    let issue_id = issue.id;
    for (table, column) in [
        ("comments", "issue_id"),
        ("issue_resources", "issue_id"),
        ("issue_subscriptions", "issue_id"),
        ("attachments", "issue_id"),
        ("issue_relations", "source_issue_id"),
        ("issue_relations", "target_issue_id"),
    ] {
        app.assert_database_missing(table, json!({ column: issue_id })).await;
    }
    app.assert_database_missing("reactions", json!({ "comment_id": reply.id }))
        .await;

    Ok(())
}

#[derive(Fill)]
#[fills(Issue)]
struct MoveIssue {
    team_id: u64,
}

#[derive(Fill)]
#[fills(Issue)]
struct RenumberIssue {
    number: u64,
}

#[derive(Fill)]
#[fills(Issue)]
struct ReauthorIssue {
    creator_user_id: u64,
}

#[laravel::test]
async fn an_issue_keeps_its_team_number_and_creator(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let other_team = create!(Team::factory() { workspace: &a.workspace, key: "OTH" }).await?;
    let colleague = User::factory().create().await?;
    join(&a.workspace, &colleague, "member").await?;
    let issue = &a.issues[0];

    for (error, column) in [
        (
            ws_a.update(issue, MoveIssue { team_id: other_team.id })
                .await
                .unwrap_err(),
            "team_id",
        ),
        (
            ws_a.update(issue, RenumberIssue { number: 999 }).await.unwrap_err(),
            "number",
        ),
        (
            ws_a.update(
                issue,
                ReauthorIssue {
                    creator_user_id: colleague.id,
                },
            )
            .await
            .unwrap_err(),
            "creator_user_id",
        ),
    ] {
        assert_eq!(violation(&error), &WorkspaceViolation::Immutable { column });
    }
    app.assert_database_has(
        "issues",
        json!({ "id": issue.id, "team_id": a.team.id, "number": issue.number, "creator_user_id": issue.creator_user_id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn lock_returns_the_fresh_row_of_the_workspace_only(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let id = a.issues[0].id;
    laravel::db::query!("UPDATE issues SET title = 'changed meanwhile' WHERE id = {id}")
        .statement()
        .await?;
    let events = laravel::event::fake();

    let locked = laravel::db::transaction(async |_| ws_a.lock(&a.issues[0]).await).await?;
    assert_eq!(locked.title, "changed meanwhile");
    events.assert_not_dispatched::<laravel::model::Updated<Issue>>();

    ws_a.trash(&a.issues[1]).await?;
    for row in [&b.issues[0], &a.issues[1]] {
        let error = ws_a.lock(row).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
    }

    Ok(())
}

#[derive(Fill)]
#[fills(IssueRelation)]
struct RelationCreator {
    created_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(IssueResource)]
struct ResourceCreator {
    created_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Media)]
struct MediaOwner {
    model_type: String,
    model_id: u64,
}

#[laravel::test]
async fn creators_and_media_owners_never_change(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let colleague = User::factory().create().await?;
    join(&a.workspace, &colleague, "member").await?;
    let relation = ws_a
        .create(
            IssueRelation::create()
                .source_issue_id(a.issues[0].id)
                .target_issue_id(a.issues[1].id)
                .kind("blocks")
                .created_by_user_id(a.user.id),
        )
        .await?;
    let resource = ws_a
        .create(
            IssueResource::create()
                .issue_id(a.issues[0].id)
                .kind("file")
                .name("a.pdf")
                .created_by_user_id(a.user.id),
        )
        .await?;
    let other = create!(IssueResource::factory() { issue_id: a.issues[1].id }).await?;
    let b_resource = create!(IssueResource::factory() { issue_id: b.issues[0].id }).await?;
    let media = create!(Media::factory() { model_id: resource.id }).await?;

    let error = ws_a
        .update(
            &relation,
            RelationCreator {
                created_by_user_id: Some(colleague.id),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::Immutable {
            column: "created_by_user_id"
        }
    );
    let error = ws_a
        .update(
            &resource,
            ResourceCreator {
                created_by_user_id: Some(colleague.id),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::Immutable {
            column: "created_by_user_id"
        }
    );

    let error = ws_a
        .update(
            &media,
            MediaOwner {
                model_type: ISSUE_RESOURCE_MEDIA.into(),
                model_id: other.id,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::Immutable { column: "model_id" });
    for (model_type, model_id) in [
        (ISSUE_RESOURCE_MEDIA.to_owned(), b_resource.id),
        (r"App\Models\Something".to_owned(), resource.id),
    ] {
        let error = ws_a
            .update(&media, MediaOwner { model_type, model_id })
            .await
            .unwrap_err();
        assert!(error.downcast_ref::<WorkspaceViolation>().is_some(), "{error}");
    }
    app.assert_database_has(
        "media",
        json!({ "id": media.id, "model_type": ISSUE_RESOURCE_MEDIA, "model_id": resource.id }),
    )
    .await;

    // A media row of another owner type cannot be created, even for one of A's resources.
    let error = ws_a
        .create(
            Media::create()
                .model_type(r"App\Models\Something")
                .model_id(resource.id)
                .collection_name("attachment")
                .name("x")
                .file_name("x.pdf")
                .disk("public")
                .size(1_u64)
                .manipulations(json!([]))
                .custom_properties(json!([]))
                .generated_conversions(json!([]))
                .responsive_images(json!([])),
        )
        .await
        .unwrap_err();
    assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);

    let url = app::modules::media::url(&media).expect("an issue's file has a URL");
    assert!(url.ends_with(&format!("/files/issue/{}", resource.id)), "{url}");

    Ok(())
}

/// `media` and `plans` have no foreign key: deleting an issue whose resources own media, or that
/// owns plans, would orphan them, so it is refused until the caller deletes them first.
#[laravel::test]
async fn force_delete_refuses_to_orphan_media_or_plans(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let resource = create!(IssueResource::factory() { issue_id: a.issues[0].id }).await?;
    let media = create!(Media::factory() { model_id: resource.id }).await?;
    let plan = create!(Plan::factory() { planable_type: ISSUE_PLANABLE, planable_id: a.issues[1].id }).await?;

    let error = ws_a.force_delete(&a.issues[0]).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::PolymorphicDependants { table: "media" }
    );
    let error = ws_a.force_delete(&a.issues[1]).await.unwrap_err();
    assert_eq!(
        violation(&error),
        &WorkspaceViolation::PolymorphicDependants { table: "plans" }
    );
    app.assert_database_has("issue_resources", json!({ "id": resource.id }))
        .await;

    ws_a.force_delete(&media).await?;
    ws_a.force_delete(&plan).await?;
    ws_a.force_delete(&a.issues[0]).await?;
    ws_a.force_delete(&a.issues[1]).await?;
    app.assert_database_missing("issue_resources", json!({ "id": resource.id }))
        .await;

    Ok(())
}

/// A relation with one end outside the workspace is invisible from either side.
#[laravel::test]
async fn a_relation_needs_both_ends_to_be_seen(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let ws_b = b.door().await?;
    create!(IssueRelation::factory() { source_issue_id: a.issues[0].id, target_issue_id: b.issues[0].id }).await?;

    let outgoing = ws_a
        .query::<IssueRelation>()
        .filter(IssueRelation::source_issue_id.eq(a.issues[0].id))
        .get()
        .await?;
    assert!(outgoing.is_empty());
    assert_eq!(ws_b.query::<IssueRelation>().count().await?, 0);

    Ok(())
}

#[derive(Fill)]
#[fills(IssueSubscription)]
struct SubscriptionUser {
    user_id: u64,
}

#[laravel::test]
async fn the_dead_models_refuse_every_generic_write(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let comment = create!(Comment::factory() { issue_id: a.issues[0].id, user_id: a.user.id }).await?;
    let subscription = create!(IssueSubscription::factory() { issue_id: a.issues[0].id, user_id: a.user.id }).await?;
    let attachment =
        create!(Attachment::factory() { issue_id: a.issues[0].id, uploaded_by_user_id: a.user.id }).await?;
    let reaction = create!(Reaction::factory() { comment_id: comment.id, user_id: a.user.id }).await?;

    let refusals = [
        ws_a.update(&subscription, SubscriptionUser { user_id: a.user.id })
            .await
            .map(|_| ())
            .unwrap_err(),
        ws_a.force_delete(&subscription).await.unwrap_err(),
        ws_a.force_delete(&attachment).await.unwrap_err(),
        ws_a.force_delete(&reaction).await.unwrap_err(),
        ws_a.create(
            Attachment::create()
                .issue_id(a.issues[0].id)
                .filename("x")
                .path("x")
                .size_bytes(1_u64)
                .mime_type("text/plain")
                .uploaded_by_user_id(a.user.id),
        )
        .await
        .map(|_| ())
        .unwrap_err(),
        ws_a.create(Reaction::create().comment_id(comment.id).user_id(a.user.id).emoji("+1"))
            .await
            .map(|_| ())
            .unwrap_err(),
    ];
    for error in refusals {
        assert!(
            matches!(violation(&error), WorkspaceViolation::NamedPathsOnly { .. }),
            "{error}"
        );
    }
    app.assert_database_has("reactions", json!({ "id": reaction.id })).await;

    Ok(())
}

// ---- Phase 2 door 2 ----
// A row owned through a soft-deleted parent (a comment of a trashed issue, a milestone of a trashed
// project, a plan of either) is out of reach, as in PHP, where such a row is only reached through
// its parent's `SoftDeletes` relation. `query_with_trashed` still sees it, and so does
// `force_delete`, which must clear a trashed parent's children before deleting it.
mod trashed_parents {
    use app::core::workspace::{CurrentWorkspace, WorkspaceOwned, WorkspaceViolation};
    use app::modules::issues::models::{
        Attachment, Comment, Issue, IssueActivity, IssueRelation, IssueResource, IssueSubscription, Reaction,
    };
    use app::modules::media::models::{ISSUE_RESOURCE_MEDIA, Media};
    use app::modules::plans::models::{ISSUE_PLANABLE, PROJECT_PLANABLE, Plan};
    use app::modules::projects::models::{Project, ProjectLabel, ProjectMilestone, ProjectTeam};
    use app::modules::teams::models::{IssueLabel, Label, Team};
    use laravel::model::{Fill, Model, create};
    use laravel::testing::prelude::*;

    use super::support::{WsFixture, two_workspaces};
    use super::{draft_issue, violation};

    /// `[query, query_with_trashed, lock]`: what A's door does with a row.
    const LIVE: [bool; 3] = [true, true, true];
    const UNDER_TRASHED: [bool; 3] = [false, true, false];
    const FOREIGN: [bool; 3] = [false, false, false];

    async fn reach<M>(ws: &CurrentWorkspace, row: &M) -> laravel::Result<[bool; 3]>
    where
        M: WorkspaceOwned + Model<Key = u64>,
    {
        let id = *M::META.key.get(row);
        let query = ws.query::<M>().filter(M::META.key.eq(id)).exists().await?;
        let with_trashed = ws.query_with_trashed::<M>().filter(M::META.key.eq(id)).exists().await?;
        let lock = match laravel::db::transaction(async |_| ws.lock(row).await).await {
            Ok(_) => true,
            Err(error) if is_outside(&error) => false,
            Err(error) => return Err(error),
        };
        Ok([query, with_trashed, lock])
    }

    /// Whether `ws.update` goes through (`false`: `OutsideWorkspace`).
    async fn updates<M: WorkspaceOwned>(ws: &CurrentWorkspace, row: &M, fill: impl Fill<M>) -> laravel::Result<bool> {
        match ws.update(row, fill).await {
            Ok(_) => Ok(true),
            Err(error) if is_outside(&error) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn is_outside(error: &laravel::Error) -> bool {
        error.downcast_ref::<WorkspaceViolation>() == Some(&WorkspaceViolation::OutsideWorkspace)
    }

    // Each fill writes the column's current value: the update changes nothing, but it still has to
    // reach the row.
    #[derive(Fill)]
    #[fills(IssueActivity)]
    struct ActivityKind {
        kind: String,
    }

    #[derive(Fill)]
    #[fills(Comment)]
    struct CommentBody {
        body: String,
    }

    #[derive(Fill)]
    #[fills(IssueRelation)]
    struct RelationKind {
        kind: String,
    }

    #[derive(Fill)]
    #[fills(IssueResource)]
    struct ResourceName {
        name: String,
    }

    #[derive(Fill)]
    #[fills(Media)]
    struct MediaName {
        name: String,
    }

    #[derive(Fill)]
    #[fills(IssueLabel)]
    struct IssueLabelLabel {
        label_id: u64,
    }

    #[derive(Fill)]
    #[fills(Plan)]
    struct PlanContent {
        content: String,
    }

    #[derive(Fill)]
    #[fills(Plan)]
    struct PlanOwner {
        planable_id: u64,
    }

    #[derive(Fill)]
    #[fills(ProjectMilestone)]
    struct MilestoneName {
        name: String,
    }

    #[derive(Fill)]
    #[fills(ProjectLabel)]
    struct ProjectLabelLabel {
        label_id: u64,
    }

    #[derive(Fill)]
    #[fills(ProjectTeam)]
    struct ProjectTeamTeam {
        team_id: u64,
    }

    /// One row of every model owned through an issue, hanging off `issue` (relations to and from
    /// `other`, an issue of the same workspace that stays live).
    struct IssueChildren {
        activity: IssueActivity,
        comment: Comment,
        reaction: Reaction,
        outgoing: IssueRelation,
        incoming: IssueRelation,
        resource: IssueResource,
        media: Media,
        subscription: IssueSubscription,
        attachment: Attachment,
        issue_label: IssueLabel,
        plan: Plan,
    }

    async fn issue_children(
        fixture: &WsFixture,
        issue: &Issue,
        other: &Issue,
        label: &Label,
    ) -> laravel::Result<IssueChildren> {
        let user_id = fixture.user.id;
        let comment = create!(Comment::factory() { issue_id: issue.id, user_id: user_id }).await?;
        let resource = create!(IssueResource::factory() { issue_id: issue.id }).await?;
        Ok(IssueChildren {
            activity: create!(IssueActivity::factory() { issue_id: issue.id, actor_user_id: user_id }).await?,
            reaction: create!(Reaction::factory() { comment_id: comment.id, user_id: user_id }).await?,
            outgoing: create!(IssueRelation::factory() { source_issue_id: issue.id, target_issue_id: other.id })
                .await?,
            incoming: create!(IssueRelation::factory() { source_issue_id: other.id, target_issue_id: issue.id })
                .await?,
            media: create!(Media::factory() { model_id: resource.id }).await?,
            subscription: create!(IssueSubscription::factory() { issue_id: issue.id, user_id: user_id }).await?,
            attachment: create!(Attachment::factory() { issue_id: issue.id, uploaded_by_user_id: user_id }).await?,
            issue_label: create!(IssueLabel::factory() { issue_id: issue.id, label_id: label.id }).await?,
            plan: create!(Plan::factory() { planable_type: ISSUE_PLANABLE, planable_id: issue.id }).await?,
            comment,
            resource,
        })
    }

    async fn assert_issue_children(
        ws: &CurrentWorkspace,
        children: &IssueChildren,
        expected: [bool; 3],
        whose: &str,
    ) -> laravel::Result<()> {
        let c = children;
        for (model, seen) in [
            ("IssueActivity", reach(ws, &c.activity).await?),
            ("Comment", reach(ws, &c.comment).await?),
            ("Reaction", reach(ws, &c.reaction).await?),
            ("IssueRelation (outgoing)", reach(ws, &c.outgoing).await?),
            ("IssueRelation (incoming)", reach(ws, &c.incoming).await?),
            ("IssueResource", reach(ws, &c.resource).await?),
            ("Media", reach(ws, &c.media).await?),
            ("IssueSubscription", reach(ws, &c.subscription).await?),
            ("Attachment", reach(ws, &c.attachment).await?),
            ("IssueLabel", reach(ws, &c.issue_label).await?),
            ("Plan", reach(ws, &c.plan).await?),
        ] {
            assert_eq!(seen, expected, "{model} of {whose}: [query, query_with_trashed, lock]");
        }
        // The three dead models refuse every generic write anyway (`NamedPathsOnly`).
        let updatable = expected[0];
        let activity = ActivityKind {
            kind: c.activity.kind.clone(),
        };
        let comment = CommentBody {
            body: c.comment.body.clone(),
        };
        let outgoing = RelationKind {
            kind: c.outgoing.kind.clone(),
        };
        let incoming = RelationKind {
            kind: c.incoming.kind.clone(),
        };
        let resource = ResourceName {
            name: c.resource.name.clone(),
        };
        let media = MediaName {
            name: c.media.name.clone(),
        };
        let issue_label = IssueLabelLabel {
            label_id: c.issue_label.label_id,
        };
        let plan = PlanContent {
            content: c.plan.content.clone(),
        };
        for (model, updated) in [
            ("IssueActivity", updates(ws, &c.activity, activity).await?),
            ("Comment", updates(ws, &c.comment, comment).await?),
            ("IssueRelation (outgoing)", updates(ws, &c.outgoing, outgoing).await?),
            ("IssueRelation (incoming)", updates(ws, &c.incoming, incoming).await?),
            ("IssueResource", updates(ws, &c.resource, resource).await?),
            ("Media", updates(ws, &c.media, media).await?),
            ("IssueLabel", updates(ws, &c.issue_label, issue_label).await?),
            ("Plan", updates(ws, &c.plan, plan).await?),
        ] {
            assert_eq!(updated, updatable, "update of the {model} of {whose}");
        }
        Ok(())
    }

    #[laravel::test]
    async fn children_of_a_trashed_issue_are_out_of_reach(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let a_label = create!(Label::factory() { team: &a.team }).await?;
        let b_label = create!(Label::factory() { team: &b.team }).await?;
        let (live, trashed, other) = (&a.issues[0], &a.issues[1], &a.issues[2]);
        let of_live = issue_children(&a, live, other, &a_label).await?;
        let of_trashed = issue_children(&a, trashed, other, &a_label).await?;
        let of_b = issue_children(&b, &b.issues[0], &b.issues[2], &b_label).await?;

        assert_issue_children(&ws_a, &of_trashed, LIVE, "an issue not trashed yet").await?;
        ws_a.trash(trashed).await?;

        assert_issue_children(&ws_a, &of_live, LIVE, "a live issue").await?;
        assert_issue_children(&ws_a, &of_trashed, UNDER_TRASHED, "a trashed issue").await?;
        assert_issue_children(&ws_a, &of_b, FOREIGN, "an issue of B").await?;
        b.door().await?.trash(&b.issues[0]).await?;
        assert_issue_children(&ws_a, &of_b, FOREIGN, "a trashed issue of B").await?;

        // Restoring the issue brings its children back.
        ws_a.restore(trashed).await?;
        assert_issue_children(&ws_a, &of_trashed, LIVE, "a restored issue").await?;
        Ok(())
    }

    /// One row of every model owned through a project, built through the owner's door.
    struct ProjectChildren {
        milestone: ProjectMilestone,
        project_label: ProjectLabel,
        project_team: ProjectTeam,
        plan: Plan,
    }

    async fn project_children(
        ws: &CurrentWorkspace,
        project: &Project,
        label: &Label,
        team: &Team,
    ) -> laravel::Result<ProjectChildren> {
        ws.pivot(ProjectLabel::project_id, project.id, ProjectLabel::label_id)
            .attach(&[label.id])
            .await?;
        ws.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[team.id])
            .await?;
        Ok(ProjectChildren {
            milestone: create!(ProjectMilestone::factory() { project: project }).await?,
            project_label: ws
                .query::<ProjectLabel>()
                .filter(ProjectLabel::project_id.eq(project.id))
                .first()
                .await?
                .expect("the label just attached"),
            project_team: ws
                .query::<ProjectTeam>()
                .filter(ProjectTeam::project_id.eq(project.id))
                .first()
                .await?
                .expect("the team just attached"),
            plan: create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: project.id }).await?,
        })
    }

    async fn assert_project_children(
        ws: &CurrentWorkspace,
        children: &ProjectChildren,
        expected: [bool; 3],
        whose: &str,
    ) -> laravel::Result<()> {
        let c = children;
        for (model, seen) in [
            ("ProjectMilestone", reach(ws, &c.milestone).await?),
            ("ProjectLabel", reach(ws, &c.project_label).await?),
            ("ProjectTeam", reach(ws, &c.project_team).await?),
            ("Plan", reach(ws, &c.plan).await?),
        ] {
            assert_eq!(seen, expected, "{model} of {whose}: [query, query_with_trashed, lock]");
        }
        let updatable = expected[0];
        let milestone = MilestoneName {
            name: c.milestone.name.clone(),
        };
        let project_label = ProjectLabelLabel {
            label_id: c.project_label.label_id,
        };
        let project_team = ProjectTeamTeam {
            team_id: c.project_team.team_id,
        };
        let plan = PlanContent {
            content: c.plan.content.clone(),
        };
        for (model, updated) in [
            ("ProjectMilestone", updates(ws, &c.milestone, milestone).await?),
            ("ProjectLabel", updates(ws, &c.project_label, project_label).await?),
            ("ProjectTeam", updates(ws, &c.project_team, project_team).await?),
            ("Plan", updates(ws, &c.plan, plan).await?),
        ] {
            assert_eq!(updated, updatable, "update of the {model} of {whose}");
        }
        Ok(())
    }

    #[laravel::test]
    async fn children_of_a_trashed_project_are_out_of_reach(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        let a_label = create!(Label::factory() { team: &a.team }).await?;
        let b_label = create!(Label::factory() { team: &b.team }).await?;
        let live = create!(Project::factory() { workspace: &a.workspace }).await?;
        let trashed = create!(Project::factory() { workspace: &a.workspace }).await?;
        let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
        let of_live = project_children(&ws_a, &live, &a_label, &a.team).await?;
        let of_trashed = project_children(&ws_a, &trashed, &a_label, &a.team).await?;
        let of_b = project_children(&ws_b, &b_project, &b_label, &b.team).await?;
        // A milestone trashed on its own before its project is.
        let early = create!(ProjectMilestone::factory() { project: &trashed }).await?;
        ws_a.trash(&early).await?;
        ws_a.trash(&trashed).await?;

        assert_project_children(&ws_a, &of_live, LIVE, "a live project").await?;
        assert_project_children(&ws_a, &of_trashed, UNDER_TRASHED, "a trashed project").await?;
        assert_project_children(&ws_a, &of_b, FOREIGN, "a project of B").await?;

        // A milestone of a trashed project can be neither trashed nor restored.
        let error = ws_a.trash(&of_trashed.milestone).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        let error = ws_a.restore(&early).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        let error = ws_a.trash(&of_b.milestone).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        let still_trashed = ws_a.query_with_trashed::<ProjectMilestone>().find(early.id).await?;
        assert!(
            still_trashed.is_some_and(|row| row.deleted_at.is_some()),
            "the early milestone is still trashed"
        );

        // Restoring the project first, then the milestone, works.
        ws_a.restore(&trashed).await?;
        assert_project_children(&ws_a, &of_trashed, LIVE, "a restored project").await?;
        assert!(ws_a.restore(&early).await?.deleted_at.is_none());
        ws_a.trash(&of_live.milestone).await?;
        Ok(())
    }

    /// A plan follows its planable whatever its type; a type the door does not list is never seen.
    #[laravel::test]
    async fn plans_follow_their_planable_of_either_type(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let live_project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let trashed_project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let (live_issue, trashed_issue) = (&a.issues[0], &a.issues[1]);
        let unknown = r"App\Modules\Cycles\Models\Cycle";
        let cases = [
            (plan(ISSUE_PLANABLE, live_issue.id).await?, LIVE, "an issue plan"),
            (
                plan(ISSUE_PLANABLE, trashed_issue.id).await?,
                UNDER_TRASHED,
                "a trashed issue's plan",
            ),
            (plan(PROJECT_PLANABLE, live_project.id).await?, LIVE, "a project plan"),
            (
                plan(PROJECT_PLANABLE, trashed_project.id).await?,
                UNDER_TRASHED,
                "a trashed project's plan",
            ),
            (plan(unknown, live_issue.id).await?, FOREIGN, "an unknown type, live id"),
            (
                plan(unknown, trashed_issue.id).await?,
                FOREIGN,
                "an unknown type, trashed id",
            ),
        ];
        ws_a.trash(trashed_issue).await?;
        ws_a.trash(&trashed_project).await?;

        for (plan, expected, what) in &cases {
            assert_eq!(
                reach(&ws_a, plan).await?,
                *expected,
                "{what}: [query, query_with_trashed, lock]"
            );
        }

        // A live plan cannot be moved under a trashed issue, nor a new one attached to it.
        let live_plan = &cases[0].0;
        let error = ws_a
            .update(
                live_plan,
                PlanOwner {
                    planable_id: trashed_issue.id,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        app.assert_database_has(
            "plans",
            serde_json::json!({ "id": live_plan.id, "planable_id": live_issue.id }),
        )
        .await;
        let error = ws_a
            .create(
                Plan::create()
                    .planable_type(ISSUE_PLANABLE)
                    .planable_id(trashed_issue.id)
                    .content("under a trashed issue"),
            )
            .await
            .unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        app.assert_database_missing("plans", serde_json::json!({ "content": "under a trashed issue" }))
            .await;
        Ok(())
    }

    async fn plan(planable_type: &str, planable_id: u64) -> laravel::Result<Plan> {
        create!(Plan::factory() {
            planable_type: planable_type,
            planable_id: planable_id,
        })
        .await
    }

    /// Writes that would hang a new row under a trashed parent are refused; deleting a trashed
    /// parent's children for good, and then the parent, still works.
    #[laravel::test]
    async fn writes_cannot_reach_through_a_trashed_parent(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let (live, trashed) = (&a.issues[0], &a.issues[1]);
        let comment = create!(Comment::factory() { issue_id: trashed.id, user_id: a.user.id }).await?;
        let resource = create!(IssueResource::factory() { issue_id: trashed.id }).await?;
        let plan = create!(Plan::factory() { planable_type: ISSUE_PLANABLE, planable_id: trashed.id }).await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let milestone = create!(ProjectMilestone::factory() { project: &project }).await?;
        ws_a.trash(trashed).await?;
        ws_a.trash(&project).await?;

        // A reply on a live issue to a comment of the trashed one.
        let error = ws_a
            .create(
                Comment::create()
                    .issue_id(live.id)
                    .user_id(a.user.id)
                    .parent_comment_id(comment.id)
                    .body("reply"),
            )
            .await
            .unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::ForeignParent {
                column: "parent_comment_id",
                model: "Comment"
            }
        );
        // A file for a resource of the trashed issue.
        let error = ws_a
            .create(
                Media::create()
                    .model_type(ISSUE_RESOURCE_MEDIA)
                    .model_id(resource.id)
                    .collection_name("attachment")
                    .name("x")
                    .file_name("x.pdf")
                    .disk("public")
                    .size(1_u64)
                    .manipulations(serde_json::json!([]))
                    .custom_properties(serde_json::json!([]))
                    .generated_conversions(serde_json::json!([]))
                    .responsive_images(serde_json::json!([])),
            )
            .await
            .unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        // An issue in a milestone of the trashed project.
        let error = ws_a
            .create(draft_issue(&a, 700).project_milestone_id(milestone.id))
            .await
            .unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::ForeignParent {
                column: "project_milestone_id",
                model: "ProjectMilestone"
            }
        );
        app.assert_database_missing("comments", serde_json::json!({ "body": "reply" }))
            .await;
        app.assert_database_missing("media", serde_json::json!({ "model_id": resource.id }))
            .await;
        app.assert_database_missing("issues", serde_json::json!({ "number": 700 }))
            .await;

        // Clearing the trashed issue's plan, then deleting the issue for good, cascading into its
        // comment and resource, still works.
        ws_a.force_delete(&plan).await?;
        ws_a.force_delete(trashed).await?;
        app.assert_database_missing("comments", serde_json::json!({ "id": comment.id }))
            .await;
        app.assert_database_missing("issue_resources", serde_json::json!({ "id": resource.id }))
            .await;
        ws_a.force_delete(&milestone).await?;
        Ok(())
    }

    /// Door-2 review M1: the with-trashed path of `force_delete` widens every level, not only the
    /// first. A media row two levels under a trashed issue (issue, resource, media) is deleted, then
    /// the trashed issue itself, whose reply has a reaction (issue, comment, reaction) and which a
    /// live issue points at; and a trashed project with a milestone. Were the widening one level
    /// deep, each would be refused as `OutsideWorkspace`.
    #[laravel::test]
    async fn force_delete_widens_every_level_under_a_trashed_parent(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let (trashed, live) = (&a.issues[0], &a.issues[1]);
        let comment = create!(Comment::factory() { issue_id: trashed.id, user_id: a.user.id }).await?;
        let reply = create!(Comment::factory() {
            issue_id: trashed.id,
            user_id: a.user.id,
            parent_comment_id: comment.id,
        })
        .await?;
        let reaction = create!(Reaction::factory() { comment_id: reply.id, user_id: a.user.id }).await?;
        let incoming =
            create!(IssueRelation::factory() { source_issue_id: live.id, target_issue_id: trashed.id }).await?;
        let resource = create!(IssueResource::factory() { issue_id: trashed.id }).await?;
        let media = create!(Media::factory() { model_id: resource.id }).await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let milestone = create!(ProjectMilestone::factory() { project: &project }).await?;
        ws_a.trash(trashed).await?;
        ws_a.trash(&project).await?;

        ws_a.force_delete(&media).await?;
        ws_a.force_delete(trashed).await?;
        for (table, id) in [
            ("media", media.id),
            ("issue_resources", resource.id),
            ("comments", reply.id),
            ("reactions", reaction.id),
            ("issue_relations", incoming.id),
            ("issues", trashed.id),
        ] {
            app.assert_database_missing(table, json!({ "id": id })).await;
        }
        app.assert_database_has("issues", json!({ "id": live.id })).await;

        ws_a.force_delete(&project).await?;
        app.assert_database_missing("project_milestones", json!({ "id": milestone.id }))
            .await;
        app.assert_database_missing("projects", json!({ "id": project.id }))
            .await;
        Ok(())
    }
}

// ---- Phase 3 task 0 ----
// Projects, cycles, initiatives and views: their models, `PROJECT_RESOURCE_MEDIA` and
// `CYCLE_RESOURCE_MEDIA`, the new `IMMUTABLE` columns, `force_delete` through them, and the bulk
// soft delete `trash_all`/`restore_all` (decision D25).
mod phase_3_door {
    use app::core::workspace::{CurrentWorkspace, WorkspaceOwned, WorkspaceViolation};
    use app::models::User;
    use app::modules::cycles::models::{Cycle, CycleResource};
    use app::modules::favourites::models::UserFavourite;
    use app::modules::initiatives::models::{Initiative, InitiativeMember, InitiativeProject};
    use app::modules::issues::models::Issue;
    use app::modules::media::models::{CYCLE_RESOURCE_MEDIA, Media, PROJECT_RESOURCE_MEDIA};
    use app::modules::plans::models::{PROJECT_PLANABLE, Plan};
    use app::modules::projects::models::{
        Project, ProjectActivity, ProjectLabel, ProjectMember, ProjectMilestone, ProjectResource, ProjectTeam,
    };
    use app::modules::teams::models::{Label, Team};
    use app::modules::views::models::IssueView;
    use laravel::db;
    use laravel::model::{Fill, IntoCreate, Model, create};
    use laravel::testing::prelude::*;
    use laravel::time::{Timestamp, ToSpan};
    use laravel::validation::Sometimes;

    use super::support::{WsFixture, join, two_workspaces};
    use super::violation;

    /// A project, a cycle and an initiative in `fixture`'s workspace.
    struct Parents {
        project: Project,
        cycle: Cycle,
        initiative: Initiative,
    }

    async fn parents(fixture: &WsFixture) -> laravel::Result<Parents> {
        Ok(Parents {
            project: create!(Project::factory() { workspace: &fixture.workspace }).await?,
            cycle: create!(Cycle::factory() { team: &fixture.team }).await?,
            initiative: create!(Initiative::factory() { workspace_id: fixture.workspace.id }).await?,
        })
    }

    /// One row of each new model under `fixture`'s parents, as `(table, id)`.
    async fn children(fixture: &WsFixture, parents: &Parents) -> laravel::Result<Vec<(&'static str, u64)>> {
        let user = fixture.user.id;
        let (project, cycle, initiative) = (parents.project.id, parents.cycle.id, parents.initiative.id);
        let member = create!(ProjectMember::factory() { project_id: project, user_id: user }).await?;
        let activity = create!(ProjectActivity::factory() { project_id: project }).await?;
        let resource = create!(ProjectResource::factory() { project_id: project }).await?;
        let cycle_resource = create!(CycleResource::factory() { cycle_id: cycle }).await?;
        let initiative_member =
            create!(InitiativeMember::factory() { initiative_id: initiative, user_id: user }).await?;
        let link = create!(InitiativeProject::factory() { initiative_id: initiative, project_id: project }).await?;
        let view = create!(IssueView::factory() { workspace_id: fixture.workspace.id, owner_user_id: user }).await?;
        Ok(vec![
            ("project_members", member.id),
            ("project_activities", activity.id),
            ("project_resources", resource.id),
            ("cycle_resources", cycle_resource.id),
            ("initiatives", initiative),
            ("initiative_members", initiative_member.id),
            ("initiative_projects", link.id),
            ("issue_views", view.id),
        ])
    }

    /// The ids of `M` the door shows.
    async fn visible<M: WorkspaceOwned + Model<Key = u64>>(door: &CurrentWorkspace) -> laravel::Result<Vec<u64>> {
        let rows = door.query::<M>().get().await?;
        let mut ids = rows.iter().map(|row| *M::META.key.get(row)).collect::<Vec<_>>();
        ids.sort_unstable();
        Ok(ids)
    }

    #[laravel::test]
    async fn rows_under_parents_of_another_workspace_are_invisible(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = children(&a, &parents(&a).await?).await?;
        children(&b, &parents(&b).await?).await?;

        let seen = [
            ("project_members", visible::<ProjectMember>(&ws_a).await?),
            ("project_activities", visible::<ProjectActivity>(&ws_a).await?),
            ("project_resources", visible::<ProjectResource>(&ws_a).await?),
            ("cycle_resources", visible::<CycleResource>(&ws_a).await?),
            ("initiatives", visible::<Initiative>(&ws_a).await?),
            ("initiative_members", visible::<InitiativeMember>(&ws_a).await?),
            ("initiative_projects", visible::<InitiativeProject>(&ws_a).await?),
            ("issue_views", visible::<IssueView>(&ws_a).await?),
        ];
        for ((table, ids), (mine_table, mine_id)) in seen.iter().zip(&mine) {
            assert_eq!(table, mine_table);
            assert_eq!(ids, &[*mine_id], "{table}: only A's row");
        }

        Ok(())
    }

    /// What `ws.create(draft)` refused with.
    async fn refused<M: WorkspaceOwned>(door: &CurrentWorkspace, draft: impl IntoCreate<M>) -> laravel::Error {
        door.create(draft).await.err().expect("the door refuses the row")
    }

    #[laravel::test]
    async fn new_rows_need_parents_of_the_workspace_and_members(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let outsider = User::factory().create().await?;
        let (mine, theirs) = (parents(&a).await?, parents(&b).await?);
        let foreign = |column, model| WorkspaceViolation::ForeignParent { column, model };
        let stranger = |column| WorkspaceViolation::NotAMember { column };

        let cases: Vec<(laravel::Error, WorkspaceViolation)> = vec![
            (
                refused(
                    &ws_a,
                    ProjectMember::create().project_id(theirs.project.id).user_id(a.user.id),
                )
                .await,
                foreign("project_id", "Project"),
            ),
            (
                refused(
                    &ws_a,
                    ProjectMember::create().project_id(mine.project.id).user_id(outsider.id),
                )
                .await,
                stranger("user_id"),
            ),
            (
                refused(
                    &ws_a,
                    ProjectActivity::create()
                        .project_id(theirs.project.id)
                        .kind("created")
                        .occurred_at(laravel::now()),
                )
                .await,
                foreign("project_id", "Project"),
            ),
            (
                refused(
                    &ws_a,
                    ProjectActivity::create()
                        .project_id(mine.project.id)
                        .actor_user_id(outsider.id)
                        .kind("created")
                        .occurred_at(laravel::now()),
                )
                .await,
                stranger("actor_user_id"),
            ),
            (
                refused(
                    &ws_a,
                    ProjectResource::create()
                        .project_id(theirs.project.id)
                        .kind("link")
                        .name("x"),
                )
                .await,
                foreign("project_id", "Project"),
            ),
            (
                refused(
                    &ws_a,
                    ProjectResource::create()
                        .project_id(mine.project.id)
                        .kind("link")
                        .name("x")
                        .created_by_user_id(outsider.id),
                )
                .await,
                stranger("created_by_user_id"),
            ),
            (
                refused(
                    &ws_a,
                    CycleResource::create().cycle_id(theirs.cycle.id).kind("link").name("x"),
                )
                .await,
                foreign("cycle_id", "Cycle"),
            ),
            (
                refused(
                    &ws_a,
                    CycleResource::create()
                        .cycle_id(mine.cycle.id)
                        .kind("link")
                        .name("x")
                        .created_by_user_id(outsider.id),
                )
                .await,
                stranger("created_by_user_id"),
            ),
            (
                refused(
                    &ws_a,
                    Initiative::create()
                        .name("Child")
                        .slug("child")
                        .parent_initiative_id(theirs.initiative.id),
                )
                .await,
                foreign("parent_initiative_id", "Initiative"),
            ),
            (
                refused(
                    &ws_a,
                    Initiative::create()
                        .name("Owned")
                        .slug("owned")
                        .owner_user_id(outsider.id),
                )
                .await,
                stranger("owner_user_id"),
            ),
            (
                refused(
                    &ws_a,
                    InitiativeProject::create()
                        .initiative_id(theirs.initiative.id)
                        .project_id(mine.project.id),
                )
                .await,
                foreign("initiative_id", "Initiative"),
            ),
            (
                refused(
                    &ws_a,
                    InitiativeProject::create()
                        .initiative_id(mine.initiative.id)
                        .project_id(theirs.project.id),
                )
                .await,
                foreign("project_id", "Project"),
            ),
            (
                refused(
                    &ws_a,
                    IssueView::create()
                        .name("Mine")
                        .owner_user_id(a.user.id)
                        .team_id(b.team.id)
                        .filters(json!({})),
                )
                .await,
                foreign("team_id", "Team"),
            ),
            (
                refused(
                    &ws_a,
                    IssueView::create()
                        .name("Theirs")
                        .owner_user_id(outsider.id)
                        .filters(json!({})),
                )
                .await,
                stranger("owner_user_id"),
            ),
            // No PHP writer (D44): the generic door writes none, whatever the parent.
            (
                refused(
                    &ws_a,
                    InitiativeMember::create()
                        .initiative_id(mine.initiative.id)
                        .user_id(a.user.id),
                )
                .await,
                WorkspaceViolation::NamedPathsOnly {
                    model: "InitiativeMember",
                },
            ),
        ];
        for (error, expected) in &cases {
            assert_eq!(violation(error), expected);
        }
        for table in [
            "project_members",
            "project_activities",
            "project_resources",
            "cycle_resources",
            "initiative_members",
            "initiative_projects",
            "issue_views",
        ] {
            app.assert_database_count(table, 0).await;
        }
        app.assert_database_count("initiatives", 2).await;

        // Rows of the workspace are taken.
        ws_a.create(ProjectMember::create().project_id(mine.project.id).user_id(a.user.id))
            .await?;
        ws_a.create(
            InitiativeProject::create()
                .initiative_id(mine.initiative.id)
                .project_id(mine.project.id),
        )
        .await?;
        let view = ws_a
            .create(
                IssueView::create()
                    .name("Team")
                    .owner_user_id(a.user.id)
                    .team_id(a.team.id)
                    .filters(json!({})),
            )
            .await?;
        assert_eq!(view.workspace_id, a.workspace.id);
        let attach = ws_a
            .pivot(
                InitiativeMember::initiative_id,
                mine.initiative.id,
                InitiativeMember::user_id,
            )
            .attach(&[a.user.id])
            .await
            .unwrap_err();
        assert_eq!(
            violation(&attach),
            &WorkspaceViolation::NamedPathsOnly {
                model: "InitiativeMember"
            }
        );

        Ok(())
    }

    /// `update` refuses `column` and rolls back: the row keeps its stored value.
    pub(super) async fn assert_frozen<M: WorkspaceOwned + Model<Key = u64>>(
        door: &CurrentWorkspace,
        row: &M,
        changes: impl Fill<M>,
        column: &'static str,
    ) -> laravel::Result<()> {
        let error = door.update(row, changes).await.err().expect("the update is refused");
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::Immutable { column },
            "{}",
            M::META.name
        );
        let stored = door
            .query_with_trashed::<M>()
            .filter(M::META.key.eq(*M::META.key.get(row)))
            .first_or_fail()
            .await?;
        let field = M::META.columns.iter().find(|field| field.name == column).unwrap();
        assert_eq!(
            (field.value)(&stored),
            (field.value)(row),
            "{}.{column} rolled back",
            M::META.name
        );
        Ok(())
    }

    #[derive(Default, Fill)]
    #[fills(Project)]
    struct ProjectIdentity {
        slug: Sometimes<String>,
        creator_user_id: Sometimes<Option<u64>>,
    }

    #[derive(Default, Fill)]
    #[fills(ProjectMilestone)]
    struct MilestoneProject {
        project_id: Sometimes<u64>,
    }

    #[derive(Default, Fill)]
    #[fills(Cycle)]
    struct CycleIdentity {
        team_id: Sometimes<u64>,
        number: Sometimes<u32>,
    }

    #[derive(Default, Fill)]
    #[fills(UserFavourite)]
    struct FavouriteIdentity {
        user_id: Sometimes<u64>,
        kind: Sometimes<String>,
        target_type: Sometimes<Option<String>>,
        target_id: Sometimes<Option<u64>>,
        href: Sometimes<String>,
        sort_order: Sometimes<u32>,
    }

    #[derive(Default, Fill)]
    #[fills(ProjectMember)]
    struct ProjectMemberPair {
        project_id: Sometimes<u64>,
        user_id: Sometimes<u64>,
    }

    #[derive(Default, Fill)]
    #[fills(ProjectActivity)]
    struct ProjectActivityOrigin {
        project_id: Sometimes<u64>,
        actor_user_id: Sometimes<Option<u64>>,
    }

    #[derive(Default, Fill)]
    #[fills(ProjectResource)]
    struct ProjectResourceOrigin {
        project_id: Sometimes<u64>,
        created_by_user_id: Sometimes<Option<u64>>,
    }

    #[derive(Default, Fill)]
    #[fills(CycleResource)]
    struct CycleResourceOrigin {
        cycle_id: Sometimes<u64>,
        created_by_user_id: Sometimes<Option<u64>>,
    }

    #[derive(Default, Fill)]
    #[fills(Initiative)]
    struct InitiativeSlug {
        slug: Sometimes<String>,
    }

    #[derive(Default, Fill)]
    #[fills(InitiativeProject)]
    struct InitiativeProjectLink {
        initiative_id: Sometimes<u64>,
        project_id: Sometimes<u64>,
        sort_order: Sometimes<u32>,
    }

    #[derive(Default, Fill)]
    #[fills(IssueView)]
    struct ViewOwner {
        owner_user_id: Sometimes<u64>,
    }

    /// Every `IMMUTABLE` column of the Phase 3 models, and of the four existing ones that gained
    /// one (PHP never changes them), is refused by `update` and rolled back; what PHP does change
    /// stays editable.
    #[laravel::test]
    async fn the_columns_php_never_changes_are_frozen(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let colleague = User::factory().create().await?;
        join(&a.workspace, &colleague, "member").await?;
        let (mine, other) = (parents(&a).await?, parents(&a).await?);
        let other_team = create!(Team::factory() { workspace: &a.workspace, key: "OTH" }).await?;
        let (user, project) = (a.user.id, mine.project.id);
        let (cycle, initiative) = (mine.cycle.id, mine.initiative.id);
        let milestone = create!(ProjectMilestone::factory() { project: &mine.project }).await?;
        let favourite = create!(UserFavourite::factory() { workspace_id: a.workspace.id, user_id: user }).await?;
        let member = create!(ProjectMember::factory() { project_id: project, user_id: user }).await?;
        let activity = create!(ProjectActivity::factory() { project_id: project, actor_user_id: user }).await?;
        let resource = create!(ProjectResource::factory() { project_id: project, created_by_user_id: user }).await?;
        let cycle_resource = create!(CycleResource::factory() { cycle_id: cycle, created_by_user_id: user }).await?;
        let link = create!(InitiativeProject::factory() { initiative_id: initiative, project_id: project }).await?;
        let view = create!(IssueView::factory() { workspace_id: a.workspace.id, owner_user_id: user }).await?;
        let moved = || Sometimes::Present("moved".to_owned());
        let to_colleague = || Sometimes::Present(Some(colleague.id));

        let project_row = &mine.project;
        let slug = ProjectIdentity {
            slug: moved(),
            ..Default::default()
        };
        assert_frozen(&ws_a, project_row, slug, "slug").await?;
        let creator = ProjectIdentity {
            creator_user_id: to_colleague(),
            ..Default::default()
        };
        assert_frozen(&ws_a, project_row, creator, "creator_user_id").await?;
        let to_other = MilestoneProject {
            project_id: Sometimes::Present(other.project.id),
        };
        assert_frozen(&ws_a, &milestone, to_other, "project_id").await?;
        let to_team = CycleIdentity {
            team_id: Sometimes::Present(other_team.id),
            ..Default::default()
        };
        assert_frozen(&ws_a, &mine.cycle, to_team, "team_id").await?;
        let renumber = CycleIdentity {
            number: Sometimes::Present(0),
            ..Default::default()
        };
        assert_frozen(&ws_a, &mine.cycle, renumber, "number").await?;
        for (changes, column) in [
            (
                FavouriteIdentity {
                    user_id: Sometimes::Present(colleague.id),
                    ..Default::default()
                },
                "user_id",
            ),
            (
                FavouriteIdentity {
                    kind: Sometimes::Present("project".into()),
                    ..Default::default()
                },
                "kind",
            ),
            (
                FavouriteIdentity {
                    target_type: Sometimes::Present(Some("project".into())),
                    ..Default::default()
                },
                "target_type",
            ),
            (
                FavouriteIdentity {
                    target_id: Sometimes::Present(Some(project)),
                    ..Default::default()
                },
                "target_id",
            ),
            (
                FavouriteIdentity {
                    href: Sometimes::Present("/elsewhere".into()),
                    ..Default::default()
                },
                "href",
            ),
        ] {
            assert_frozen(&ws_a, &favourite, changes, column).await?;
        }
        let pair = ProjectMemberPair {
            project_id: Sometimes::Present(other.project.id),
            ..Default::default()
        };
        assert_frozen(&ws_a, &member, pair, "project_id").await?;
        let pair = ProjectMemberPair {
            user_id: Sometimes::Present(colleague.id),
            ..Default::default()
        };
        assert_frozen(&ws_a, &member, pair, "user_id").await?;
        let origin = ProjectActivityOrigin {
            project_id: Sometimes::Present(other.project.id),
            ..Default::default()
        };
        assert_frozen(&ws_a, &activity, origin, "project_id").await?;
        let origin = ProjectActivityOrigin {
            actor_user_id: to_colleague(),
            ..Default::default()
        };
        assert_frozen(&ws_a, &activity, origin, "actor_user_id").await?;
        let origin = ProjectResourceOrigin {
            project_id: Sometimes::Present(other.project.id),
            ..Default::default()
        };
        assert_frozen(&ws_a, &resource, origin, "project_id").await?;
        let origin = ProjectResourceOrigin {
            created_by_user_id: to_colleague(),
            ..Default::default()
        };
        assert_frozen(&ws_a, &resource, origin, "created_by_user_id").await?;
        let origin = CycleResourceOrigin {
            cycle_id: Sometimes::Present(other.cycle.id),
            ..Default::default()
        };
        assert_frozen(&ws_a, &cycle_resource, origin, "cycle_id").await?;
        let origin = CycleResourceOrigin {
            created_by_user_id: to_colleague(),
            ..Default::default()
        };
        assert_frozen(&ws_a, &cycle_resource, origin, "created_by_user_id").await?;
        assert_frozen(&ws_a, &mine.initiative, InitiativeSlug { slug: moved() }, "slug").await?;
        let relink = InitiativeProjectLink {
            initiative_id: Sometimes::Present(other.initiative.id),
            ..Default::default()
        };
        assert_frozen(&ws_a, &link, relink, "initiative_id").await?;
        let relink = InitiativeProjectLink {
            project_id: Sometimes::Present(other.project.id),
            ..Default::default()
        };
        assert_frozen(&ws_a, &link, relink, "project_id").await?;
        let hand_over = ViewOwner {
            owner_user_id: Sometimes::Present(colleague.id),
        };
        assert_frozen(&ws_a, &view, hand_over, "owner_user_id").await?;

        // What PHP does change: a favourite's and an initiative link's `sort_order` (D42).
        let reorder = FavouriteIdentity {
            sort_order: Sometimes::Present(7),
            ..Default::default()
        };
        assert_eq!(ws_a.update(&favourite, reorder).await?.sort_order, 7);
        let reorder = InitiativeProjectLink {
            sort_order: Sometimes::Present(3),
            ..Default::default()
        };
        assert_eq!(ws_a.update(&link, reorder).await?.sort_order, 3);

        Ok(())
    }

    /// A media row of a resource the door cannot see is invisible and cannot be created, for project
    /// and cycle resources as for issue resources; a type no PHP model has matches nothing.
    #[laravel::test]
    async fn project_and_cycle_resource_media_stay_in_the_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let (mine, theirs) = (parents(&a).await?, parents(&b).await?);
        let my_project_resource =
            create!(ProjectResource::factory() { project_id: mine.project.id, kind: "file" }).await?;
        let my_cycle_resource = create!(CycleResource::factory() { cycle_id: mine.cycle.id, kind: "file" }).await?;
        let their_project_resource =
            create!(ProjectResource::factory() { project_id: theirs.project.id, kind: "file" }).await?;
        let their_cycle_resource =
            create!(CycleResource::factory() { cycle_id: theirs.cycle.id, kind: "file" }).await?;
        let my_files = [
            create!(Media::factory() { model_type: PROJECT_RESOURCE_MEDIA, model_id: my_project_resource.id })
                .await?
                .id,
            create!(Media::factory() { model_type: CYCLE_RESOURCE_MEDIA, model_id: my_cycle_resource.id })
                .await?
                .id,
        ];
        create!(Media::factory() { model_type: PROJECT_RESOURCE_MEDIA, model_id: their_project_resource.id }).await?;
        create!(Media::factory() { model_type: CYCLE_RESOURCE_MEDIA, model_id: their_cycle_resource.id }).await?;
        // A's resource ids under a type no PHP model has, and a resource id that names nothing.
        create!(Media::factory() { model_type: r"App\Modules\Cycles\Models\Cycle", model_id: my_cycle_resource.id })
            .await?;
        create!(Media::factory() { model_type: PROJECT_RESOURCE_MEDIA, model_id: 999_999_u64 }).await?;

        assert_eq!(visible::<Media>(&ws_a).await?, my_files);

        // A handler attaching a file reads the resource through the door first: B's is not there.
        assert!(
            ws_a.query::<ProjectResource>()
                .find(their_project_resource.id)
                .await?
                .is_none()
        );
        assert!(
            ws_a.query::<CycleResource>()
                .find(their_cycle_resource.id)
                .await?
                .is_none()
        );
        for (model_type, model_id) in [
            (PROJECT_RESOURCE_MEDIA, their_project_resource.id),
            (CYCLE_RESOURCE_MEDIA, their_cycle_resource.id),
            (r"App\Modules\Projects\Models\Project", mine.project.id),
        ] {
            let error = ws_a
                .create(
                    Media::create()
                        .model_type(model_type)
                        .model_id(model_id)
                        .collection_name("attachment")
                        .name("x")
                        .file_name("x.pdf")
                        .disk("public")
                        .size(1_u64)
                        .manipulations(json!([]))
                        .custom_properties(json!([]))
                        .generated_conversions(json!([]))
                        .responsive_images(json!([])),
                )
                .await
                .unwrap_err();
            assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace, "{model_type}");
        }

        // A resource that still owns a file is not deleted from under it.
        for error in [
            ws_a.force_delete(&my_project_resource).await.unwrap_err(),
            ws_a.force_delete(&my_cycle_resource).await.unwrap_err(),
        ] {
            assert_eq!(
                violation(&error),
                &WorkspaceViolation::PolymorphicDependants { table: "media" }
            );
        }

        Ok(())
    }

    #[derive(Fill)]
    #[fills(Issue)]
    struct InProject {
        project_id: Option<u64>,
    }

    /// Deleting a project (PHP's `forceDelete`) walks into every table that points at it: no
    /// `Unjudged` any more. Plans and resource files refuse it until deleted, a row of B reached by
    /// the cascade refuses it, and then milestones, members, teams, labels, resources, activity and
    /// initiative links of the workspace go with it, and its issues, trashed ones included, lose
    /// their `project_id`.
    #[laravel::test]
    async fn force_delete_of_a_project_judges_every_child(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = parents(&a).await?;
        let theirs = parents(&b).await?;
        let project = &mine.project;
        let label = create!(Label::factory() { team: &a.team }).await?;
        let milestone = create!(ProjectMilestone::factory() { project: project }).await?;
        ws_a.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[a.team.id])
            .await?;
        ws_a.pivot(ProjectLabel::project_id, project.id, ProjectLabel::label_id)
            .attach(&[label.id])
            .await?;
        let rows = children(&a, &mine).await?;
        let resource = rows.iter().find(|(table, _)| *table == "project_resources").unwrap().1;
        let file = create!(Media::factory() { model_type: PROJECT_RESOURCE_MEDIA, model_id: resource }).await?;
        let plan = create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: project.id }).await?;
        for issue in &a.issues[..2] {
            ws_a.update(
                issue,
                InProject {
                    project_id: Some(project.id),
                },
            )
            .await?;
        }
        ws_a.trash(&a.issues[1]).await?;
        ws_a.trash(&milestone).await?;
        ws_a.trash(project).await?;

        let error = ws_a.force_delete(project).await.unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::PolymorphicDependants { table: "plans" }
        );
        ws_a.force_delete(&plan).await?;
        let error = ws_a.force_delete(project).await.unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::PolymorphicDependants { table: "media" }
        );
        ws_a.force_delete(&file).await?;

        // B's initiative linked to A's project (a corrupt row) would lose its link.
        let corrupt = create!(InitiativeProject::factory() {
            initiative_id: theirs.initiative.id,
            project_id: project.id,
        })
        .await?;
        let error = ws_a.force_delete(project).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        app.assert_database_has("initiative_projects", json!({ "id": corrupt.id }))
            .await;
        app.assert_database_has("projects", json!({ "id": project.id })).await;
        let corrupt_id = corrupt.id;
        db::query!("DELETE FROM initiative_projects WHERE id = {corrupt_id}")
            .statement()
            .await?;

        ws_a.force_delete(project).await?;
        app.assert_database_missing("projects", json!({ "id": project.id }))
            .await;
        let cascaded = [
            "project_members",
            "project_activities",
            "project_resources",
            "initiative_projects",
        ];
        for (table, id) in rows.iter().filter(|(table, _)| cascaded.contains(table)) {
            app.assert_database_missing(table, json!({ "id": id })).await;
        }
        app.assert_database_missing("project_milestones", json!({ "id": milestone.id }))
            .await;
        app.assert_database_missing("project_teams", json!({ "project_id": project.id }))
            .await;
        app.assert_database_missing("project_labels", json!({ "project_id": project.id }))
            .await;
        for issue in &a.issues[..2] {
            app.assert_database_has("issues", json!({ "id": issue.id, "project_id": null }))
                .await;
        }
        app.assert_database_has("initiatives", json!({ "id": mine.initiative.id }))
            .await;
        app.assert_database_has("projects", json!({ "id": theirs.project.id }))
            .await;

        Ok(())
    }

    /// A cycle's resources follow it; a team's views follow it. Neither is `Unjudged` any more, and a
    /// row of B pointing at A's team still refuses.
    #[laravel::test]
    async fn force_delete_follows_cycle_resources_and_team_views(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = parents(&a).await?;
        let cycle = &mine.cycle;
        let resource = create!(CycleResource::factory() { cycle_id: cycle.id }).await?;
        let file = create!(Media::factory() { model_type: CYCLE_RESOURCE_MEDIA, model_id: resource.id }).await?;

        let error = ws_a.force_delete(cycle).await.unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::PolymorphicDependants { table: "media" }
        );
        ws_a.force_delete(&file).await?;
        ws_a.force_delete(cycle).await?;
        app.assert_database_missing("cycle_resources", json!({ "id": resource.id }))
            .await;
        app.assert_database_missing("cycles", json!({ "id": cycle.id })).await;

        let team = create!(Team::factory() { workspace: &a.workspace, key: "VWS" }).await?;
        let view = create!(IssueView::factory() {
            workspace_id: a.workspace.id,
            owner_user_id: a.user.id,
            team_id: team.id,
        })
        .await?;
        let corrupt = create!(IssueView::factory() {
            workspace_id: b.workspace.id,
            owner_user_id: b.user.id,
            team_id: team.id,
        })
        .await?;
        let error = ws_a.force_delete(&team).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        app.assert_database_has("issue_views", json!({ "id": corrupt.id }))
            .await;

        let corrupt_id = corrupt.id;
        db::query!("DELETE FROM issue_views WHERE id = {corrupt_id}")
            .statement()
            .await?;
        ws_a.force_delete(&team).await?;
        app.assert_database_missing("issue_views", json!({ "id": view.id }))
            .await;
        app.assert_database_missing("teams", json!({ "id": team.id })).await;

        Ok(())
    }

    /// `(deleted_at, updated_at)` of an issue as stored, in seconds, read past the door's filters.
    async fn stamps(issue: u64) -> laravel::Result<(Option<i64>, Option<i64>)> {
        let rows: Vec<(Option<Timestamp>, Option<Timestamp>)> =
            db::query!("SELECT deleted_at, updated_at FROM issues WHERE id = {issue}")
                .select_as()
                .await?;
        let (deleted, updated) = rows.into_iter().next().expect("the issue exists");
        Ok((deleted.map(|at| at.as_second()), updated.map(|at| at.as_second())))
    }

    /// PHP's project trash and restore (`ProjectWriteController::destroy`/`restore`): one `UPDATE`
    /// per model, one instant on every row, no model events, inside the caller's transaction. Only
    /// this workspace's rows change: B's issue with the same `project_id` (a corrupt row) keeps its
    /// state both ways.
    #[laravel::test]
    async fn trash_all_and_restore_all_touch_only_the_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        for issue in &a.issues {
            ws_a.update(
                issue,
                InProject {
                    project_id: Some(project.id),
                },
            )
            .await?;
        }
        let (project_id, b_issue) = (project.id, b.issues[0].id);
        db::query!("UPDATE issues SET project_id = {project_id} WHERE id = {b_issue}")
            .statement()
            .await?;
        // Trashed on its own an hour earlier: neither trashed again nor restored with the project.
        app.travel(1.hours()).freeze_second();
        ws_a.trash(&a.issues[2]).await?;
        let earlier = stamps(a.issues[2].id).await?;
        app.travel(1.hours()).freeze_second();
        let at = laravel::now().timestamp();
        let events = laravel::event::fake();

        let trashed =
            db::transaction(async |_| ws_a.trash_all::<Issue>(Issue::project_id.eq(project_id), at).await).await?;

        assert_eq!(trashed, 2);
        for issue in &a.issues[..2] {
            assert_eq!(stamps(issue.id).await?, (Some(at.as_second()), Some(at.as_second())));
        }
        assert_eq!(stamps(a.issues[2].id).await?, earlier);
        assert_eq!(stamps(b_issue).await?.0, None, "B's row is not trashed");
        events.assert_not_dispatched::<laravel::model::Updated<Issue>>();
        events.assert_not_dispatched::<laravel::model::Deleted<Issue>>();

        app.travel(1.hours()).freeze_second();
        let stamp = at;
        db::query!("UPDATE issues SET deleted_at = {stamp} WHERE id = {b_issue}")
            .statement()
            .await?;
        let window = Issue::deleted_at.ge(at) & Issue::deleted_at.le(at);
        let restored = ws_a
            .restore_all::<Issue>(Issue::project_id.eq(project_id) & window)
            .await?;

        assert_eq!(restored, 2);
        let now = laravel::now().timestamp().as_second();
        for issue in &a.issues[..2] {
            assert_eq!(stamps(issue.id).await?, (None, Some(now)));
        }
        assert_eq!(stamps(a.issues[2].id).await?, earlier);
        assert_eq!(stamps(b_issue).await?.0, Some(at.as_second()), "B's row stays trashed");
        events.assert_not_dispatched::<laravel::model::Updated<Issue>>();

        Ok(())
    }

    /// Ownership comes first: a milestone of a still-trashed project is not restored (restore the
    /// project first, as `ws.restore` requires), and none under a trashed project is trashed.
    #[laravel::test]
    async fn restore_all_skips_rows_under_a_trashed_parent(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        create!(ProjectMilestone::factory() { project: &project }).await?;
        create!(ProjectMilestone::factory() { project: &project }).await?;
        let at = laravel::now().timestamp();
        let project_id = project.id;
        let of_project = || ProjectMilestone::project_id.eq(project_id);

        assert_eq!(ws_a.trash_all::<ProjectMilestone>(of_project(), at).await?, 2);
        ws_a.trash(&project).await?;
        assert_eq!(ws_a.restore_all::<ProjectMilestone>(of_project()).await?, 0);
        let live = ws_a
            .query_with_trashed::<ProjectMilestone>()
            .filter(ProjectMilestone::deleted_at.is_null())
            .count()
            .await?;
        assert_eq!(live, 0);

        let project = ws_a.restore(&project).await?;
        assert_eq!(ws_a.restore_all::<ProjectMilestone>(of_project()).await?, 2);
        assert_eq!(ws_a.query::<ProjectMilestone>().count().await?, 2);

        ws_a.trash(&project).await?;
        assert_eq!(ws_a.trash_all::<ProjectMilestone>(of_project(), at).await?, 0);

        Ok(())
    }

    /// A model PHP does not soft-delete is an error, not a silent no-op; and a caller's transaction
    /// that fails afterwards takes the bulk trash back with it.
    #[laravel::test]
    async fn trash_all_and_restore_all_need_soft_deletes(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let at = laravel::now().timestamp();
        let team_id = a.team.id;

        let error = ws_a.trash_all::<Team>(Team::id.eq(team_id), at).await.unwrap_err();
        assert!(error.to_string().contains("has no soft deletes"), "{error}");
        let error = ws_a.restore_all::<Team>(Team::id.eq(team_id)).await.unwrap_err();
        assert!(error.to_string().contains("has no soft deletes"), "{error}");
        app.assert_database_has("teams", json!({ "id": team_id, "deleted_at": null }))
            .await;

        let failed: laravel::Result<()> = db::transaction(async |_| {
            ws_a.trash_all::<Issue>(Issue::team_id.eq(team_id), at).await?;
            Err(laravel::Error::msg("the caller fails after the bulk trash"))
        })
        .await;
        assert!(failed.is_err());
        assert_eq!(ws_a.query::<Issue>().count().await?, 3);

        Ok(())
    }

    /// Review I1: `InitiativeMember` is `REMOVABLE = false` (no PHP writer, D44), so the pivot's
    /// `detach` and `sync` refuse it before reading anything, whatever the ids, and the row stays.
    #[laravel::test]
    async fn the_pivot_never_removes_initiative_members(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = parents(&a).await?;
        let member =
            create!(InitiativeMember::factory() { initiative_id: mine.initiative.id, user_id: a.user.id }).await?;
        let members = || {
            ws_a.pivot(
                InitiativeMember::initiative_id,
                mine.initiative.id,
                InitiativeMember::user_id,
            )
        };
        let refused = WorkspaceViolation::NamedPathsOnly {
            model: "InitiativeMember",
        };

        for error in [
            members().detach(&[a.user.id]).await.unwrap_err(),
            members().detach(&[]).await.unwrap_err(),
            members().sync(&[]).await.unwrap_err(),
            members().sync(&[a.user.id]).await.unwrap_err(),
        ] {
            assert_eq!(violation(&error), &refused);
        }
        app.assert_database_has("initiative_members", json!({ "id": member.id }))
            .await;

        Ok(())
    }

    /// Review I2: the pattern Task 3.3 copies. PHP restores only the rows stamped with the project's
    /// own `deleted_at` (±1 s). The project's `deleted_at` is read BEFORE `ws.restore` clears it,
    /// and passed to `restore_all` as a window: a milestone trashed on its own earlier stays trashed.
    #[laravel::test]
    async fn restore_all_with_the_projects_window_leaves_earlier_rows_trashed(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let earlier = create!(ProjectMilestone::factory() { project: &project }).await?;
        create!(ProjectMilestone::factory() { project: &project }).await?;
        let project_id = project.id;
        app.travel(1.hours()).freeze_second();
        ws_a.trash(&earlier).await?;
        app.travel(24.hours()).freeze_second();

        // The trash handler: children and the project in one instant.
        let at = laravel::now().timestamp();
        db::transaction(async |_| {
            ws_a.trash_all::<ProjectMilestone>(ProjectMilestone::project_id.eq(project_id), at)
                .await?;
            ws_a.trash(&project).await
        })
        .await?;
        app.travel(1.hours()).freeze_second();

        // The restore handler: read the stamp, restore the parent, then its children in the window.
        let trashed = ws_a.query_with_trashed::<Project>().find_or_fail(project_id).await?;
        let stamp = trashed.deleted_at.expect("the project is trashed");
        let restored = db::transaction(async |_| {
            ws_a.restore(&trashed).await?;
            let window = ProjectMilestone::deleted_at.ge(stamp - 1.second())
                & ProjectMilestone::deleted_at.le(stamp + 1.second());
            ws_a.restore_all::<ProjectMilestone>(ProjectMilestone::project_id.eq(project_id) & window)
                .await
        })
        .await?;

        assert_eq!(restored, 1);
        let live = ws_a.query::<ProjectMilestone>().get().await?;
        assert_eq!(live.len(), 1);
        assert_ne!(live[0].id, earlier.id, "the milestone trashed on its own stays trashed");

        Ok(())
    }

    /// Review M2: a caller's `|` stays inside its own group, so it cannot widen the bulk write past
    /// the workspace; and an owned-through model under another workspace's parent is never matched.
    #[laravel::test]
    async fn bulk_filters_cannot_reach_another_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let ws_b = b.door().await?;
        let at = laravel::now().timestamp();
        let b_workspace = b.workspace.id;

        let wide = Issue::id.gt(0_u64) | Issue::workspace_id.eq(b_workspace);
        assert_eq!(ws_a.trash_all::<Issue>(wide, at).await?, 3);
        assert_eq!(ws_b.query::<Issue>().count().await?, 3, "B's issues stay live");
        for issue in &b.issues {
            ws_b.trash(issue).await?;
        }
        let wide = Issue::id.gt(0_u64) | Issue::workspace_id.eq(b_workspace);
        assert_eq!(ws_a.restore_all::<Issue>(wide).await?, 3);
        assert_eq!(ws_b.query::<Issue>().count().await?, 0, "B's issues stay trashed");

        let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
        let b_milestone = create!(ProjectMilestone::factory() { project: &b_project }).await?;
        let of_b = || ProjectMilestone::project_id.eq(b_project.id) | ProjectMilestone::id.eq(b_milestone.id);
        assert_eq!(ws_a.trash_all::<ProjectMilestone>(of_b(), at).await?, 0);
        assert!(ws_b.query::<ProjectMilestone>().find(b_milestone.id).await?.is_some());
        ws_b.trash(&b_milestone).await?;
        assert_eq!(ws_a.restore_all::<ProjectMilestone>(of_b()).await?, 0);
        assert!(ws_b.query::<ProjectMilestone>().find(b_milestone.id).await?.is_none());

        Ok(())
    }

    /// Review M3: deleting an initiative walks its members, its project links and its child
    /// initiatives (`SET NULL`). A child initiative of B refuses; then the workspace's own cascade.
    #[laravel::test]
    async fn force_delete_of_an_initiative_judges_its_children(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = parents(&a).await?;
        let theirs = parents(&b).await?;
        let initiative = &mine.initiative;
        let member = create!(InitiativeMember::factory() { initiative_id: initiative.id, user_id: a.user.id }).await?;
        let link = create!(InitiativeProject::factory() {
            initiative_id: initiative.id,
            project_id: mine.project.id,
        })
        .await?;
        let child = create!(Initiative::factory() {
            workspace_id: a.workspace.id,
            parent_initiative_id: initiative.id,
        })
        .await?;

        // B's child initiative under A's (a corrupt row) would lose its parent.
        let corrupt_child = create!(Initiative::factory() {
            workspace_id: b.workspace.id,
            parent_initiative_id: initiative.id,
        })
        .await?;
        let error = ws_a.force_delete(initiative).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        app.assert_database_has(
            "initiatives",
            json!({ "id": corrupt_child.id, "parent_initiative_id": initiative.id }),
        )
        .await;
        let corrupt_id = corrupt_child.id;
        db::query!("UPDATE initiatives SET parent_initiative_id = NULL WHERE id = {corrupt_id}")
            .statement()
            .await?;

        // A link of A's initiative to B's project (a corrupt reference) is still A's row: it is
        // owned through the initiative, so it goes with it, and B's project is not touched.
        let corrupt_link = create!(InitiativeProject::factory() {
            initiative_id: initiative.id,
            project_id: theirs.project.id,
        })
        .await?;

        ws_a.force_delete(initiative).await?;
        app.assert_database_missing("initiative_projects", json!({ "id": corrupt_link.id }))
            .await;
        app.assert_database_has("projects", json!({ "id": theirs.project.id }))
            .await;
        app.assert_database_missing("initiatives", json!({ "id": initiative.id }))
            .await;
        app.assert_database_missing("initiative_members", json!({ "id": member.id }))
            .await;
        app.assert_database_missing("initiative_projects", json!({ "id": link.id }))
            .await;
        app.assert_database_has("initiatives", json!({ "id": child.id, "parent_initiative_id": null }))
            .await;
        app.assert_database_has("projects", json!({ "id": mine.project.id }))
            .await;

        Ok(())
    }

    #[derive(Fill)]
    #[fills(IssueView)]
    struct ViewTeam {
        team_id: Option<u64>,
    }

    /// Review M4: moving a view to a team of B is `ForeignParent` and rolls back; to a team of A it
    /// is taken.
    #[laravel::test]
    async fn a_view_moves_only_to_a_team_of_the_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let view = create!(IssueView::factory() { workspace_id: a.workspace.id, owner_user_id: a.user.id }).await?;

        let error = ws_a
            .update(
                &view,
                ViewTeam {
                    team_id: Some(b.team.id),
                },
            )
            .await
            .unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::ForeignParent {
                column: "team_id",
                model: "Team"
            }
        );
        app.assert_database_has("issue_views", json!({ "id": view.id, "team_id": null }))
            .await;

        let moved = ws_a
            .update(
                &view,
                ViewTeam {
                    team_id: Some(a.team.id),
                },
            )
            .await?;
        assert_eq!(moved.team_id, Some(a.team.id));

        Ok(())
    }
}

// ---- Phase 3 task 11 ----
/// The two door capabilities of task 3.11: `Pivot::attach_new` (join rows of an owner created in
/// the same transaction, without the locking read of its join rows) and `lock_workspace`.
mod phase_3_task_11 {
    use app::core::workspace::{CurrentWorkspace, WorkspaceViolation};
    use app::modules::initiatives::models::{Initiative, InitiativeMember, InitiativeProject};
    use app::modules::issues::models::Issue;
    use app::modules::projects::models::Project;
    use app::modules::teams::models::{IssueLabel, Label};
    use laravel::db;
    use laravel::model::create;
    use laravel::testing::prelude::*;

    use super::support::{WsFixture, two_workspaces};
    use super::{draft_issue, label_ids_of, labels, violation};

    /// A new issue of `fixture`'s team, created through `ws`.
    async fn new_issue(ws: &CurrentWorkspace, fixture: &WsFixture, number: u64) -> laravel::Result<Issue> {
        ws.create(draft_issue(fixture, number)).await
    }

    #[laravel::test]
    async fn attach_new_links_a_new_owner_like_attach(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let [bug, ux] = <[Label; 2]>::try_from(labels(&a, &["bug", "ux"]).await?).unwrap();
        let events = laravel::event::fake();

        let (issue, attached) = db::transaction(async |_| {
            let issue = new_issue(&ws_a, &a, 50).await?;
            let attached = ws_a
                .pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                .attach_new(&[bug.id, ux.id, bug.id])
                .await?;
            Ok((issue, attached))
        })
        .await?;

        assert_eq!(attached, [bug.id, ux.id], "each id once");
        assert_eq!(label_ids_of(&ws_a, &issue).await?, [bug.id, ux.id]);
        let rows = ws_a
            .query::<IssueLabel>()
            .filter(IssueLabel::issue_id.eq(issue.id))
            .get()
            .await?;
        assert!(
            rows.iter()
                .all(|row| row.created_at.is_some() && row.updated_at.is_some()),
            "stamped like attach"
        );
        events.assert_not_dispatched::<laravel::model::Created<IssueLabel>>();
        Ok(())
    }

    #[laravel::test]
    async fn attach_new_refuses_a_related_row_of_another_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let [own] = <[Label; 1]>::try_from(labels(&a, &["own"]).await?).unwrap();
        let [foreign] = <[Label; 1]>::try_from(labels(&b, &["foreign"]).await?).unwrap();
        let issue = new_issue(&ws_a, &a, 51).await?;

        for ids in [vec![own.id, foreign.id], vec![own.id + 10_000]] {
            let error = ws_a
                .pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                .attach_new(&ids)
                .await
                .unwrap_err();
            assert_eq!(
                violation(&error),
                &WorkspaceViolation::ForeignParent {
                    column: "label_id",
                    model: "Label"
                }
            );
            assert_eq!(label_ids_of(&ws_a, &issue).await?, Vec::<u64>::new(), "rolled back");
        }
        Ok(())
    }

    /// B's new issue: A's door refuses it as the owner before writing anything.
    #[laravel::test]
    async fn attach_new_refuses_an_owner_of_another_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let [foreign] = <[Label; 1]>::try_from(labels(&b, &["foreign"]).await?).unwrap();
        let ws_b = b.door().await?;
        let theirs = new_issue(&ws_b, &b, 52).await?;
        let error = ws_a
            .pivot(IssueLabel::issue_id, theirs.id, IssueLabel::label_id)
            .attach_new(&[foreign.id])
            .await
            .unwrap_err();
        assert!(matches!(
            violation(&error),
            WorkspaceViolation::ForeignParent { column: "issue_id", .. }
        ));
        assert_eq!(label_ids_of(&ws_b, &theirs).await?, Vec::<u64>::new());
        Ok(())
    }

    /// The misuse the capability is named after: an owner that already has join rows is not new.
    #[laravel::test]
    async fn attach_new_refuses_an_owner_that_already_has_join_rows(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let [bug, ux] = <[Label; 2]>::try_from(labels(&a, &["bug", "ux"]).await?).unwrap();
        let issue = &a.issues[0];
        ws_a.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
            .attach(&[bug.id])
            .await?;

        let error = ws_a
            .pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
            .attach_new(&[ux.id])
            .await
            .unwrap_err();
        assert!(error.to_string().contains("attach_new"), "{error}");
        assert_eq!(label_ids_of(&ws_a, issue).await?, [bug.id], "nothing added");
        Ok(())
    }

    /// Review m5: a trashed owner (the new issue, trashed in the same transaction) and a trashed
    /// related row (a trashed project linked to a new initiative) are refused like foreign ones.
    #[laravel::test]
    async fn attach_new_refuses_a_trashed_owner_or_related_row(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let [bug] = <[Label; 1]>::try_from(labels(&a, &["bug"]).await?).unwrap();

        let issue = new_issue(&ws_a, &a, 54).await?;
        ws_a.trash(&issue).await?;
        let error = ws_a
            .pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
            .attach_new(&[bug.id])
            .await
            .unwrap_err();
        assert!(matches!(
            violation(&error),
            WorkspaceViolation::ForeignParent { column: "issue_id", .. }
        ));

        let initiative = create!(Initiative::factory() { workspace_id: a.workspace.id }).await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        ws_a.trash(&project).await?;
        let error = ws_a
            .pivot(
                InitiativeProject::initiative_id,
                initiative.id,
                InitiativeProject::project_id,
            )
            .attach_new(&[project.id])
            .await
            .unwrap_err();
        assert!(matches!(
            violation(&error),
            WorkspaceViolation::ForeignParent {
                column: "project_id",
                ..
            }
        ));
        let links = ws_a
            .query::<InitiativeProject>()
            .filter(InitiativeProject::initiative_id.eq(initiative.id))
            .count()
            .await?;
        assert_eq!(links, 0, "nothing written");
        Ok(())
    }

    /// Review m2: `lock_workspace` outside a transaction is an error (it would lock nothing), in the
    /// ordinary suite: the test harness's own transaction is not counted (`Transaction::level`
    /// starts from the application's), so a bare call is level 1 here as in production.
    #[laravel::test]
    async fn lock_workspace_refuses_to_run_outside_a_transaction(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let outside = ws_a.lock_workspace().await.unwrap_err();
        assert!(outside.to_string().contains("outside a transaction"), "{outside}");
        db::transaction(async |_| ws_a.lock_workspace().await).await?;
        Ok(())
    }

    #[laravel::test]
    async fn attach_new_honours_the_join_models_flags_and_columns(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let initiative = create!(Initiative::factory() { workspace_id: a.workspace.id }).await?;
        let error = ws_a
            .pivot(
                InitiativeMember::initiative_id,
                initiative.id,
                InitiativeMember::user_id,
            )
            .attach_new(&[a.user.id])
            .await
            .unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::NamedPathsOnly {
                model: "InitiativeMember"
            }
        );

        let issue = new_issue(&ws_a, &a, 53).await?;
        let same_column = ws_a
            .pivot(IssueLabel::issue_id, issue.id, IssueLabel::issue_id)
            .attach_new(&[issue.id])
            .await;
        assert!(same_column.is_err(), "one column cannot be both ends");
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Phase 4, task 0: the graph models, `insert_all`, `count_by`, `attach_locked`/`sync_locked` and
// graphs as polymorphic dependants.

mod phase_4_door {
    use std::sync::{Arc, Mutex};

    use app::core::workspace::{CurrentWorkspace, NewRow, Synced, WorkspaceOwned, WorkspaceViolation};
    use app::models::User;
    use app::modules::graphs::lifecycle::{self, GraphOwners, MAX_GRAPH_IDS};
    use app::modules::graphs::models::{
        GRAPH_OWNERS, Graph, GraphEdge, GraphNode, GraphReference, OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT,
    };
    use app::modules::initiatives::models::{Initiative, InitiativeMember};
    use app::modules::issues::models::Issue;
    use app::modules::plans::models::{ISSUE_PLANABLE, PROJECT_PLANABLE};
    use app::modules::projects::models::{Project, ProjectActivity, ProjectLabel, ProjectMilestone};
    use app::modules::teams::models::{IssueLabel, Label, Team, TeamMember};
    use laravel::db;
    use laravel::model::{Fill, create};
    use laravel::testing::prelude::*;
    use laravel::validation::Sometimes;

    use super::phase_3_door::assert_frozen;
    use super::support::{WsFixture, two_workspaces};
    use super::{label_ids_of, labels, violation};

    /// A project with one milestone, and a graph of each owner kind (A's first issue, the project,
    /// the milestone), each with one node, one reference and one edge.
    struct World {
        project: Project,
        milestone: ProjectMilestone,
        graphs: [Graph; 3],
        nodes: [GraphNode; 2],
        reference: GraphReference,
        edge: GraphEdge,
    }

    async fn graph_of(fixture: &WsFixture, owner_type: &str, owner_id: u64) -> laravel::Result<Graph> {
        create!(Graph::factory() {
            workspace_id: fixture.workspace.id,
            owner_type: owner_type,
            owner_id: owner_id,
        })
        .await
    }

    async fn node_of(fixture: &WsFixture) -> laravel::Result<GraphNode> {
        create!(GraphNode::factory() { workspace_id: fixture.workspace.id }).await
    }

    async fn world(fixture: &WsFixture) -> laravel::Result<World> {
        let project = create!(Project::factory() { workspace: &fixture.workspace }).await?;
        let milestone = create!(ProjectMilestone::factory() { project_id: project.id }).await?;
        let graphs = [
            graph_of(fixture, OWNER_ISSUE, fixture.issues[0].id).await?,
            graph_of(fixture, OWNER_PROJECT, project.id).await?,
            graph_of(fixture, OWNER_MILESTONE, milestone.id).await?,
        ];
        let nodes = [node_of(fixture).await?, node_of(fixture).await?];
        let reference =
            create!(GraphReference::factory() { graph_id: graphs[0].id, graph_node_id: nodes[0].id }).await?;
        let edge = create!(GraphEdge::factory() {
            graph_id: graphs[0].id,
            source_node_id: nodes[0].id,
            target_node_id: nodes[1].id,
        })
        .await?;
        Ok(World {
            project,
            milestone,
            graphs,
            nodes,
            reference,
            edge,
        })
    }

    async fn graph_ids(door: &CurrentWorkspace) -> laravel::Result<Vec<u64>> {
        let mut ids = door.query::<Graph>().pluck(Graph::id).await?;
        ids.sort_unstable();
        Ok(ids)
    }

    #[test]
    fn the_owner_classes_are_phps_class_names_and_the_planables() {
        assert_eq!(OWNER_ISSUE, ISSUE_PLANABLE);
        assert_eq!(OWNER_PROJECT, PROJECT_PLANABLE);
        assert_eq!(OWNER_MILESTONE, r"App\Modules\Projects\Models\ProjectMilestone");
        assert_eq!(GRAPH_OWNERS, [OWNER_ISSUE, OWNER_PROJECT, OWNER_MILESTONE]);
    }

    #[laravel::test]
    async fn graph_rows_of_another_workspace_are_invisible(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        let theirs = world(&b).await?;

        let mut expected = mine.graphs.iter().map(|graph| graph.id).collect::<Vec<_>>();
        expected.sort_unstable();
        assert_eq!(graph_ids(&ws_a).await?, expected);
        let nodes = ws_a.query::<GraphNode>().pluck(GraphNode::id).await?;
        assert_eq!(nodes.len(), 2);
        assert!(nodes.iter().all(|id| mine.nodes.iter().any(|node| node.id == *id)));
        assert_eq!(
            ws_a.query::<GraphReference>().pluck(GraphReference::id).await?,
            [mine.reference.id]
        );
        assert_eq!(ws_a.query::<GraphEdge>().pluck(GraphEdge::id).await?, [mine.edge.id]);
        assert!(
            ws_a.query::<GraphReference>()
                .filter(GraphReference::id.eq(theirs.reference.id))
                .first()
                .await?
                .is_none()
        );
        Ok(())
    }

    /// D81: a graph is in its workspace by `workspace_id` alone, as PHP reads it. A graph of A whose
    /// owner is of an unknown type, of another workspace (a corrupt copy), trashed or gone is A's row,
    /// with its references and edges; B's door never sees any of them, and A's never sees B's.
    #[laravel::test]
    async fn a_graph_is_in_its_workspace_whatever_its_owner(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        let mine = world(&a).await?;
        let theirs = world(&b).await?;
        let odd = [
            graph_of(&a, r"App\Models\User", a.user.id).await?,
            graph_of(&a, OWNER_ISSUE, b.issues[0].id).await?,
            graph_of(&a, OWNER_PROJECT, 9_999_999).await?,
        ];
        ws_a.trash(&a.issues[0]).await?;
        ws_a.trash(&mine.project).await?;

        let mut expected = mine.graphs.iter().chain(&odd).map(|graph| graph.id).collect::<Vec<_>>();
        expected.sort_unstable();
        assert_eq!(
            graph_ids(&ws_a).await?,
            expected,
            "every graph stamped A, whatever its owner"
        );
        assert_eq!(
            ws_a.query::<GraphReference>().pluck(GraphReference::id).await?,
            [mine.reference.id],
            "the trashed issue's graph keeps its references"
        );
        assert_eq!(ws_a.query::<GraphEdge>().pluck(GraphEdge::id).await?, [mine.edge.id]);

        let b_sees = graph_ids(&ws_b).await?;
        assert!(expected.iter().all(|id| !b_sees.contains(id)), "B sees none of A's");
        assert!(theirs.graphs.iter().all(|graph| b_sees.contains(&graph.id)));
        assert!(
            theirs.graphs.iter().all(|graph| !expected.contains(&graph.id)),
            "A none of B's"
        );
        Ok(())
    }

    /// Graphs whose owner is trashed or gone are deleted through the door like any other (D81).
    #[laravel::test]
    async fn a_graph_of_a_trashed_or_absent_owner_can_be_force_deleted(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        let absent = graph_of(&a, OWNER_PROJECT, 9_999_999).await?;
        ws_a.trash(&a.issues[0]).await?;
        ws_a.force_delete(&mine.graphs[0]).await?;
        ws_a.force_delete(&absent).await?;
        let left = graph_ids(&ws_a).await?;
        assert!(!left.contains(&mine.graphs[0].id) && !left.contains(&absent.id));
        assert!(
            ws_a.query::<GraphReference>().get().await?.is_empty(),
            "its references went too"
        );
        assert_eq!(ws_a.query::<GraphNode>().count().await?, 2, "nodes stay");
        Ok(())
    }

    /// What `ws.create(draft)` refused with.
    async fn refused<M: app::core::workspace::WorkspaceOwned>(
        door: &CurrentWorkspace,
        draft: impl laravel::model::IntoCreate<M>,
    ) -> laravel::Error {
        door.create(draft).await.err().expect("the door refuses the row")
    }

    /// Task 4.3 (controller item A, review M3 of Task 4.1): a graph create reads its owner `FOR SHARE`
    /// by key after its insert (a current read, a record lock), and for a milestone its project too,
    /// so a graph can never be inserted for an owner a concurrent force delete has judged graph-less:
    /// the create waits for the delete's lock on the owner and then finds it gone.
    #[laravel::test]
    async fn a_graph_create_reads_its_owner_for_share_by_key(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        let seen = record_statements();
        let graph = |owner_type: &str, owner_id: u64| {
            Graph::create()
                .owner_type(owner_type)
                .owner_id(owner_id)
                .title("locked")
                .summary("s")
                .stage("planned")
                .repo("r")
                .ref_("main")
        };
        for (owner_type, owner_id, tables) in [
            (OWNER_ISSUE, a.issues[0].id, vec!["issues"]),
            (OWNER_PROJECT, mine.project.id, vec!["projects"]),
            (
                OWNER_MILESTONE,
                mine.milestone.id,
                vec!["project_milestones", "projects"],
            ),
        ] {
            take(&seen);
            db::transaction(async |_| ws_a.create(graph(owner_type, owner_id)).await).await?;
            let statements = take(&seen);
            let insert = statements
                .iter()
                .position(|statement| statement.starts_with("insert into `graphs`"))
                .expect("the insert");
            for table in tables {
                let lock = statements
                    .iter()
                    .position(|statement| {
                        statement.starts_with("select")
                            && statement.contains(&format!("from `{table}`"))
                            && statement.contains(&format!("`{table}`.`id` = ?"))
                            && (statement.ends_with("for share") || statement.ends_with("lock in share mode"))
                    })
                    .unwrap_or_else(|| panic!("{owner_type}: no shared lock of {table}: {statements:#?}"));
                assert!(insert < lock, "{owner_type}: the owner is read after the insert");
            }
        }
        Ok(())
    }

    #[laravel::test]
    async fn new_graph_rows_need_parents_of_the_workspace_and_members(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let outsider = User::factory().create().await?;
        let (mine, theirs) = (world(&a).await?, world(&b).await?);
        let foreign = |column, model| WorkspaceViolation::ForeignParent { column, model };

        let graph = |owner_type: &str, owner_id: u64| {
            Graph::create()
                .owner_type(owner_type)
                .owner_id(owner_id)
                .title("t")
                .summary("s")
                .stage("planned")
                .repo("r")
                .ref_("main")
        };
        // Task 4.1 (review m-b): `created_in` is the only guard of these owners since D81. An owner
        // id that names no row, a trashed project, and a live milestone of a trashed project. They
        // run first and every outcome is collected before the assertion, so a break of `created_in`
        // shows each of them (fix round 1, review m1).
        let gone = create!(Project::factory() { workspace: &a.workspace }).await?;
        let under_gone = create!(ProjectMilestone::factory() { project_id: gone.id }).await?;
        ws_a.trash(&gone).await?;
        let mut accepted = Vec::new();
        for (what, owner_type, owner_id) in [
            ("no such project", OWNER_PROJECT, 9_999_999),
            ("no such issue", OWNER_ISSUE, 9_999_999),
            ("a trashed project", OWNER_PROJECT, gone.id),
            ("a milestone of a trashed project", OWNER_MILESTONE, under_gone.id),
        ] {
            match ws_a.create(graph(owner_type, owner_id)).await {
                Ok(_) => accepted.push(what),
                Err(error) => assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace, "{what}"),
            }
        }
        assert!(accepted.is_empty(), "graphs of these owners were created: {accepted:?}");
        assert_eq!(
            Graph::query().filter(Graph::title.eq("t")).count().await?,
            0,
            "no refused graph was left"
        );
        let cases = vec![
            (
                refused(
                    &ws_a,
                    graph(OWNER_ISSUE, a.issues[1].id).created_by_user_id(outsider.id),
                )
                .await,
                WorkspaceViolation::NotAMember {
                    column: "created_by_user_id",
                },
            ),
            (
                refused(&ws_a, graph(OWNER_ISSUE, b.issues[0].id)).await,
                WorkspaceViolation::OutsideWorkspace,
            ),
            (
                refused(&ws_a, graph(OWNER_PROJECT, theirs.project.id)).await,
                WorkspaceViolation::OutsideWorkspace,
            ),
            (
                refused(&ws_a, graph(OWNER_MILESTONE, theirs.milestone.id)).await,
                WorkspaceViolation::OutsideWorkspace,
            ),
            (
                refused(&ws_a, graph("App\\Models\\User", a.user.id)).await,
                WorkspaceViolation::OutsideWorkspace,
            ),
            (
                refused(
                    &ws_a,
                    GraphNode::create()
                        .key("k")
                        .key_hash("h")
                        .kind("file")
                        .repo("r")
                        .parent_node_id(theirs.nodes[0].id),
                )
                .await,
                foreign("parent_node_id", "GraphNode"),
            ),
            (
                refused(
                    &ws_a,
                    GraphReference::create()
                        .graph_id(theirs.graphs[0].id)
                        .graph_node_id(mine.nodes[0].id)
                        .change("added"),
                )
                .await,
                foreign("graph_id", "Graph"),
            ),
            (
                refused(
                    &ws_a,
                    GraphReference::create()
                        .graph_id(mine.graphs[1].id)
                        .graph_node_id(theirs.nodes[0].id)
                        .change("added"),
                )
                .await,
                foreign("graph_node_id", "GraphNode"),
            ),
            (
                refused(
                    &ws_a,
                    GraphEdge::create()
                        .graph_id(theirs.graphs[0].id)
                        .source_node_id(mine.nodes[0].id)
                        .target_node_id(mine.nodes[1].id)
                        .relation("calls"),
                )
                .await,
                foreign("graph_id", "Graph"),
            ),
            (
                refused(
                    &ws_a,
                    GraphEdge::create()
                        .graph_id(mine.graphs[1].id)
                        .source_node_id(theirs.nodes[0].id)
                        .target_node_id(mine.nodes[1].id)
                        .relation("calls"),
                )
                .await,
                foreign("source_node_id", "GraphNode"),
            ),
            (
                refused(
                    &ws_a,
                    GraphEdge::create()
                        .graph_id(mine.graphs[1].id)
                        .source_node_id(mine.nodes[0].id)
                        .target_node_id(theirs.nodes[1].id)
                        .relation("calls"),
                )
                .await,
                foreign("target_node_id", "GraphNode"),
            ),
        ];
        for (index, (got, expected)) in cases.into_iter().enumerate() {
            assert_eq!(violation(&got), &expected, "case {index}");
        }
        // A graph of a trashed owner is under a trashed parent: `OutsideWorkspace` too.
        ws_a.trash(&a.issues[2]).await?;
        assert_eq!(
            violation(&refused(&ws_a, graph(OWNER_ISSUE, a.issues[2].id)).await),
            &WorkspaceViolation::OutsideWorkspace
        );
        // The workspace is stamped: a draft naming B's is overwritten.
        let made = ws_a
            .create(graph(OWNER_ISSUE, a.issues[1].id).workspace_id(b.workspace.id))
            .await?;
        assert_eq!(made.workspace_id, a.workspace.id);
        Ok(())
    }

    /// Task 4.1 (review m-a): `created_in` is checked on insert only and `ws.update` reads a row back by
    /// `in_workspace`, so a model may narrow `created_in` only on columns an update cannot change. Every
    /// owned model that narrows is listed (today `Graph` alone, on its owner), and each column its
    /// narrowing adds is `IMMUTABLE`; `the_graph_columns_php_never_changes_are_frozen` shows the update
    /// refused for those columns.
    ///
    /// Limits of the check (fix round 1, review m6): columns are read from the compiled SQL as
    /// `` `table`.`column` ``, so an unqualified `col("x")` is not seen, and a column `in_workspace`
    /// already names is not counted even if the narrowing adds a new predicate on it. Neither occurs
    /// today; a new override must be read by hand against these.
    #[laravel::test]
    async fn created_in_narrows_only_on_immutable_columns(_app: Application) -> laravel::Result<()> {
        let narrowings = app::core::workspace::__created_in_narrowings();
        let tables = narrowings.iter().map(|narrowing| narrowing.table).collect::<Vec<_>>();
        assert_eq!(
            tables,
            ["graphs"],
            "the models whose created_in narrows: {narrowings:#?}"
        );
        for narrowing in &narrowings {
            assert!(
                !narrowing.columns.is_empty(),
                "{narrowing:?}: names no column of its own"
            );
            for column in &narrowing.columns {
                // The key never changes (`ws.update` refuses it), as the trait doc says.
                assert!(
                    column == "id" || narrowing.immutable.contains(&column.as_str()),
                    "{}.{column} narrows created_in but an update may change it",
                    narrowing.table
                );
            }
        }
        Ok(())
    }

    #[derive(Default, Fill)]
    #[fills(Graph)]
    struct MoveGraph {
        owner_type: Sometimes<String>,
        owner_id: Sometimes<u64>,
        created_by_user_id: Sometimes<Option<u64>>,
    }

    #[derive(Default, Fill)]
    #[fills(GraphNode)]
    struct RekeyNode {
        key: Sometimes<String>,
        key_hash: Sometimes<String>,
    }

    #[derive(Default, Fill)]
    #[fills(GraphReference)]
    struct RepointReference {
        graph_id: Sometimes<u64>,
        graph_node_id: Sometimes<u64>,
    }

    #[derive(Default, Fill)]
    #[fills(GraphEdge)]
    struct RepointEdge {
        graph_id: Sometimes<u64>,
        source_node_id: Sometimes<u64>,
        target_node_id: Sometimes<u64>,
        relation: Sometimes<String>,
        label: Sometimes<Option<String>>,
    }

    /// Each `IMMUTABLE` column refused by `ws.update` and rolled back (`assert_frozen` reads it back).
    #[laravel::test]
    async fn the_graph_columns_php_never_changes_are_frozen(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        let colleague = User::factory().create().await?;
        super::support::join(&a.workspace, &colleague, "member").await?;
        let graph = &mine.graphs[0];
        let moves = [
            // To the project (still a live owner of A, so the read-back finds it): the type is the first
            // frozen column the door compares.
            (
                MoveGraph {
                    owner_type: Sometimes::Present(OWNER_PROJECT.to_owned()),
                    owner_id: Sometimes::Present(mine.project.id),
                    ..Default::default()
                },
                "owner_type",
            ),
            (
                MoveGraph {
                    owner_id: Sometimes::Present(a.issues[1].id),
                    ..Default::default()
                },
                "owner_id",
            ),
            (
                MoveGraph {
                    created_by_user_id: Sometimes::Present(Some(colleague.id)),
                    ..Default::default()
                },
                "created_by_user_id",
            ),
        ];
        for (changes, column) in moves {
            assert_frozen(&ws_a, graph, changes, column).await?;
        }
        let node = &mine.nodes[0];
        assert_frozen(
            &ws_a,
            node,
            RekeyNode {
                key: Sometimes::Present("other".into()),
                ..Default::default()
            },
            "key",
        )
        .await?;
        assert_frozen(
            &ws_a,
            node,
            RekeyNode {
                key_hash: Sometimes::Present("other".into()),
                ..Default::default()
            },
            "key_hash",
        )
        .await?;
        let reference = &mine.reference;
        let to_graph = RepointReference {
            graph_id: Sometimes::Present(mine.graphs[1].id),
            ..Default::default()
        };
        assert_frozen(&ws_a, reference, to_graph, "graph_id").await?;
        let to_node = RepointReference {
            graph_node_id: Sometimes::Present(mine.nodes[1].id),
            ..Default::default()
        };
        assert_frozen(&ws_a, reference, to_node, "graph_node_id").await?;
        let edge = &mine.edge;
        let edges = [
            (
                RepointEdge {
                    graph_id: Sometimes::Present(mine.graphs[1].id),
                    ..Default::default()
                },
                "graph_id",
            ),
            (
                RepointEdge {
                    source_node_id: Sometimes::Present(mine.nodes[1].id),
                    ..Default::default()
                },
                "source_node_id",
            ),
            (
                RepointEdge {
                    target_node_id: Sometimes::Present(mine.nodes[0].id),
                    ..Default::default()
                },
                "target_node_id",
            ),
            (
                RepointEdge {
                    relation: Sometimes::Present("extends".into()),
                    ..Default::default()
                },
                "relation",
            ),
            (
                RepointEdge {
                    label: Sometimes::Present(Some("x".into())),
                    ..Default::default()
                },
                "label",
            ),
        ];
        for (changes, column) in edges {
            assert_frozen(&ws_a, edge, changes, column).await?;
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // insert_all

    /// Every statement (lower case) the application runs from now on, and `begin {level}` for each
    /// transaction or savepoint, in the returned list.
    fn record_statements() -> Arc<Mutex<Vec<String>>> {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let statements = Arc::clone(&seen);
        db::manager().before_executing(move |query| {
            statements.lock().unwrap().push(query.sql.to_lowercase());
            Ok(())
        });
        let begins = Arc::clone(&seen);
        db::manager().before_starting_transaction(move |_, level| {
            begins.lock().unwrap().push(format!("begin {level}"));
            Ok(())
        });
        seen
    }

    fn take(seen: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        std::mem::take(&mut *seen.lock().unwrap())
    }

    fn edge_row(graph: u64, source: u64, target: u64, relation: &str) -> NewRow<GraphEdge> {
        NewRow::new()
            .set(GraphEdge::graph_id, graph)
            .set(GraphEdge::source_node_id, source)
            .set(GraphEdge::target_node_id, target)
            .set(GraphEdge::relation, relation.to_owned())
    }

    fn node_row(n: usize) -> NewRow<GraphNode> {
        NewRow::new()
            .set(GraphNode::key, format!("acme/app:src/bulk{n}.php"))
            .set(GraphNode::key_hash, format!("{n:064}"))
            .set(GraphNode::kind, "file".to_owned())
            .set(GraphNode::repo, "acme/app".to_owned())
    }

    fn reference_row(graph: u64, node: u64) -> NewRow<GraphReference> {
        NewRow::new()
            .set(GraphReference::graph_id, graph)
            .set(GraphReference::graph_node_id, node)
            .set(GraphReference::change, "added".to_owned())
    }

    #[laravel::test]
    async fn insert_all_stamps_the_workspace_and_writes_one_insert_per_500_rows(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let events = laravel::event::fake();
        let seen = record_statements();

        let mut inserts = Vec::new();
        let mut from = 0;
        for count in [1, 500, 501] {
            take(&seen);
            let written = ws_a.insert_all((from..from + count).map(node_row).collect()).await?;
            assert_eq!(written, count as u64);
            let statements = take(&seen);
            inserts.push(
                statements
                    .iter()
                    .filter(|statement| statement.starts_with("insert into `graph_nodes`"))
                    .count(),
            );
            from += count;
        }
        assert_eq!(inserts, [1, 1, 2], "one INSERT per 500 rows");

        let rows = ws_a.query::<GraphNode>().get().await?;
        assert_eq!(rows.len(), 1002);
        assert!(
            rows.iter().all(|row| row.workspace_id == a.workspace.id),
            "stamped by the door"
        );
        assert!(
            rows.iter()
                .all(|row| row.created_at.is_some() && row.updated_at.is_some()),
            "timestamps"
        );
        // A row naming B's workspace is stamped with A's all the same.
        ws_a.insert_all(vec![node_row(5000).set(GraphNode::workspace_id, b.workspace.id)])
            .await?;
        let stamped = ws_a
            .query::<GraphNode>()
            .filter(GraphNode::key.eq("acme/app:src/bulk5000.php"))
            .first()
            .await?;
        assert!(stamped.is_some(), "in A");
        events.assert_not_dispatched::<laravel::model::Created<GraphNode>>();
        Ok(())
    }

    /// A batch is refused whole, with the reference's violation and before any INSERT, when ANY row
    /// (here the last one, after rows that pass) points at B's node or graph, at a node id that
    /// names no row, or at a graph of a trashed owner; the same foreign id in several rows too.
    #[laravel::test]
    async fn insert_all_refuses_the_whole_batch_for_one_foreign_parent(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let (mine, theirs) = (world(&a).await?, world(&b).await?);
        let graph = mine.graphs[1].id;
        let [n0, n1] = [mine.nodes[0].id, mine.nodes[1].id];
        let seen = record_statements();
        let good = |relation: &str| edge_row(graph, n0, n1, relation);
        let foreign = |column, model| WorkspaceViolation::ForeignParent { column, model };

        let cases: Vec<(Vec<NewRow<GraphEdge>>, WorkspaceViolation)> = vec![
            (
                vec![
                    good("calls"),
                    good("uses"),
                    edge_row(graph, n0, theirs.nodes[0].id, "extends"),
                ],
                foreign("target_node_id", "GraphNode"),
            ),
            (
                vec![good("calls"), edge_row(graph, theirs.nodes[1].id, n1, "uses")],
                foreign("source_node_id", "GraphNode"),
            ),
            (
                vec![good("calls"), edge_row(theirs.graphs[0].id, n0, n1, "uses")],
                foreign("graph_id", "Graph"),
            ),
            (
                vec![good("calls"), edge_row(graph, n0, n1 + 100_000, "uses")],
                foreign("target_node_id", "GraphNode"),
            ),
            (
                vec![
                    edge_row(graph, theirs.nodes[0].id, n1, "calls"),
                    edge_row(graph, theirs.nodes[0].id, n1, "uses"),
                ],
                foreign("source_node_id", "GraphNode"),
            ),
        ];
        for (index, (rows, expected)) in cases.into_iter().enumerate() {
            take(&seen);
            let error = ws_a.insert_all(rows).await.unwrap_err();
            assert_eq!(violation(&error), &expected, "case {index}");
            let statements = take(&seen);
            assert!(
                !statements.iter().any(|statement| statement.starts_with("insert")),
                "case {index}: nothing inserted: {statements:#?}"
            );
        }
        assert_eq!(ws_a.query::<GraphEdge>().count().await?, 1, "only the world's edge");

        // A graph whose owner is trashed is still the workspace's (D81): its rows may be written.
        ws_a.trash(&a.issues[0]).await?;
        assert_eq!(ws_a.insert_all(vec![reference_row(mine.graphs[0].id, n1)]).await?, 1);
        Ok(())
    }

    /// Whatever the batch size, one read per declared reference column checks every distinct id of
    /// the batch (`graph_edges`: the graph and the two node columns).
    #[laravel::test]
    async fn insert_all_checks_each_reference_column_once(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        ws_a.insert_all((0..40).map(node_row).collect()).await?;
        let nodes = ws_a
            .query::<GraphNode>()
            .filter(GraphNode::key.like("acme/app:src/bulk%"))
            .pluck(GraphNode::id)
            .await?;
        assert_eq!(nodes.len(), 40);
        let seen = record_statements();

        let mut reads = Vec::new();
        for (graph, pairs) in [(mine.graphs[1].id, 1_usize), (mine.graphs[2].id, 600)] {
            let rows = (0..pairs)
                .map(|n| edge_row(graph, nodes[n % 40], nodes[(n / 40) % 40], "calls"))
                .collect::<Vec<_>>();
            take(&seen);
            ws_a.insert_all(rows).await?;
            let statements = take(&seen);
            let reads_of = |table: &str| {
                statements
                    .iter()
                    .filter(|statement| {
                        statement.starts_with("select") && statement.contains(&format!("from `{table}`"))
                    })
                    .count()
            };
            reads.push((reads_of("graphs"), reads_of("graph_nodes")));
        }
        assert_eq!(reads, [(1, 2), (1, 2)], "one read per reference column");
        assert_eq!(ws_a.query::<GraphEdge>().count().await?, 1 + 1 + 600);
        Ok(())
    }

    #[laravel::test]
    async fn insert_all_refuses_what_it_cannot_prove(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        let seen = record_statements();

        // Nothing to insert: no statement at all.
        take(&seen);
        assert_eq!(ws_a.insert_all(Vec::<NewRow<GraphEdge>>::new()).await?, 0);
        assert_eq!(take(&seen), Vec::<String>::new(), "no statement");

        // `CREATABLE = false`: refused before anything is read.
        let initiative = create!(Initiative::factory() { workspace_id: a.workspace.id }).await?;
        let error = ws_a
            .insert_all(vec![
                NewRow::new()
                    .set(InitiativeMember::initiative_id, initiative.id)
                    .set(InitiativeMember::user_id, a.user.id),
            ])
            .await
            .unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::NamedPathsOnly {
                model: "InitiativeMember"
            }
        );

        // A graph's workspace comes from its owner too, which no column check proves: refused.
        let error = ws_a
            .insert_all(vec![
                NewRow::new()
                    .set(Graph::owner_type, OWNER_ISSUE.to_owned())
                    .set(Graph::owner_id, a.issues[1].id)
                    .set(Graph::title, "t".to_owned())
                    .set(Graph::summary, "s".to_owned())
                    .set(Graph::stage, "planned".to_owned())
                    .set(Graph::repo, "r".to_owned())
                    .set(Graph::ref_, "main".to_owned()),
            ])
            .await
            .unwrap_err();
        assert!(error.to_string().contains("cannot prove"), "{error}");

        // The key is the database's.
        let row = || edge_row(mine.graphs[1].id, mine.nodes[0].id, mine.nodes[1].id, "calls");
        let error = ws_a
            .insert_all(vec![row().set(GraphEdge::id, 999_999)])
            .await
            .unwrap_err();
        assert!(error.to_string().contains("key"), "{error}");

        // Two rows the unique key refuses: the whole call rolls back.
        let error = ws_a.insert_all(vec![row(), row()]).await.unwrap_err();
        assert!(db::is_unique_violation(&error), "{error}");
        assert_eq!(ws_a.query::<GraphEdge>().count().await?, 1, "nothing of the batch");
        Ok(())
    }

    /// A member reference is checked for the whole batch too (`project_activities.actor_user_id`, a
    /// model owned through its project): one user who is not a member, in the last row, refuses all.
    #[laravel::test]
    async fn insert_all_checks_member_references_for_the_whole_batch(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let activity = |actor: u64| {
            NewRow::new()
                .set(ProjectActivity::project_id, project.id)
                .set(ProjectActivity::actor_user_id, Some(actor))
                .set(ProjectActivity::kind, "created".to_owned())
                .set(ProjectActivity::occurred_at, laravel::now().timestamp())
        };
        let error = ws_a
            .insert_all(vec![activity(a.user.id), activity(a.user.id), activity(b.user.id)])
            .await
            .unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::NotAMember {
                column: "actor_user_id"
            }
        );
        assert_eq!(ws_a.query::<ProjectActivity>().count().await?, 0);
        assert_eq!(
            ws_a.insert_all(vec![activity(a.user.id), activity(a.user.id)]).await?,
            2
        );
        // A parent under the trash: the batch is refused as a foreign one, nothing written.
        ws_a.trash(&project).await?;
        let error = ws_a.insert_all(vec![activity(a.user.id)]).await.unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::ForeignParent {
                column: "project_id",
                model: "Project"
            }
        );
        assert_eq!(ws_a.query_with_trashed::<ProjectActivity>().count().await?, 2);
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // count_by

    /// No filter of the caller's: an empty AND group.
    fn everything() -> db::Condition {
        db::all(Vec::<db::Condition>::new())
    }

    /// B's references to A's nodes (corrupt rows written behind the door's back) have the same group
    /// keys and are never counted; a caller's OR stays inside its own group.
    #[laravel::test]
    async fn count_by_counts_only_the_workspaces_rows(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let (mine, theirs) = (world(&a).await?, world(&b).await?);
        let (n0, n1) = (mine.nodes[0].id, mine.nodes[1].id);
        // n0: referenced by graphs 0 (the world's), 1 and 2; n1: by graph 1.
        ws_a.insert_all(vec![
            reference_row(mine.graphs[1].id, n0),
            reference_row(mine.graphs[2].id, n0),
            reference_row(mine.graphs[1].id, n1),
        ])
        .await?;
        for graph in &theirs.graphs {
            create!(GraphReference::factory() { graph_id: graph.id, graph_node_id: n1 }).await?;
        }

        let plain = ws_a
            .count_by(everything(), GraphReference::graph_node_id, None, None)
            .await?;
        assert_eq!(plain, [(Some(n0), 3), (Some(n1), 1)]);
        let distinct = ws_a
            .count_by(
                everything(),
                GraphReference::graph_node_id,
                Some(GraphReference::graph_id),
                Some(1),
            )
            .await?;
        assert_eq!(distinct, [(Some(n0), 3)]);
        let widened = ws_a
            .count_by(
                GraphReference::graph_node_id.eq(n0) | GraphReference::graph_node_id.eq(n1),
                GraphReference::graph_node_id,
                None,
                None,
            )
            .await?;
        assert_eq!(widened, [(Some(n0), 3), (Some(n1), 1)]);
        let edges = ws_a
            .count_by(everything(), GraphEdge::source_node_id, None, None)
            .await?;
        assert_eq!(edges, [(Some(n0), 1)]);
        Ok(())
    }

    #[laravel::test]
    async fn count_by_orders_and_cuts_in_sql(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        let child = create!(GraphNode::factory() {
            workspace_id: a.workspace.id,
            parent_node_id: Some(mine.nodes[1].id),
        })
        .await?;
        let seen = record_statements();
        take(&seen);
        let counted = ws_a
            .count_by(everything(), GraphNode::parent_node_id, Some(GraphNode::id), Some(5))
            .await?;
        // Two root nodes (no parent) first, then the one child: by count, then by group ascending.
        assert_eq!(counted, [(None, 2), (Some(mine.nodes[1].id), 1)]);
        let _ = child;
        let statements = take(&seen);
        let select = statements
            .iter()
            .find(|statement| statement.starts_with("select"))
            .expect("one select");
        assert!(select.contains("count(distinct `graph_nodes`.`id`)"), "{select}");
        assert!(select.contains("group by `graph_nodes`.`parent_node_id`"), "{select}");
        assert!(
            select.contains("order by count(distinct `graph_nodes`.`id`) desc, `graph_nodes`.`parent_node_id` asc"),
            "{select}"
        );
        assert!(select.contains(" limit "), "{select}");
        assert!(
            select.contains("`graph_nodes`.`workspace_id` ="),
            "the door's scope: {select}"
        );
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // attach_locked / sync_locked

    #[derive(Clone, Copy, Debug)]
    enum Mode {
        Locking,
        Locked,
    }

    /// `attach`, or `attach_locked` in a transaction that locks the owner first, as its callers must.
    async fn attach(ws: &CurrentWorkspace, mode: Mode, issue: &Issue, ids: &[u64]) -> laravel::Result<Vec<u64>> {
        match mode {
            Mode::Locking => {
                ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                    .attach(ids)
                    .await
            }
            Mode::Locked => {
                db::transaction(async |_| {
                    ws.lock(issue).await?;
                    ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                        .attach_locked(ids)
                        .await
                })
                .await
            }
        }
    }

    /// `sync`, or `sync_locked` likewise.
    async fn sync(ws: &CurrentWorkspace, mode: Mode, issue: &Issue, ids: &[u64]) -> laravel::Result<Synced> {
        match mode {
            Mode::Locking => {
                ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                    .sync(ids)
                    .await
            }
            Mode::Locked => {
                db::transaction(async |_| {
                    ws.lock(issue).await?;
                    ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                        .sync_locked(ids)
                        .await
                })
                .await
            }
        }
    }

    /// The cases of `pivot_attach_sync_and_detach_join_rows_of_the_workspace` and
    /// `pivot_refuses_a_row_of_another_workspace_at_either_end`, run through both reads on two
    /// issues: every answer and every resulting set is the same.
    #[laravel::test]
    async fn attach_locked_and_sync_locked_answer_like_attach_and_sync(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let [bug, ux, docs] = <[Label; 3]>::try_from(labels(&a, &["bug", "ux", "docs"]).await?).unwrap();
        let [foreign] = <[Label; 1]>::try_from(labels(&b, &["foreign"]).await?).unwrap();
        let events = laravel::event::fake();
        let mut outcomes = Vec::new();
        for (mode, issue) in [(Mode::Locking, &a.issues[0]), (Mode::Locked, &a.issues[1])] {
            let mut seen = vec![
                format!("{:?}", attach(&ws_a, mode, issue, &[bug.id, ux.id, bug.id]).await?),
                format!("{:?}", attach(&ws_a, mode, issue, &[bug.id]).await?),
                format!("{:?}", label_ids_of(&ws_a, issue).await?),
                format!("{:?}", sync(&ws_a, mode, issue, &[ux.id, docs.id]).await?),
                format!("{:?}", label_ids_of(&ws_a, issue).await?),
                format!("{:?}", sync(&ws_a, mode, issue, &[docs.id, docs.id]).await?),
            ];
            for ids in [vec![bug.id, foreign.id], vec![bug.id + 10_000]] {
                let error = attach(&ws_a, mode, issue, &ids).await.unwrap_err();
                seen.push(format!("{:?}", violation(&error)));
                let error = sync(&ws_a, mode, issue, &ids).await.unwrap_err();
                seen.push(format!("{:?}", violation(&error)));
            }
            seen.push(format!("{:?}", label_ids_of(&ws_a, issue).await?));
            seen.push(format!("{:?}", sync(&ws_a, mode, issue, &[]).await?));
            outcomes.push(seen);
        }
        assert_eq!(outcomes[0], outcomes[1]);
        assert_eq!(outcomes[1][0], format!("{:?}", [bug.id, ux.id]));
        events.assert_not_dispatched::<laravel::model::Created<IssueLabel>>();
        events.assert_not_dispatched::<laravel::model::Deleted<IssueLabel>>();
        Ok(())
    }

    /// Review m5: a pivot keyed by its user (`team_members`, the owner a member: the door locks the
    /// membership), through both reads: same answers, same rows, same refusals.
    #[laravel::test]
    async fn attach_locked_answers_like_attach_for_a_member_owner(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mut teams = Vec::new();
        for key in ["TWO", "THR", "FOU"] {
            teams.push(create!(Team::factory() { workspace: &a.workspace, key: key }).await?.id);
        }
        let outsider = User::factory().create().await?;
        let mut outcomes = Vec::new();
        let users = [User::factory().create().await?, User::factory().create().await?];
        for (mode, user) in [(Mode::Locking, &users[0]), (Mode::Locked, &users[1])] {
            super::support::join(&a.workspace, user, "member").await?;
            let teams_of = |user: u64| ws_a.pivot(TeamMember::user_id, user, TeamMember::team_id);
            let attach = async |ids: &[u64]| match mode {
                Mode::Locking => teams_of(user.id).attach(ids).await,
                Mode::Locked => db::transaction(async |_| teams_of(user.id).attach_locked(ids).await).await,
            };
            let sync = async |ids: &[u64]| match mode {
                Mode::Locking => teams_of(user.id).sync(ids).await,
                Mode::Locked => db::transaction(async |_| teams_of(user.id).sync_locked(ids).await).await,
            };
            let joined = async || -> laravel::Result<Vec<u64>> {
                let mut ids = ws_a
                    .query::<TeamMember>()
                    .filter(TeamMember::user_id.eq(user.id))
                    .pluck(TeamMember::team_id)
                    .await?;
                ids.sort_unstable();
                Ok(ids)
            };
            let mut seen = vec![
                format!("{:?}", attach(&[teams[0], teams[1], teams[0]]).await?),
                format!("{:?}", attach(&[teams[0]]).await?),
                format!("{:?}", joined().await?),
                format!("{:?}", sync(&[teams[1], teams[2]]).await?),
                format!("{:?}", joined().await?),
            ];
            seen.push(format!("{:?}", violation(&attach(&[b.team.id]).await.unwrap_err())));
            seen.push(format!("{:?}", violation(&sync(&[b.team.id]).await.unwrap_err())));
            seen.push(format!("{:?}", joined().await?));
            seen.push(format!("{:?}", sync(&[]).await?));
            outcomes.push(seen);
        }
        // Rows depend on the user only through the ids above, which both runs share.
        assert_eq!(outcomes[0], outcomes[1]);
        // A user who is not a member is refused as the owner by both.
        for locked in [false, true] {
            let pivot = ws_a.pivot(TeamMember::user_id, outsider.id, TeamMember::team_id);
            let error = if locked {
                db::transaction(async |_| pivot.attach_locked(&[teams[0]]).await).await
            } else {
                pivot.attach(&[teams[0]]).await
            }
            .unwrap_err();
            assert_eq!(violation(&error), &WorkspaceViolation::NotAMember { column: "user_id" });
        }
        Ok(())
    }

    /// The owner's join rows (`.. where issue_id in (<scope>) and issue_id = ?`) are read without
    /// `FOR UPDATE` (no gap lock on an owner with none); `attach` and `sync` keep their locking read.
    #[laravel::test]
    async fn attach_locked_reads_the_join_rows_without_locking(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let [bug] = <[Label; 1]>::try_from(labels(&a, &["bug"]).await?).unwrap();
        let seen = record_statements();
        let join_reads = |statements: Vec<String>| {
            statements
                .into_iter()
                .filter(|statement| {
                    statement.starts_with("select `issue_labels`")
                        && statement.contains("and `issue_labels`.`issue_id` = ?")
                })
                .collect::<Vec<_>>()
        };
        for (mode, issue) in [(Mode::Locked, &a.issues[0]), (Mode::Locking, &a.issues[1])] {
            take(&seen);
            attach(&ws_a, mode, issue, &[bug.id]).await?;
            let reads = join_reads(take(&seen));
            assert_eq!(reads.len(), 1, "{mode:?}: {reads:#?}");
            let locking = matches!(mode, Mode::Locking);
            assert_eq!(reads[0].contains("for update"), locking, "{mode:?}: {}", reads[0]);
            take(&seen);
            sync(&ws_a, mode, issue, &[]).await?;
            let reads = join_reads(take(&seen));
            assert_eq!(reads.len(), 1, "{mode:?} sync: {reads:#?}");
            assert_eq!(reads[0].contains("for update"), locking, "{mode:?} sync: {}", reads[0]);
        }
        Ok(())
    }

    #[laravel::test]
    async fn attach_locked_refuses_what_attach_refuses_and_a_caller_without_a_transaction(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let [own] = <[Label; 1]>::try_from(labels(&a, &["own"]).await?).unwrap();

        // Outside a transaction the caller holds no owner lock: refused.
        let pivot = ws_a.pivot(IssueLabel::issue_id, a.issues[0].id, IssueLabel::label_id);
        let error = pivot.attach_locked(&[own.id]).await.unwrap_err();
        assert!(error.to_string().contains("outside a transaction"), "{error}");
        let error = pivot.sync_locked(&[own.id]).await.unwrap_err();
        assert!(error.to_string().contains("outside a transaction"), "{error}");
        assert_eq!(label_ids_of(&ws_a, &a.issues[0]).await?, Vec::<u64>::new());

        // B's issue as the owner, and A's trashed issue.
        ws_a.trash(&a.issues[2]).await?;
        for owner in [b.issues[0].id, a.issues[2].id] {
            for attaching in [true, false] {
                let error = db::transaction(async |_| {
                    let pivot = ws_a.pivot(IssueLabel::issue_id, owner, IssueLabel::label_id);
                    if attaching {
                        pivot.attach_locked(&[own.id]).await.map(|_| ())
                    } else {
                        pivot.sync_locked(&[own.id]).await.map(|_| ())
                    }
                })
                .await
                .unwrap_err();
                assert!(
                    matches!(
                        violation(&error),
                        WorkspaceViolation::ForeignParent { column: "issue_id", .. }
                    ),
                    "{owner} {attaching}"
                );
            }
        }
        assert_eq!(label_ids_of(&ws_a, &a.issues[1]).await?, Vec::<u64>::new());

        // An owner whose lock statement holds a subquery (a label, owned through its team) could open
        // the read view before the lock is granted: refused.
        let error = db::transaction(async |_| {
            ws_a.pivot(IssueLabel::label_id, own.id, IssueLabel::issue_id)
                .attach_locked(&[a.issues[0].id])
                .await
        })
        .await
        .unwrap_err();
        assert!(error.to_string().contains("directly owned"), "{error}");

        // The join model's flags still hold.
        let initiative = create!(Initiative::factory() { workspace_id: a.workspace.id }).await?;
        let error = db::transaction(async |_| {
            ws_a.pivot(
                InitiativeMember::initiative_id,
                initiative.id,
                InitiativeMember::user_id,
            )
            .sync_locked(&[a.user.id])
            .await
        })
        .await
        .unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::NamedPathsOnly {
                model: "InitiativeMember"
            }
        );

        // A project's labels (the shape of `attach_label`): the project is directly owned.
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let attached = db::transaction(async |_| {
            ws_a.lock(&project).await?;
            ws_a.pivot(ProjectLabel::project_id, project.id, ProjectLabel::label_id)
                .attach_locked(&[own.id])
                .await
        })
        .await?;
        assert_eq!(attached, [own.id]);
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Graphs as polymorphic dependants

    fn graphs_left() -> WorkspaceViolation {
        WorkspaceViolation::PolymorphicDependants { table: "graphs" }
    }

    /// The issue (its graph), the project (its graph), the project again once its own graph is gone
    /// (its milestone's graph, reached through the cascade), and the milestone alone.
    #[laravel::test]
    async fn force_delete_refuses_an_owner_of_graphs(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        let error = ws_a.force_delete(&a.issues[0]).await.unwrap_err();
        assert_eq!(violation(&error), &graphs_left());
        let error = ws_a.force_delete(&mine.project).await.unwrap_err();
        assert_eq!(violation(&error), &graphs_left());
        lifecycle::delete_graphs(&ws_a, &[mine.graphs[1].id]).await?;
        let error = ws_a.force_delete(&mine.project).await.unwrap_err();
        assert_eq!(violation(&error), &graphs_left());
        let error = ws_a.force_delete(&mine.milestone).await.unwrap_err();
        assert_eq!(violation(&error), &graphs_left());
        assert!(ws_a.query::<Project>().find(mine.project.id).await?.is_some());
        assert!(ws_a.query::<Issue>().find(a.issues[0].id).await?.is_some());
        lifecycle::delete_graphs(&ws_a, &[mine.graphs[2].id]).await?;
        ws_a.force_delete(&mine.project).await?;
        Ok(())
    }

    /// `delete_graphs` takes the graph with its references and edges (the schema's cascade, judged by
    /// the door's walk) and keeps the nodes; it never reaches B's graphs.
    #[laravel::test]
    async fn delete_graphs_keeps_the_nodes(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let (_mine, theirs) = (world(&a).await?, world(&b).await?);
        let deleted = lifecycle::delete_graphs_of(&ws_a, GraphOwners::Issue(a.issues[0].id)).await?;
        assert_eq!(deleted, 1);
        assert!(ws_a.query::<GraphReference>().get().await?.is_empty());
        assert!(ws_a.query::<GraphEdge>().get().await?.is_empty());
        assert_eq!(ws_a.query::<GraphNode>().count().await?, 2, "nodes stay");
        assert_eq!(graph_ids(&ws_a).await?.len(), 2);
        let none = lifecycle::delete_graphs(&ws_a, &[theirs.graphs[0].id]).await?;
        assert_eq!(none, 0);
        assert_eq!(graph_ids(&b.door().await?).await?.len(), 3);
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Task 4.1 (review m1): `ws.force_delete_all`, and `delete_graphs` through it.

    /// The `(select list, predicate)` of each branch of a statement of point locks (Task 4.7 fix round
    /// 1, I3: `(select … where key = ? for update) union all (…)`), or of a plain statement.
    fn branches(statement: &str) -> Vec<(String, String)> {
        statement
            .split(" union all ")
            .map(|branch| {
                let branch = branch.trim_start_matches('(').trim_end_matches(')');
                let (select, predicate) = branch.split_once(" where ").unwrap_or((branch, ""));
                (select.to_owned(), predicate.to_owned())
            })
            .collect()
    }

    /// Whether `statement` (lower case) is a `verb` of `table` carrying the primary-key hint and naming
    /// the key alone in one `IN` list (Task 4.7 fix round 2: one write per chunk, kept on `PRIMARY`).
    fn hinted_write(statement: &str, verb: &str, table: &str) -> bool {
        let predicate = statement.split_once(" where ").map_or("", |(_, predicate)| predicate);
        statement.starts_with(verb)
            && statement.contains(&format!("/*+ index(`{table}` primary) */"))
            && predicate.starts_with("`id` in (")
            && !predicate.contains("`workspace_id`")
    }

    /// Whether every branch of `statement` names `key` alone with `= ?` (no scope column) and locks
    /// `for update` (each branch, not only the last; review 4.7 m2).
    fn point_by_key_alone(statement: &str, key: &str) -> bool {
        branches(statement).iter().all(|(_, predicate)| {
            predicate.starts_with(&format!("{key} = ?"))
                && predicate.ends_with(" for update")
                && !predicate.contains("`workspace_id`")
        })
    }

    /// A graph of A's issue `owner_id`, with a reference to `nodes[0]` and an edge between the two.
    async fn dressed_graph(fixture: &WsFixture, owner_id: u64, nodes: &[GraphNode; 2]) -> laravel::Result<Graph> {
        let graph = graph_of(fixture, OWNER_ISSUE, owner_id).await?;
        create!(GraphReference::factory() { graph_id: graph.id, graph_node_id: nodes[0].id }).await?;
        create!(GraphEdge::factory() {
            graph_id: graph.id,
            source_node_id: nodes[0].id,
            target_node_id: nodes[1].id,
        })
        .await?;
        Ok(graph)
    }

    /// Graphs per owner are unbounded (D70): deleting one graph or six runs the same statements (the
    /// `DELETE` one per chunk, kept on the primary key by its hint: Task 4.7 fix round 2).
    #[laravel::test]
    async fn delete_graphs_costs_the_same_statements_for_one_graph_or_many(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let theirs = world(&b).await?;
        let nodes = [node_of(&a).await?, node_of(&a).await?];
        dressed_graph(&a, a.issues[0].id, &nodes).await?;
        for _ in 0..6 {
            dressed_graph(&a, a.issues[1].id, &nodes).await?;
        }
        let seen = record_statements();
        let mut statements = Vec::new();
        for (issue, graphs) in [(a.issues[0].id, 1), (a.issues[1].id, 6)] {
            take(&seen);
            let deleted = lifecycle::delete_graphs_of(&ws_a, GraphOwners::Issue(issue)).await?;
            assert_eq!(deleted, graphs);
            statements.push(
                take(&seen)
                    .into_iter()
                    .filter(|statement| !statement.starts_with("begin "))
                    .collect::<Vec<_>>(),
            );
        }
        let deletes = |statements: &[String]| {
            statements
                .iter()
                .filter(|statement| hinted_write(statement, "delete", "graphs"))
                .count()
        };
        assert_eq!(
            (deletes(&statements[0]), deletes(&statements[1])),
            (1, 1),
            "one hinted delete per chunk"
        );
        assert_eq!(
            statements[0].len(),
            statements[1].len(),
            "one graph: {:#?}\nsix graphs: {:#?}",
            statements[0],
            statements[1]
        );
        assert!(graph_ids(&ws_a).await?.is_empty());
        assert!(ws_a.query::<GraphReference>().get().await?.is_empty());
        assert!(ws_a.query::<GraphEdge>().get().await?.is_empty());
        assert_eq!(ws_a.query::<GraphNode>().count().await?, 2, "nodes stay");
        let ws_b = b.door().await?;
        assert_eq!(graph_ids(&ws_b).await?.len(), 3, "B's graphs stay");
        assert_eq!(
            ws_b.query::<GraphReference>().pluck(GraphReference::id).await?,
            [theirs.reference.id]
        );
        assert_eq!(ws_b.query::<GraphEdge>().pluck(GraphEdge::id).await?, [theirs.edge.id]);
        Ok(())
    }

    /// Fix round 1 (review I1): the matching keys are read plainly; only the rows found are then locked,
    /// by key alone, and deleted by key alone (fix round 2, N3: with the filter MySQL served the lock
    /// from the owner index, with the scope from the workspace index; the plans are pinned by EXPLAIN
    /// in the real-server suite). An owner with no graph runs no locking statement at all (a locking
    /// range read there would gap-lock the graph owner index, which is not scoped by workspace).
    #[laravel::test]
    async fn force_delete_all_reads_plainly_then_locks_only_the_rows_found(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let nodes = [node_of(&a).await?, node_of(&a).await?];
        dressed_graph(&a, a.issues[0].id, &nodes).await?;
        dressed_graph(&a, a.issues[0].id, &nodes).await?;
        let seen = record_statements();

        take(&seen);
        let none = lifecycle::delete_graphs_of(&ws_a, GraphOwners::Issue(a.issues[1].id)).await?;
        assert_eq!(none, 0);
        let statements = take(&seen);
        let locking: Vec<&String> = statements.iter().filter(|s| s.contains("for update")).collect();
        assert!(locking.is_empty(), "no match, no lock: {statements:#?}");

        take(&seen);
        let two = lifecycle::delete_graphs_of(&ws_a, GraphOwners::Issue(a.issues[0].id)).await?;
        assert_eq!(two, 2);
        let statements = take(&seen)
            .into_iter()
            .filter(|statement| !statement.starts_with("begin "))
            .collect::<Vec<_>>();
        let on_graphs = |statement: &String| {
            statement.trim_start_matches('(').starts_with("select") && statement.contains("from `graphs`")
        };
        let first = statements.iter().position(on_graphs).expect("a read of graphs");
        assert!(
            !statements[first].contains("for update"),
            "the keys are read plainly: {statements:#?}"
        );
        let lock = statements
            .iter()
            .position(|statement| on_graphs(statement) && statement.contains("for update"))
            .expect("the rows found are locked");
        assert!(first < lock);
        // Fix round 2 (N3): by key alone, so only the primary key can serve it (any other predicate let
        // MySQL pick the owner index, then the workspace index); the delete likewise.
        // The predicate only: the select list may name other columns.
        // Task 4.7 fix round 1 (I3): point locks and point deletes, each branch `id = ?` alone.
        let by_key_alone = |statement: &String| {
            point_by_key_alone(statement, "`graphs`.`id`")
                && branches(statement)
                    .iter()
                    .all(|(_, predicate)| !predicate.contains("`owner_type`") && !predicate.contains("`owner_id`"))
        };
        assert!(by_key_alone(&statements[lock]), "the lock: {}", statements[lock]);
        assert_eq!(branches(&statements[lock]).len(), 2, "one point lock per graph");
        // Task 4.2 (review M1): the lock reads each row's current `workspace_id` too, to refuse a row
        // that left the workspace since the plain read (forced in the real-server suite).
        for (selected, _) in branches(&statements[lock]) {
            assert!(
                selected.contains("`graphs`.`id`") && selected.contains("`graphs`.`workspace_id`"),
                "the lock selects the key and the workspace: {}",
                statements[lock]
            );
        }
        let deletes: Vec<&String> = statements
            .iter()
            .filter(|statement| statement.starts_with("delete") && statement.contains("from `graphs`"))
            .collect();
        assert_eq!(deletes.len(), 1, "one delete per chunk: {deletes:#?}");
        assert!(
            hinted_write(deletes[0], "delete", "graphs")
                && !deletes[0].contains("`owner_type`")
                && !deletes[0].contains("`owner_id`"),
            "the delete: by key alone, on the primary key: {}",
            deletes[0]
        );
        Ok(())
    }

    /// Task 4.3 fix round 1 (review I4): `force_delete_owned_by` deletes the rows of one locked
    /// parent only, by key (point locks, at most 500 per statement, then one `DELETE` per chunk kept on
    /// the primary key by its hint: Task 4.7 fix rounds 1 and 2), with the foreign-key walk once per chunk;
    /// it refuses a model not owned through that parent, a call outside a transaction and a parent of
    /// another workspace, and deletes nothing then.
    #[laravel::test]
    async fn force_delete_owned_by_deletes_one_parents_rows_in_chunks(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let theirs = world(&b).await?;
        ws_a.insert_all((0..601).map(node_row).collect()).await?;
        let nodes = ws_a
            .query::<GraphNode>()
            .order_by(GraphNode::id)
            .pluck(GraphNode::id)
            .await?;
        let graph = graph_of(&a, OWNER_ISSUE, a.issues[0].id).await?;
        let other = graph_of(&a, OWNER_ISSUE, a.issues[1].id).await?;
        ws_a.insert_all(nodes.iter().map(|node| reference_row(graph.id, *node)).collect())
            .await?;
        ws_a.insert_all(vec![reference_row(other.id, nodes[0])]).await?;

        // Refusals first: nothing is deleted.
        let outside = ws_a
            .force_delete_owned_by::<GraphReference, Graph>(&graph, GraphReference::graph_id)
            .await;
        assert!(outside.is_err(), "outside a transaction");
        let not_through = db::transaction(async |_| {
            ws_a.force_delete_owned_by::<GraphEdge, GraphNode>(
                &ws_a.query::<GraphNode>().first().await?.unwrap(),
                GraphEdge::source_node_id,
            )
            .await
        })
        .await;
        assert!(
            not_through.is_err(),
            "an edge is owned through its graph, not through its source node"
        );
        let foreign = db::transaction(async |_| {
            ws_a.force_delete_owned_by::<GraphReference, Graph>(&theirs.graphs[0], GraphReference::graph_id)
                .await
        })
        .await;
        assert_eq!(violation(&foreign.unwrap_err()), &WorkspaceViolation::OutsideWorkspace);
        assert_eq!(ws_a.query::<GraphReference>().count().await?, 602);

        let seen = record_statements();
        take(&seen);
        let deleted = db::transaction(async |_| {
            ws_a.lock(&graph).await?;
            ws_a.force_delete_owned_by::<GraphReference, Graph>(&graph, GraphReference::graph_id)
                .await
        })
        .await?;
        let statements = take(&seen);
        assert_eq!(deleted, 601);
        let deletes: Vec<&String> = statements
            .iter()
            .filter(|statement| statement.starts_with("delete") && statement.contains("from `graph_references`"))
            .collect();
        // Task 4.7 fix round 2: one hinted delete per chunk, by key alone.
        assert_eq!(deletes.len(), 2, "601 keys, two chunks: {deletes:#?}");
        assert!(deletes.iter().all(
            |statement| hinted_write(statement, "delete", "graph_references") && !statement.contains("`graph_id`")
        ));
        assert_eq!(
            deletes
                .iter()
                .map(|delete| delete.matches('?').count())
                .collect::<Vec<_>>(),
            [500, 101]
        );
        let locks: Vec<&String> = statements
            .iter()
            .filter(|statement| statement.contains("from `graph_references`") && statement.contains("for update"))
            .collect();
        assert_eq!(locks.len(), 2, "601 keys, two chunks of point locks: {locks:#?}");
        assert_eq!(
            locks.iter().map(|lock| branches(lock).len()).collect::<Vec<_>>(),
            [500, 101]
        );
        assert_eq!(
            ws_a.query::<GraphReference>().pluck(GraphReference::graph_id).await?,
            [other.id],
            "the other graph's reference stays"
        );
        assert_eq!(ws_a.query::<GraphNode>().count().await?, 601, "nodes stay");
        let ws_b = b.door().await?;
        assert_eq!(
            ws_b.query::<GraphReference>().pluck(GraphReference::id).await?,
            [theirs.reference.id],
            "B's reference stays"
        );
        Ok(())
    }

    /// Task 4.3 fix round 1 (review I4): `touch_all` stamps a timestamp column and `updated_at` on the
    /// door's rows only (point locks per 500 keys, then one hinted update of them: Task 4.7 fix rounds
    /// 1 and 2), and refuses a frozen column.
    #[laravel::test]
    async fn touch_all_stamps_this_workspaces_rows_only(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = node_of(&a).await?;
        let theirs = node_of(&b).await?;
        let at: laravel::time::Timestamp = "2026-02-01T10:00:00Z".parse().unwrap();
        let refused = ws_a.touch_all::<GraphNode>(&[mine.id], GraphNode::created_at, at).await;
        assert_eq!(
            violation(&refused.unwrap_err()),
            &WorkspaceViolation::Immutable { column: "created_at" }
        );
        // A row of another workspace refuses the whole call (fail closed, review 4.3 fix 1 N1); a key
        // naming no row is skipped.
        let foreign = db::transaction(async |_| {
            ws_a.touch_all::<GraphNode>(&[mine.id, theirs.id], GraphNode::last_referenced_at, at)
                .await
        })
        .await;
        assert_eq!(violation(&foreign.unwrap_err()), &WorkspaceViolation::OutsideWorkspace);
        assert_ne!(
            GraphNode::query()
                .filter(GraphNode::id.eq(mine.id))
                .first()
                .await?
                .unwrap()
                .last_referenced_at,
            Some(at),
            "nothing touched on a refusal"
        );
        let seen = record_statements();
        take(&seen);
        let touched = ws_a
            .touch_all::<GraphNode>(&[9_999_999, mine.id], GraphNode::last_referenced_at, at)
            .await?;
        assert_eq!(touched, 1);
        // By key alone: the lock and the update name the key and no scope column.
        let statements: Vec<String> = take(&seen)
            .into_iter()
            .filter(|statement| statement.contains("`graph_nodes`"))
            .collect();
        let predicate = |statement: &String| statement.split_once(" where ").map_or("", |(_, p)| p).to_owned();
        assert_eq!(statements.len(), 2, "{statements:#?}");
        assert!(statements[0].starts_with("(select") && statements[0].contains("for update"));
        assert!(statements[1].starts_with("update"));
        // Point locks (one branch per key, the absent key included) and one hinted update of the rows
        // found (Task 4.7 fix rounds 1 and 2).
        assert_eq!(branches(&statements[0]).len(), 2);
        assert!(
            point_by_key_alone(&statements[0], "`graph_nodes`.`id`"),
            "{}",
            statements[0]
        );
        let update = predicate(&statements[1]);
        assert!(
            update == "`id` in (?)" && hinted_write(&statements[1], "update", "graph_nodes"),
            "by key alone, on the primary key: {}",
            statements[1]
        );
        let reread = |id| GraphNode::query().filter(GraphNode::id.eq(id)).first();
        let mine = reread(mine.id).await?.unwrap();
        assert_eq!((mine.last_referenced_at, mine.updated_at), (Some(at), Some(at)));
        let theirs_after = reread(theirs.id).await?.unwrap();
        assert_eq!(
            theirs_after.last_referenced_at, theirs.last_referenced_at,
            "B's node untouched"
        );
        Ok(())
    }

    /// Task 4.4 (review 4.3 fix 2 m2): `touch_all` locks and writes by key alone, so it cannot skip
    /// soft-deleted rows: a model with `DELETED_AT` is refused before any statement, a live row and a
    /// trashed one alike, and neither is written.
    #[laravel::test]
    async fn touch_all_refuses_a_soft_deleting_model(app: Application) -> laravel::Result<()> {
        use app::modules::projects::models::Project;
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let live = create!(Project::factory() { workspace: &a.workspace }).await?;
        let trashed = create!(Project::factory() { workspace: &a.workspace }).await?;
        ws_a.trash(&trashed).await?;
        let at: laravel::time::Timestamp = "2026-02-01T10:00:00Z".parse().unwrap();
        let seen = record_statements();
        take(&seen);
        let refused = db::transaction(async |_| {
            ws_a.touch_all::<Project>(&[live.id, trashed.id], Project::completed_at, at)
                .await
        })
        .await;
        assert!(refused.is_err(), "a soft-deleting model is refused");
        assert!(
            take(&seen).iter().all(|statement| !statement.contains("`projects`")),
            "refused before any statement"
        );
        for id in [live.id, trashed.id] {
            let row = Project::query().filter(Project::id.eq(id)).first().await?.unwrap();
            assert_eq!(row.completed_at, None, "nothing stamped");
        }
        Ok(())
    }

    /// Task 4.5 (review 4.4, carried m1): `lock_all` is `touch_all`'s lock without its write: inside a
    /// transaction only (outside, an error before any statement), the keys deduplicated and sorted
    /// ascending, 500 per statement, each key a point `FOR UPDATE` by key alone selecting `workspace_id`
    /// (`UNION ALL`ed: Task 4.7 fix round 1, I3); a row
    /// of another workspace refuses the whole call (fail closed); a key naming no row is skipped; no
    /// `UPDATE`, nothing written. Returns how many rows it locked.
    #[laravel::test]
    async fn lock_all_locks_this_workspaces_rows_by_key_alone_and_writes_nothing(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let theirs = node_of(&b).await?;
        let mut mine = Vec::new();
        for _ in 0..501 {
            mine.push(node_of(&a).await?);
        }
        let seen = record_statements();
        take(&seen);
        let outside = ws_a.lock_all::<GraphNode>(&[mine[0].id]).await;
        assert!(outside.is_err(), "outside a transaction it would lock nothing");
        assert!(
            take(&seen).iter().all(|statement| !statement.contains("`graph_nodes`")),
            "refused before any statement"
        );

        let foreign = db::transaction(async |_| ws_a.lock_all::<GraphNode>(&[mine[0].id, theirs.id]).await).await;
        assert_eq!(violation(&foreign.unwrap_err()), &WorkspaceViolation::OutsideWorkspace);

        // Descending, with a duplicate and an absent key: 503 distinct keys, two statements.
        let mut keys: Vec<u64> = mine.iter().rev().map(|node| node.id).collect();
        keys.push(mine[7].id);
        keys.push(9_999_999);
        take(&seen);
        let locked = db::transaction(async |_| ws_a.lock_all::<GraphNode>(&keys).await).await?;
        assert_eq!(locked, 501);
        let statements: Vec<String> = take(&seen)
            .into_iter()
            .filter(|statement| statement.contains("`graph_nodes`"))
            .collect();
        assert_eq!(statements.len(), 2, "{statements:#?}");
        let mut ascending: Vec<u64> = mine.iter().map(|node| node.id).collect();
        ascending.push(9_999_999);
        for (statement, chunk) in statements.iter().zip(ascending.chunks(500)) {
            // Task 4.7 fix round 1 (I3): one point lock per key, `UNION ALL`ed.
            assert!(
                statement.starts_with("(select") && statement.ends_with("for update)"),
                "{statement}"
            );
            for (select, _) in branches(statement) {
                assert!(
                    select.contains("`workspace_id`"),
                    "selects the row's workspace: {statement}"
                );
            }
            assert!(
                point_by_key_alone(statement, "`graph_nodes`.`id`"),
                "by key alone: {statement}"
            );
            assert_eq!(branches(statement).len(), chunk.len(), "{statement}");
            assert_eq!(statement.matches('?').count(), chunk.len(), "{statement}");
        }
        // The first statement binds the 500 smallest keys (ascending order across the sweep).
        assert!(statements[1].matches('?').count() == 2);
        for node in &mine[..3] {
            let row = GraphNode::query()
                .filter(GraphNode::id.eq(node.id))
                .first()
                .await?
                .unwrap();
            assert_eq!(
                (row.last_referenced_at, row.updated_at),
                (node.last_referenced_at, node.updated_at),
                "nothing written"
            );
        }
        Ok(())
    }

    /// `lock_all` refuses, before any statement, a soft-deleting model (a key-alone lock cannot skip a
    /// trashed row) and a model not owned by its own `workspace_id` (it locks by key alone).
    #[laravel::test]
    async fn lock_all_refuses_a_soft_deleting_or_a_parent_owned_model(app: Application) -> laravel::Result<()> {
        use app::modules::projects::models::Project;
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let graph = graph_of(&a, OWNER_ISSUE, a.issues[0].id).await?;
        let seen = record_statements();
        take(&seen);
        let refused = db::transaction(async |_| ws_a.lock_all::<Project>(&[project.id]).await).await;
        assert!(refused.is_err(), "a soft-deleting model is refused");
        let through_parent = db::transaction(async |_| ws_a.lock_all::<GraphReference>(&[graph.id]).await).await;
        assert!(through_parent.is_err(), "a model owned through its parent is refused");
        assert!(
            take(&seen)
                .iter()
                .all(|statement| !statement.contains("`projects`") && !statement.contains("`graph_references`")),
            "refused before any statement"
        );
        Ok(())
    }

    /// Fix round 1 (review I2): no statement binds more than 500 keys; 501 graphs of one owner all go,
    /// and nothing else does (A's graph of another owner, B's graphs).
    #[laravel::test]
    async fn force_delete_all_binds_at_most_500_keys_per_statement(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let theirs = world(&b).await?;
        let nodes = [node_of(&a).await?, node_of(&a).await?];
        let kept = dressed_graph(&a, a.issues[1].id, &nodes).await?;
        dressed_graph(&a, a.issues[0].id, &nodes).await?;
        for _ in 1..501 {
            graph_of(&a, OWNER_ISSUE, a.issues[0].id).await?;
        }
        let seen = record_statements();
        take(&seen);
        let deleted = lifecycle::delete_graphs_of(&ws_a, GraphOwners::Issue(a.issues[0].id)).await?;
        assert_eq!(deleted, 501);
        let statements = take(&seen);
        // The longest `IN (?, ?, ..)` list of any statement.
        let longest_list = |statement: &String| {
            statement
                .match_indices(" in (?")
                .map(|(at, _)| {
                    let list = &statement[at + 4..];
                    list[..list.find(')').unwrap_or(list.len())].matches('?').count()
                })
                .max()
                .unwrap_or(0)
        };
        let widest = statements.iter().map(longest_list).max().unwrap_or(0);
        assert_eq!(widest, 500, "the longest key list of a statement");
        assert_eq!(
            graph_ids(&ws_a).await?,
            [kept.id],
            "only the other owner's graph is left"
        );
        assert_eq!(ws_a.query::<GraphReference>().count().await?, 1);
        assert_eq!(ws_a.query::<GraphNode>().count().await?, 2, "nodes stay");
        let ws_b = b.door().await?;
        assert_eq!(graph_ids(&ws_b).await?.len(), 3, "B's graphs stay");
        assert_eq!(
            ws_b.query::<GraphReference>().pluck(GraphReference::id).await?,
            [theirs.reference.id]
        );
        Ok(())
    }

    /// Task 4.2 (review M2 of Task 4.1): `delete_graphs` takes ids, at most `MAX_GRAPH_IDS` of them;
    /// past the cap it refuses before any statement and nothing is deleted.
    #[laravel::test]
    async fn delete_graphs_takes_at_most_100_ids_and_deletes_nothing_past_them(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let graph = graph_of(&a, OWNER_ISSUE, a.issues[0].id).await?;
        let absent = |count: u64| (0..count).map(|n| 9_000_000 + n);
        let too_many: Vec<u64> = std::iter::once(graph.id).chain(absent(100)).collect();
        assert_eq!(too_many.len(), MAX_GRAPH_IDS + 1);
        let refused = lifecycle::delete_graphs(&ws_a, &too_many).await;
        assert!(refused.is_err(), "{refused:?}");
        assert_eq!(graph_ids(&ws_a).await?, [graph.id], "nothing deleted past the cap");
        let at_cap: Vec<u64> = std::iter::once(graph.id).chain(absent(99)).collect();
        assert_eq!(lifecycle::delete_graphs(&ws_a, &at_cap).await?, 1);
        assert_eq!(lifecycle::delete_graphs(&ws_a, &[]).await?, 0);
        Ok(())
    }

    /// Task 4.2 (review M2 of Task 4.1): `force_delete_all` checks its filter by the plain read only,
    /// so every graph delete path filters by the key and `IMMUTABLE` columns alone: a row that matched
    /// at the read still matches at the lock. Each path's plain read of `graphs` names no other column
    /// of `graphs`, nor of the tables its subquery reads, in its predicate.
    #[laravel::test]
    async fn graph_deletes_filter_by_the_key_and_immutable_columns_only(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let mine = world(&a).await?;
        let allowed = |table: &str| -> Vec<&'static str> {
            match table {
                "graphs" => [Graph::id.name(), Graph::workspace_id.name()]
                    .into_iter()
                    .chain(<Graph as WorkspaceOwned>::IMMUTABLE.iter().copied())
                    .collect(),
                "project_milestones" => std::iter::once(ProjectMilestone::id.name())
                    .chain(<ProjectMilestone as WorkspaceOwned>::IMMUTABLE.iter().copied())
                    .collect(),
                // The milestone's scope: its project's key and workspace (frozen by the door).
                "projects" => vec![Project::id.name(), Project::workspace_id.name()],
                _ => Vec::new(),
            }
        };
        let seen = record_statements();
        let mut runs = Vec::new();
        take(&seen);
        lifecycle::delete_graphs(&ws_a, &[mine.graphs[0].id]).await?;
        runs.push(("ids", take(&seen)));
        lifecycle::delete_graphs_of(&ws_a, GraphOwners::Issue(a.issues[0].id)).await?;
        runs.push(("issue", take(&seen)));
        lifecycle::delete_graphs_of(&ws_a, GraphOwners::Project(mine.project.id)).await?;
        runs.push(("project", take(&seen)));
        lifecycle::delete_graphs_of(&ws_a, GraphOwners::MilestonesOfProject(mine.project.id)).await?;
        runs.push(("milestones", take(&seen)));
        let mut checked = 0;
        for (path, statements) in runs {
            let read = statements
                .iter()
                .find(|statement| statement.starts_with("select") && statement.contains("from `graphs`"))
                .unwrap_or_else(|| panic!("{path}: the plain read of graphs: {statements:#?}"));
            assert!(!read.contains("for update"), "{path}: {read}");
            let predicate = read.split_once(" where ").map_or("", |(_, predicate)| predicate);
            for table in ["graphs", "project_milestones", "projects"] {
                let prefix = format!("`{table}`.`");
                for (at, _) in predicate.match_indices(&prefix) {
                    let rest = &predicate[at + prefix.len()..];
                    let column = &rest[..rest.find('`').unwrap_or(rest.len())];
                    assert!(
                        allowed(table).contains(&column),
                        "{path}: the read filters on {table}.{column}, which may change: {read}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked >= 8, "the predicates were read ({checked} columns)");
        Ok(())
    }

    /// Task 4.2 (review n2), a PIN, not a guarantee: `ws.create` cannot tell which columns a draft sets
    /// (the framework keeps a create builder's values private; `insert_all` takes `NewRow` for that
    /// reason), so a drafted key is honoured. No caller in `src/` drafts one (checked in Task 4.2). A key
    /// naming another workspace's row is still refused by the primary key itself, and
    /// `force_delete_all` no longer depends on keys never being reused (review M1).
    #[laravel::test]
    async fn create_honours_a_drafted_key_pin(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        let theirs = world(&b).await?;
        let draft = |id: u64| {
            Graph::create()
                .id(id)
                .owner_type(OWNER_ISSUE)
                .owner_id(a.issues[0].id)
                .title(format!("drafted {id}"))
                .summary("s")
                .stage("planned")
                .repo("acme/app")
                .ref_("main")
        };
        let chosen = ws_a.create(draft(8_000_000)).await?;
        assert_eq!(chosen.id, 8_000_000, "the drafted key is kept");
        assert!(
            ws_a.create(draft(theirs.graphs[0].id)).await.is_err(),
            "B's key is taken"
        );
        assert_eq!(graph_ids(&ws_b).await?.len(), 3, "B's graphs stay");
        Ok(())
    }

    /// A never deletes B's rows: a filter naming B's graph answers like one naming no graph (0, nothing
    /// written), and a filter matching every graph of the database deletes A's alone.
    #[laravel::test]
    async fn force_delete_all_never_reaches_another_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        let (_mine, theirs) = (world(&a).await?, world(&b).await?);
        let foreign = ws_a.force_delete_all::<Graph>(Graph::id.eq(theirs.graphs[0].id)).await;
        let absent = ws_a.force_delete_all::<Graph>(Graph::id.eq(9_999_999)).await;
        assert_eq!((foreign.ok(), absent.ok()), (Some(0), Some(0)), "the same answer");
        assert_eq!(graph_ids(&ws_b).await?.len(), 3);

        assert_eq!(ws_a.force_delete_all::<Graph>(Graph::id.gt(0)).await?, 3);
        assert!(graph_ids(&ws_a).await?.is_empty());
        assert!(ws_a.query::<GraphReference>().get().await?.is_empty());
        let mut expected = theirs.graphs.iter().map(|graph| graph.id).collect::<Vec<_>>();
        expected.sort_unstable();
        assert_eq!(graph_ids(&ws_b).await?, expected, "B's graphs stay");
        assert_eq!(
            ws_b.query::<GraphReference>().pluck(GraphReference::id).await?,
            [theirs.reference.id]
        );
        assert_eq!(ws_b.query::<GraphEdge>().pluck(GraphEdge::id).await?, [theirs.edge.id]);
        assert_eq!(ws_b.query::<GraphNode>().count().await?, 2);
        Ok(())
    }

    /// The walk is `force_delete`'s, over every matching key: one dependant of another workspace, or
    /// one project still owning a graph, refuses the whole call and nothing is deleted. A model owned
    /// through a parent is refused before any statement (fix round 2: the lock and the delete go by key
    /// alone, which is sound only for a row whose own `workspace_id` the door freezes).
    #[laravel::test]
    async fn force_delete_all_refuses_what_force_delete_refuses_and_deletes_nothing(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let first = create!(Project::factory() { workspace: &a.workspace }).await?;
        let second = create!(Project::factory() { workspace: &a.workspace }).await?;
        let both = || Project::id.is_in(vec![first.id, second.id]);
        let projects = || async { ws_a.query_with_trashed::<Project>().filter(both()).count().await };
        let b_issue = b.issues[0].id;
        db::query!("UPDATE issues SET project_id = {second.id} WHERE id = {b_issue}")
            .statement()
            .await?;
        let error = ws_a.force_delete_all::<Project>(both()).await.unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        assert_eq!(projects().await?, 2);
        db::query!("UPDATE issues SET project_id = NULL WHERE id = {b_issue}")
            .statement()
            .await?;

        let graph = graph_of(&a, OWNER_PROJECT, first.id).await?;
        let error = ws_a.force_delete_all::<Project>(both()).await.unwrap_err();
        assert_eq!(violation(&error), &graphs_left());
        assert_eq!(projects().await?, 2);

        lifecycle::delete_graphs(&ws_a, &[graph.id]).await?;
        let deleted = ws_a.force_delete_all::<Project>(both()).await?;
        assert_eq!((deleted, projects().await?), (2, 0));

        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        create!(ProjectMilestone::factory() { project_id: project.id }).await?;
        let error = ws_a
            .force_delete_all::<ProjectMilestone>(ProjectMilestone::project_id.eq(project.id))
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("must be owned by its own workspace_id"),
            "{error}"
        );
        assert_eq!(
            ws_a.query::<ProjectMilestone>()
                .filter(ProjectMilestone::project_id.eq(project.id))
                .count()
                .await?,
            1
        );

        let error = ws_a
            .force_delete_all::<app::modules::workspaces::models::WorkspaceMember>(
                app::modules::workspaces::models::WorkspaceMember::user_id.eq(a.user.id),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(violation(&error), WorkspaceViolation::NamedPathsOnly { .. }),
            "{error}"
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Phase 5, task 0: the GitHub and Telegram models. Rows are written with factories or raw SQL (the
// corrupted ones), outside the door, as a bug or a bad import would leave them.

/// An installation of `workspace_id`.
async fn installation(workspace_id: u64) -> laravel::Result<app::modules::github::models::GithubInstallation> {
    use app::modules::github::models::GithubInstallation;
    create!(GithubInstallation::factory() { workspace_id: workspace_id }).await
}

/// A legacy pull request link of `issue_id` under `installation_id`, whatever their workspaces.
async fn linked_pull_request(
    issue_id: u64,
    installation_id: u64,
) -> laravel::Result<app::modules::github::models::GithubLinkedPullRequest> {
    use app::modules::github::models::GithubLinkedPullRequest;
    create!(GithubLinkedPullRequest::factory() {
        issue_id: issue_id,
        installation_id: installation_id,
    })
    .await
}

mod phase_5_models {
    use app::core::workspace::{CurrentWorkspace, NewRow, WorkspaceOwned, WorkspaceViolation};
    use app::modules::github::models::{
        GithubBranch, GithubInstallation, GithubLink, GithubLinkedPullRequest, GithubPullRequest, GithubRepo,
        GithubWebhookEvent, LINKABLE_ISSUE, LINKABLE_PROJECT, SOURCE_BRANCH, SOURCE_PULL_REQUEST,
    };
    use app::modules::projects::models::Project;
    use app::modules::telegram::models::{TelegramBatch, TelegramPendingEvent};
    use laravel::model::{Model, create};
    use laravel::testing::prelude::*;

    use super::support::{WsFixture, two_workspaces};
    use super::{installation, linked_pull_request, violation};

    /// One workspace's GitHub rows: an installation, a repository, a branch, a pull request of that
    /// branch, a legacy link of its first issue, a delivery, and a project.
    struct Github {
        installation: GithubInstallation,
        repo: GithubRepo,
        branch: GithubBranch,
        pull: GithubPullRequest,
        linked: GithubLinkedPullRequest,
        event: GithubWebhookEvent,
        project: Project,
    }

    async fn github(fixture: &WsFixture) -> laravel::Result<Github> {
        let installation = installation(fixture.workspace.id).await?;
        let repo = create!(GithubRepo::factory() { installation_id: installation.id }).await?;
        let branch = create!(GithubBranch::factory() { repo_id: repo.id }).await?;
        let pull = create!(GithubPullRequest::factory() {
            repo_id: repo.id,
            head_branch_id: branch.id,
        })
        .await?;
        let linked = linked_pull_request(fixture.issues[0].id, installation.id).await?;
        let event = create!(GithubWebhookEvent::factory() { installation_id: installation.id }).await?;
        let project = create!(Project::factory() { workspace: &fixture.workspace }).await?;
        Ok(Github {
            installation,
            repo,
            branch,
            pull,
            linked,
            event,
            project,
        })
    }

    /// A link written as given, whatever its ends.
    async fn link(source: (&str, u64), linkable: (&str, u64)) -> laravel::Result<GithubLink> {
        create!(GithubLink::factory() {
            source_type: source.0,
            source_id: source.1,
            linkable_type: linkable.0,
            linkable_id: linkable.1,
        })
        .await
    }

    /// Whether the door sees the row `id` of `M`.
    async fn sees<M: WorkspaceOwned + Model<Key = u64>>(door: &CurrentWorkspace, id: u64) -> laravel::Result<bool> {
        door.query::<M>().filter(M::META.key.eq(id)).exists().await
    }

    /// The row is invisible to both doors (with trashed rows too), as a key that names no row, and a
    /// force delete of it through either refuses as one of a missing row does (`OutsideWorkspace`:
    /// the door's locking read finds nothing either way); the row stays.
    async fn unreachable<M>(doors: [&CurrentWorkspace; 2], row: &M) -> laravel::Result<()>
    where
        M: WorkspaceOwned + Model<Key = u64>,
    {
        let id = *M::META.key.get(row);
        for door in doors {
            assert!(!sees::<M>(door, u64::MAX).await?);
            assert!(!sees::<M>(door, id).await?, "{} #{id} is visible", M::META.name);
            assert!(
                !door
                    .query_with_trashed::<M>()
                    .filter(M::META.key.eq(id))
                    .exists()
                    .await?,
                "{} #{id} is visible with trashed rows",
                M::META.name
            );
            let corrupt = door.force_delete(row).await.unwrap_err();
            assert_eq!(violation(&corrupt), &WorkspaceViolation::OutsideWorkspace);
        }
        assert!(
            laravel::db::table(M::META.table)
                .filter(M::META.key.eq(id))
                .exists()
                .await?,
            "{} #{id} was deleted",
            M::META.name
        );
        Ok(())
    }

    /// Each GitHub row is in the workspace of its installation: B's chain is B's alone.
    #[laravel::test]
    async fn github_rows_belong_to_their_installations_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        let theirs = github(&b).await?;

        assert!(sees::<GithubInstallation>(&ws_b, theirs.installation.id).await?);
        assert!(sees::<GithubRepo>(&ws_b, theirs.repo.id).await?);
        assert!(sees::<GithubBranch>(&ws_b, theirs.branch.id).await?);
        assert!(sees::<GithubPullRequest>(&ws_b, theirs.pull.id).await?);
        assert!(sees::<GithubLinkedPullRequest>(&ws_b, theirs.linked.id).await?);
        assert!(sees::<GithubWebhookEvent>(&ws_b, theirs.event.id).await?);

        unreachable([&ws_a, &ws_a], &theirs.installation).await?;
        unreachable([&ws_a, &ws_a], &theirs.repo).await?;
        unreachable([&ws_a, &ws_a], &theirs.branch).await?;
        unreachable([&ws_a, &ws_a], &theirs.pull).await?;
        unreachable([&ws_a, &ws_a], &theirs.linked).await?;
        unreachable([&ws_a, &ws_a], &theirs.event).await?;

        // A trashed branch is hidden like any soft-deleted row.
        ws_b.trash(&theirs.branch).await?;
        assert!(!sees::<GithubBranch>(&ws_b, theirs.branch.id).await?);
        Ok(())
    }

    /// The door writes GitHub and Telegram rows only under parents of its own workspace.
    #[laravel::test]
    async fn the_door_creates_github_rows_only_under_its_own_parents(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let theirs = github(&b).await?;
        let batch = create!(TelegramBatch::factory() { workspace_id: b.workspace.id }).await?;
        let foreign_installation = WorkspaceViolation::ForeignParent {
            column: "installation_id",
            model: "GithubInstallation",
        };

        let repo = ws_a
            .create(
                GithubRepo::create()
                    .installation_id(theirs.installation.id)
                    .github_id(1_u64)
                    .full_name("acme/stolen"),
            )
            .await
            .unwrap_err();
        assert_eq!(violation(&repo), &foreign_installation);
        let linked = ws_a
            .create(
                GithubLinkedPullRequest::create()
                    .issue_id(a.issues[0].id)
                    .installation_id(theirs.installation.id)
                    .pr_number(1_u32)
                    .pr_title("Stolen")
                    .pr_url("https://github.com/acme/app/pull/1")
                    .branch_name("main"),
            )
            .await
            .unwrap_err();
        assert_eq!(violation(&linked), &foreign_installation);
        let pending = ws_a
            .create(TelegramPendingEvent::create().telegram_batch_id(batch.id).html("x"))
            .await
            .unwrap_err();
        assert_eq!(
            violation(&pending),
            &WorkspaceViolation::ForeignParent {
                column: "telegram_batch_id",
                model: "TelegramBatch"
            }
        );
        app.assert_database_missing("github_repos", json!({ "full_name": "acme/stolen" }))
            .await;
        app.assert_database_missing("github_linked_pull_requests", json!({ "pr_title": "Stolen" }))
            .await;

        // Under its own parents it writes, and the workspace comes from the door.
        let own = ws_a
            .create(GithubInstallation::create().installation_id("42").account_login("acme"))
            .await?;
        assert_eq!(own.workspace_id, a.workspace.id);
        let linked = ws_a
            .create(
                GithubLinkedPullRequest::create()
                    .issue_id(a.issues[0].id)
                    .installation_id(own.id)
                    .pr_number(1_u32)
                    .pr_title("Ours")
                    .pr_url("https://github.com/acme/app/pull/1")
                    .branch_name("main"),
            )
            .await?;
        assert!(sees::<GithubLinkedPullRequest>(&ws_a, linked.id).await?);
        Ok(())
    }

    /// Isolation rule 12: a legacy link whose issue and installation are in different workspaces
    /// is neither workspace's row.
    #[laravel::test]
    async fn a_linked_pull_request_whose_owners_disagree_is_unreachable(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        let theirs = github(&b).await?;

        let corrupt = linked_pull_request(a.issues[1].id, theirs.installation.id).await?;

        unreachable([&ws_a, &ws_b], &corrupt).await
    }

    /// Isolation rule 12 for `github_links`: both ends must be in the workspace, and of a type the
    /// door knows. Every corrupt link is unreachable; the sound ones are visible to their workspace.
    #[laravel::test]
    async fn a_github_link_is_the_workspaces_only_when_both_ends_are(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        let (ours, theirs) = (github(&a).await?, github(&b).await?);

        let issue_branch = link((SOURCE_BRANCH, ours.branch.id), (LINKABLE_ISSUE, a.issues[0].id)).await?;
        let project_pull = link((SOURCE_PULL_REQUEST, ours.pull.id), (LINKABLE_PROJECT, ours.project.id)).await?;
        assert!(sees::<GithubLink>(&ws_a, issue_branch.id).await?);
        assert!(sees::<GithubLink>(&ws_a, project_pull.id).await?);
        assert!(!sees::<GithubLink>(&ws_b, issue_branch.id).await?);

        let corrupt = [
            // The linkable is another workspace's.
            link((SOURCE_BRANCH, ours.branch.id), (LINKABLE_ISSUE, b.issues[0].id)).await?,
            link((SOURCE_BRANCH, ours.branch.id), (LINKABLE_PROJECT, theirs.project.id)).await?,
            // The source is another workspace's.
            link((SOURCE_BRANCH, theirs.branch.id), (LINKABLE_ISSUE, a.issues[1].id)).await?,
            link(
                (SOURCE_PULL_REQUEST, theirs.pull.id),
                (LINKABLE_PROJECT, ours.project.id),
            )
            .await?,
            // A type the door does not know, at either end (a milestone, a commit, a padded name).
            link(
                (SOURCE_BRANCH, ours.branch.id),
                (r"App\Modules\Projects\Models\ProjectMilestone", 1),
            )
            .await?,
            link(("commit", ours.branch.id), (LINKABLE_ISSUE, a.issues[2].id)).await?,
            link((" branch", ours.branch.id), (LINKABLE_PROJECT, ours.project.id)).await?,
            // A known type in another case with a foreign end is still foreign.
            link(("Branch", theirs.branch.id), (LINKABLE_PROJECT, ours.project.id)).await?,
        ];
        for row in &corrupt {
            unreachable([&ws_a, &ws_b], row).await?;
        }

        // Types compare by the column's collation (case-insensitive), as PHP's queries compare them
        // and as for graphs, plans and media: a cased variant whose two ends are both the
        // workspace's is its row (PHP's `morphTo` loads the class, whose names PHP compares without
        // case; its `source()` `match` would not find a `Branch` source).
        let cased = link(
            ("Branch", ours.branch.id),
            (r"app\modules\issues\models\issue", a.issues[2].id),
        )
        .await?;
        assert!(sees::<GithubLink>(&ws_a, cased.id).await?);
        assert!(!sees::<GithubLink>(&ws_b, cased.id).await?);
        // The collation is also PAD SPACE: a trailing space compares equal (a leading one does not,
        // above), so a `branch ` link whose two ends are the workspace's is its row too (review m7;
        // pinned, not a bug: both ends are still checked under the type that matched).
        let padded = link(("branch ", ours.branch.id), (LINKABLE_PROJECT, ours.project.id)).await?;
        assert!(sees::<GithubLink>(&ws_a, padded.id).await?);
        assert!(!sees::<GithubLink>(&ws_b, padded.id).await?);
        Ok(())
    }

    /// `ws.create` of a link checks both ends and the linker (review m4): a foreign source, a
    /// foreign linkable and an unknown type are `OutsideWorkspace` (the read-back finds no row), a
    /// linker who is not a member is `NotAMember`; nothing stays. A sound link is created.
    #[laravel::test]
    async fn the_door_creates_a_github_link_only_between_its_own_rows(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let (ours, theirs) = (github(&a).await?, github(&b).await?);
        let draft = |source: (&str, u64), linkable: (&str, u64)| {
            GithubLink::create()
                .source_type(source.0)
                .source_id(source.1)
                .linkable_type(linkable.0)
                .linkable_id(linkable.1)
                .auto(false)
        };

        for (what, source, linkable) in [
            (
                "foreign source",
                (SOURCE_BRANCH, theirs.branch.id),
                (LINKABLE_ISSUE, a.issues[0].id),
            ),
            (
                "foreign linkable",
                (SOURCE_BRANCH, ours.branch.id),
                (LINKABLE_PROJECT, theirs.project.id),
            ),
            (
                "unknown source type",
                ("commit", ours.branch.id),
                (LINKABLE_ISSUE, a.issues[0].id),
            ),
            (
                "unknown linkable type",
                (SOURCE_PULL_REQUEST, ours.pull.id),
                (r"App\Modules\Projects\Models\ProjectMilestone", 1),
            ),
        ] {
            let error = ws_a.create(draft(source, linkable)).await.unwrap_err();
            assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace, "{what}");
        }
        let error = ws_a
            .create(
                draft((SOURCE_BRANCH, ours.branch.id), (LINKABLE_ISSUE, a.issues[0].id)).linked_by_user_id(b.user.id),
            )
            .await
            .unwrap_err();
        assert_eq!(
            violation(&error),
            &WorkspaceViolation::NotAMember {
                column: "linked_by_user_id"
            }
        );
        assert_eq!(laravel::db::table("github_links").count().await?, 0, "nothing stays");

        let sound = ws_a
            .create(
                draft((SOURCE_BRANCH, ours.branch.id), (LINKABLE_ISSUE, a.issues[0].id)).linked_by_user_id(a.user.id),
            )
            .await?;
        assert!(sees::<GithubLink>(&ws_a, sound.id).await?);
        Ok(())
    }

    /// A delivery of an installation no workspace has belongs to no workspace: never read, never
    /// written, never deleted through the door, and `insert_all` refuses the model outright.
    #[laravel::test]
    async fn a_webhook_delivery_without_installation_belongs_to_no_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        github(&a).await?;

        let orphan = create!(GithubWebhookEvent::factory() {}).await?;
        assert_eq!(orphan.installation_id, None);
        unreachable([&ws_a, &ws_b], &orphan).await?;

        let error = ws_a
            .create(
                GithubWebhookEvent::create()
                    .delivery_id("forged")
                    .event_type("ping")
                    .payload(json!({}))
                    .received_at(laravel::now()),
            )
            .await
            .unwrap_err();
        assert_eq!(violation(&error), &WorkspaceViolation::OutsideWorkspace);
        app.assert_database_missing("github_webhook_events", json!({ "delivery_id": "forged" }))
            .await;

        let refused = ws_a
            .insert_all(vec![
                NewRow::<GithubWebhookEvent>::new()
                    .set(GithubWebhookEvent::delivery_id, "batched".to_owned())
                    .set(GithubWebhookEvent::event_type, "ping".to_owned())
                    .set(GithubWebhookEvent::payload, json!({}))
                    .set(GithubWebhookEvent::received_at, laravel::now().timestamp()),
            ])
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("insert_all cannot prove"), "{refused}");
        app.assert_database_missing("github_webhook_events", json!({ "delivery_id": "batched" }))
            .await;
        Ok(())
    }

    /// `github_links` has no foreign key, so no `ON DELETE` reaches it: the door does not ignore it
    /// but refuses to force delete an issue, a project, a branch or a pull request that a link still
    /// names, of any workspace (as for plans, media and graphs). Deleting the links first is the
    /// caller's job (Task 5.10); until then these deletes fail closed.
    #[laravel::test]
    async fn force_delete_refuses_while_github_links_name_the_row(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let (ours, theirs) = (github(&a).await?, github(&b).await?);
        let refused = WorkspaceViolation::PolymorphicDependants { table: "github_links" };

        link((SOURCE_BRANCH, ours.branch.id), (LINKABLE_ISSUE, a.issues[1].id)).await?;
        let error = ws_a.force_delete(&a.issues[1]).await.unwrap_err();
        assert_eq!(violation(&error), &refused);
        let error = ws_a.force_delete(&ours.branch).await.unwrap_err();
        assert_eq!(violation(&error), &refused);

        link((SOURCE_PULL_REQUEST, ours.pull.id), (LINKABLE_PROJECT, ours.project.id)).await?;
        let error = ws_a.force_delete(&ours.project).await.unwrap_err();
        assert_eq!(violation(&error), &refused);
        let error = ws_a.force_delete(&ours.pull).await.unwrap_err();
        assert_eq!(violation(&error), &refused);

        // A corrupt link of another workspace's branch naming A's issue refuses too.
        link((SOURCE_BRANCH, theirs.branch.id), (LINKABLE_ISSUE, a.issues[2].id)).await?;
        let error = ws_a.force_delete(&a.issues[2]).await.unwrap_err();
        assert_eq!(violation(&error), &refused);

        app.assert_database_has("issues", json!({ "id": a.issues[1].id })).await;
        app.assert_database_has("projects", json!({ "id": ours.project.id }))
            .await;
        app.assert_database_has("github_pull_requests", json!({ "id": ours.pull.id }))
            .await;
        Ok(())
    }

    /// An installation's force delete cascades through its repositories, branches, pull requests
    /// and legacy links, and nulls its deliveries, all judged as the workspace's own.
    #[laravel::test]
    async fn force_delete_of_an_installation_follows_the_schema_inside_the_workspace(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let ws_a = a.door().await?;
        let ours = github(&a).await?;

        ws_a.force_delete(&ours.installation).await?;

        app.assert_database_missing("github_repos", json!({ "id": ours.repo.id }))
            .await;
        app.assert_database_missing("github_branches", json!({ "id": ours.branch.id }))
            .await;
        app.assert_database_missing("github_pull_requests", json!({ "id": ours.pull.id }))
            .await;
        app.assert_database_missing("github_linked_pull_requests", json!({ "id": ours.linked.id }))
            .await;
        app.assert_database_has(
            "github_webhook_events",
            json!({ "id": ours.event.id, "installation_id": null }),
        )
        .await;
        Ok(())
    }

    /// A batch's pending events are its workspace's; another workspace's batch and events are
    /// unreachable, and a batch's force delete takes its events.
    #[laravel::test]
    async fn telegram_rows_belong_to_their_batchs_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        let ours = create!(TelegramBatch::factory() { workspace_id: a.workspace.id }).await?;
        let theirs = create!(TelegramBatch::factory() { workspace_id: b.workspace.id }).await?;
        let our_event = create!(TelegramPendingEvent::factory() { telegram_batch_id: ours.id }).await?;
        let their_event = create!(TelegramPendingEvent::factory() { telegram_batch_id: theirs.id }).await?;

        assert!(sees::<TelegramPendingEvent>(&ws_a, our_event.id).await?);
        assert!(sees::<TelegramPendingEvent>(&ws_b, their_event.id).await?);
        unreachable([&ws_a, &ws_a], &theirs).await?;
        unreachable([&ws_a, &ws_a], &their_event).await?;

        ws_a.force_delete(&ours).await?;
        app.assert_database_missing("telegram_pending_events", json!({ "id": our_event.id }))
            .await;
        app.assert_database_has("telegram_pending_events", json!({ "id": their_event.id }))
            .await;
        Ok(())
    }
}

/// D105: `EventScope`, the read-only door an after-commit listener opens from the row of a
/// `Created<M>` event. The workspace comes from the row's own ownership chain, never from a payload.
mod phase_5_event_scope {
    use app::core::workspace::{EventScope, WorkspaceOwned};
    use app::modules::github::models::{GithubLink, GithubPullRequest, GithubRepo, LINKABLE_ISSUE};
    use app::modules::issues::models::{Comment, Issue, IssueActivity};
    use app::modules::projects::models::{Project, ProjectActivity};
    use app::modules::workspaces::models::WorkspaceMember;
    use laravel::model::{Model, create};
    use laravel::testing::prelude::*;

    use super::support::{WsFixture, two_workspaces};
    use super::{installation, linked_pull_request};

    /// The scope the row opens reads `owner`'s rows and none of `other`'s.
    async fn reads_only<M>(row: &M, owner: &WsFixture, other: &WsFixture) -> laravel::Result<()>
    where
        M: WorkspaceOwned + Model<Key = u64>,
    {
        let scope = EventScope::for_row(row)
            .await?
            .unwrap_or_else(|| panic!("{} of its workspace opens a scope", M::META.name));
        assert_eq!(scope.workspace().id, owner.workspace.id, "{}", M::META.name);
        assert_eq!(scope.query::<Issue>().count().await?, owner.issues.len() as u64);
        assert!(
            !scope
                .query::<Issue>()
                .filter(Issue::id.is_in(other.issue_ids()))
                .exists()
                .await?
        );
        let member = |user_id: u64| {
            scope
                .query::<WorkspaceMember>()
                .filter(WorkspaceMember::user_id.eq(user_id))
        };
        assert!(member(owner.user.id).exists().await?);
        assert!(!member(other.user.id).exists().await?);
        Ok(())
    }

    async fn activities(fixture: &WsFixture) -> laravel::Result<(IssueActivity, ProjectActivity, Comment)> {
        let issue_activity = create!(IssueActivity::factory() { issue_id: fixture.issues[0].id }).await?;
        let project = create!(Project::factory() { workspace: &fixture.workspace }).await?;
        let project_activity = create!(ProjectActivity::factory() { project_id: project.id }).await?;
        let comment = create!(Comment::factory() {
            issue_id: fixture.issues[0].id,
            user_id: fixture.user.id,
        })
        .await?;
        Ok((issue_activity, project_activity, comment))
    }

    #[laravel::test]
    async fn an_event_row_opens_a_read_scope_of_its_own_workspace_only(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        for (owner, other) in [(&a, &b), (&b, &a)] {
            let (issue_activity, project_activity, comment) = activities(owner).await?;
            reads_only(&issue_activity, owner, other).await?;
            reads_only(&project_activity, owner, other).await?;
            reads_only(&comment, owner, other).await?;
            reads_only(&owner.issues[0], owner, other).await?;
        }
        // Two levels of parents: a pull request, through its repository and installation.
        let repo = create!(GithubRepo::factory() { installation_id: installation(b.workspace.id).await?.id }).await?;
        let pull = create!(GithubPullRequest::factory() { repo_id: repo.id }).await?;
        reads_only(&pull, &b, &a).await?;
        Ok(())
    }

    /// A reference that does not decide ownership never picks the workspace: a reply whose parent
    /// comment is another workspace's (a corrupt copy) is its issue's.
    #[laravel::test]
    async fn only_the_ownership_chain_decides(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let theirs = create!(Comment::factory() { issue_id: b.issues[0].id, user_id: b.user.id }).await?;
        let reply = create!(Comment::factory() {
            issue_id: a.issues[0].id,
            user_id: a.user.id,
            parent_comment_id: theirs.id,
        })
        .await?;
        reads_only(&reply, &a, &b).await
    }

    #[laravel::test]
    async fn a_row_whose_owners_disagree_or_cannot_be_judged_opens_nothing(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let healthy = linked_pull_request(a.issues[0].id, installation(a.workspace.id).await?.id).await?;
        reads_only(&healthy, &a, &b).await?;

        // The issue is A's, the installation B's (the Task 5.0 corrupt shape).
        let corrupt = linked_pull_request(a.issues[0].id, installation(b.workspace.id).await?.id).await?;
        assert!(EventScope::for_row(&corrupt).await?.is_none());

        // A polymorphic row has no typed parent to start from: never judged, so nothing.
        let link = create!(GithubLink::factory() {
            source_type: "branch",
            source_id: 1,
            linkable_type: LINKABLE_ISSUE,
            linkable_id: a.issues[0].id,
        })
        .await?;
        assert!(EventScope::for_row(&link).await?.is_none());
        Ok(())
    }

    #[laravel::test]
    async fn a_deleted_row_or_one_under_a_trashed_parent_opens_nothing(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let door = a.door().await?;
        let (issue_activity, project_activity, comment) = activities(&a).await?;
        door.force_delete(&issue_activity).await?;
        door.force_delete(&project_activity).await?;
        door.force_delete(&comment).await?;
        assert!(EventScope::for_row(&issue_activity).await?.is_none());
        assert!(EventScope::for_row(&project_activity).await?.is_none());
        assert!(EventScope::for_row(&comment).await?.is_none());

        let under_trashed = create!(IssueActivity::factory() { issue_id: a.issues[1].id }).await?;
        door.trash(&a.issues[1]).await?;
        assert!(EventScope::for_row(&under_trashed).await?.is_none());
        Ok(())
    }
}
