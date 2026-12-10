//! One leak test per route and per MCP tool: a member of A must never see or touch B's rows.
//! Later tasks add theirs here, built on `two_workspaces`. Each test also asserts that A's own rows
//! are there, so a door that returned nothing at all would fail it.

mod support;

use app::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use app::modules::issues::models::Issue;
use app::modules::plans::models::{ISSUE_PLANABLE, PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{Team, WorkflowState};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::two_workspaces;

#[laravel::test]
async fn leak_scoped_query(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let a_project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let a_milestone = create!(ProjectMilestone::factory() { project: &a_project }).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let b_milestone = create!(ProjectMilestone::factory() { project: &b_project }).await?;
    let ws_a = a.door().await?;

    let issues = ws_a.query_with_trashed::<Issue>().get().await?;
    assert_eq!(ids(&issues, |issue| issue.id), a.issue_ids());

    let teams = ws_a.query::<Team>().get().await?;
    assert_eq!(ids(&teams, |team| team.id), vec![a.team.id]);

    let states = ws_a.query_with_trashed::<WorkflowState>().get().await?;
    assert_eq!(ids(&states, |state| state.id), a.state_ids());

    let projects = ws_a.query_with_trashed::<Project>().get().await?;
    assert_eq!(ids(&projects, |project| project.id), vec![a_project.id]);

    let milestones = ws_a.query_with_trashed::<ProjectMilestone>().get().await?;
    assert_eq!(ids(&milestones, |milestone| milestone.id), vec![a_milestone.id]);
    assert_ne!(a_milestone.id, b_milestone.id);

    assert!(
        CurrentWorkspace::for_member(a.workspace.clone(), a.user.id)
            .await?
            .is_some()
    );
    assert!(
        CurrentWorkspace::for_member(b.workspace.clone(), a.user.id)
            .await?
            .is_none(),
        "A's member cannot open B's door"
    );

    Ok(())
}

/// A row created in A must not point at B's rows or B's people.
#[laravel::test]
async fn leak_cross_workspace_reference_on_create(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;

    let attempts = [
        (
            Issue::create().team(&b.team),
            WorkspaceViolation::ForeignParent {
                column: "team_id",
                model: "Team",
            },
        ),
        (
            Issue::create().team(&a.team).project_id(b_project.id),
            WorkspaceViolation::ForeignParent {
                column: "project_id",
                model: "Project",
            },
        ),
        (
            Issue::create().team(&a.team).assignee_user_id(b.user.id),
            WorkspaceViolation::NotAMember {
                column: "assignee_user_id",
            },
        ),
    ];
    for (number, (draft, expected)) in (900_u64..).zip(attempts) {
        let draft = draft
            .workflow_state(&a.states[0])
            .creator(&a.user)
            .number(number)
            .title("leak");
        let error = ws_a.create(draft).await.unwrap_err();
        assert_eq!(error.downcast_ref::<WorkspaceViolation>(), Some(&expected), "{error}");
    }
    let error = ws_a
        .create(ProjectMilestone::create().project(&b_project).name("leak"))
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<WorkspaceViolation>(),
        Some(&WorkspaceViolation::ForeignParent {
            column: "project_id",
            model: "Project"
        })
    );

    app.assert_database_missing("issues", json!({ "title": "leak" })).await;
    app.assert_database_missing("project_milestones", json!({ "name": "leak" }))
        .await;
    let own = ws_a
        .create(
            Issue::create()
                .team(&a.team)
                .workflow_state(&a.states[0])
                .creator(&a.user)
                .number(999)
                .title("own"),
        )
        .await?;
    assert_eq!(own.workspace_id, a.workspace.id, "the door still creates its own rows");

    Ok(())
}

