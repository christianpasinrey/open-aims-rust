//! One leak test per route and per MCP tool: a member of A must never see or touch B's rows.
//! Later tasks add theirs here, built on `two_workspaces`.

mod support;

use app::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{Team, WorkflowState};
use laravel::model::create;
use laravel::testing::prelude::*;
use support::two_workspaces;

#[laravel::test]
async fn leak_scoped_query(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let b_milestone = create!(ProjectMilestone::factory() { project: &b_project }).await?;
    let ws_a = a.door().await?;

    let issues = ws_a.query_with_trashed::<Issue>().get().await?;
    assert!(issues.iter().all(|issue| issue.workspace_id == a.workspace.id));
    assert!(!issues.iter().any(|issue| b.issue_ids().contains(&issue.id)));

    let teams = ws_a.query::<Team>().get().await?;
    assert!(teams.iter().all(|team| team.id != b.team.id));

    let states = ws_a.query_with_trashed::<WorkflowState>().get().await?;
    assert!(!states.iter().any(|state| b.state_ids().contains(&state.id)));

    let projects = ws_a.query_with_trashed::<Project>().get().await?;
    assert!(projects.iter().all(|project| project.id != b_project.id));

    let milestones = ws_a.query_with_trashed::<ProjectMilestone>().get().await?;
    assert!(milestones.iter().all(|milestone| milestone.id != b_milestone.id));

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
        Issue::create().team(&b.team),
        Issue::create().team(&a.team).project_id(b_project.id),
        Issue::create().team(&a.team).assignee_user_id(b.user.id),
    ];
    for (number, draft) in (900_u64..).zip(attempts) {
        let draft = draft
            .workflow_state(&a.states[0])
            .creator(&a.user)
            .number(number)
            .title("leak");
        let error = ws_a.create(draft).await.unwrap_err();
        assert!(error.downcast_ref::<WorkspaceViolation>().is_some(), "{error}");
    }
    let milestone = ws_a
        .create(ProjectMilestone::create().project(&b_project).name("leak"))
        .await;
    assert!(milestone.is_err());

    app.assert_database_missing("issues", json!({ "title": "leak" })).await;
    app.assert_database_missing("project_milestones", json!({ "name": "leak" }))
        .await;

    Ok(())
}