/// A row copied from PHP may point at another workspace's parent. Loading the relationship the
/// sanctioned way (`CurrentWorkspace::related`) must never hand B's row to A. For a required
/// `BelongsTo` the framework refuses a parent it cannot find with an error (a `500`), so a
/// corrupted row fails the request loudly instead of leaking.
#[laravel::test]
async fn leak_relationship_to_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let corrupted = a.issues[0].id;
    db::query!("UPDATE issues SET team_id = {b.team.id}, number = 1000 WHERE id = {corrupted}")
        .update()
        .await?;

    let unscoped = Issue::query().with(Issue::team).find_or_fail(corrupted).await?;
    assert_eq!(
        unscoped.team.id, b.team.id,
        "the corruption is real: a plain load reaches B"
    );

    let error = ws_a
        .query::<Issue>()
        .with(ws_a.related(Issue::team))
        .get()
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Issue::team found no `Team`"), "{error}");

    let mut corrupted_row = ws_a.query::<Issue>().filter(Issue::id.eq(corrupted)).get().await?;
    assert_eq!(corrupted_row.len(), 1);
    assert!(corrupted_row.load(ws_a.related(Issue::team)).await.is_err());
    assert!(
        corrupted_row[0]
            .team
            .try_loaded()
            .is_none_or(|team| team.id != b.team.id)
    );

    let clean = ws_a
        .query::<Issue>()
        .filter(Issue::id.ne(corrupted))
        .with(ws_a.related(Issue::team))
        .get()
        .await?;
    assert_eq!(clean.len(), 2);
    assert!(clean.iter().all(|issue| issue.team.id == a.team.id));

    Ok(())
}

/// A's door can neither update nor increment B's rows, while A's own rows still change.
#[laravel::test]
async fn leak_update_across_workspaces(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .update(&b.issues[0], |changes| changes.title("leak"))
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<WorkspaceViolation>(),
        Some(&WorkspaceViolation::OutsideWorkspace)
    );
    let error = ws_a.increment(&b.team, Team::issue_counter).await.unwrap_err();
    assert_eq!(
        error.downcast_ref::<WorkspaceViolation>(),
        Some(&WorkspaceViolation::OutsideWorkspace)
    );
    let error = ws_a
        .update(&a.issues[0], |changes| changes.team_id(b.team.id).number(500_u64))
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<WorkspaceViolation>().is_some(), "{error}");

    app.assert_database_missing("issues", json!({ "title": "leak" })).await;
    app.assert_database_has(
        "teams",
        json!({ "id": b.team.id, "issue_counter": b.team.issue_counter }),
    )
    .await;
    let own = ws_a.update(&a.issues[1], |changes| changes.title("own")).await?;
    assert_eq!(own.title, "own");

    Ok(())
}

fn ids<T>(rows: &[T], id: impl Fn(&T) -> u64) -> Vec<u64> {
    let mut ids = rows.iter().map(id).collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

/// A plan belongs to its planable's workspace: A's door never reads a plan of B's issue or project.
#[laravel::test]
async fn plan_of_another_workspace_is_not_readable(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let a_project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let a_issue_plan = plan(ISSUE_PLANABLE, a.issues[0].id).await?;
    let a_project_plan = plan(PROJECT_PLANABLE, a_project.id).await?;
    let b_issue_plan = plan(ISSUE_PLANABLE, b.issues[0].id).await?;
    let b_project_plan = plan(PROJECT_PLANABLE, b_project.id).await?;
    assert!(Plan::find(b_issue_plan.id).await?.is_some(), "B's issue plan exists");
    assert!(
        Plan::find(b_project_plan.id).await?.is_some(),
        "B's project plan exists"
    );

    let visible = ws_a.query::<Plan>().get().await?;

    assert_eq!(
        ids(&visible, |plan| plan.id),
        ids(&[a_issue_plan, a_project_plan], |plan| plan.id)
    );
    Ok(())
}

/// The planable types are listed one by one: a plan of any other type fails closed, even when its
/// `planable_id` equals one of A's issue ids.
#[laravel::test]
async fn plan_with_unknown_planable_type_is_invisible(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let stray = plan(r"App\Modules\Cycles\Models\Cycle", a.issues[0].id).await?;
    assert!(Plan::find(stray.id).await?.is_some(), "the stray plan exists");

    assert!(ws_a.query::<Plan>().get().await?.is_empty());
    Ok(())
}

async fn plan(planable_type: &str, planable_id: u64) -> laravel::Result<Plan> {
    create!(Plan::factory() {
        planable_type: planable_type,
        planable_id: planable_id,
    })
    .await
}
