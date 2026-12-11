//! The shared issue rules the web handlers and the MCP tools both call: identifier resolution
//! (PHP's `resolveIssue`), `Issue::saving`'s milestone rule and the state-type timestamps.

mod support;

use app::modules::issues::identifier::{IssueNotFound, resolve};
use app::modules::issues::milestone;
use app::modules::issues::transitions::{StateStamps, stamps};
use app::modules::projects::models::{Project, ProjectMilestone};
use laravel::model::create;
use laravel::testing::prelude::*;
use support::two_workspaces;

// ---------------------------------------------------------------------------------------------
// Identifier

#[laravel::test]
async fn identifier_resolves_case_insensitively_to_team_and_issue(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    for identifier in ["AAA-2", "aaa-2", "aAa-2", "AAA-2\n"] {
        let (team, issue) = resolve(&ws, identifier).await?.expect(identifier);
        assert_eq!((team.id, issue.id), (a.team.id, a.issues[1].id), "{identifier}");
    }
    Ok(())
}

#[laravel::test]
async fn identifier_failures_carry_php_messages(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    for (identifier, expected, message) in [
        ("nonsense", IssueNotFound::Invalid, "Invalid issue identifier."),
        ("AAA", IssueNotFound::Invalid, "Invalid issue identifier."),
        ("AAA-1-2", IssueNotFound::Invalid, "Invalid issue identifier."),
        ("ZZZ-1", IssueNotFound::Team, "Team not found."),
        ("AAA-99", IssueNotFound::Issue, "Issue not found."),
        ("AAA-99999999999999999999", IssueNotFound::Issue, "Issue not found."),
    ] {
        let error = resolve(&ws, identifier).await?.unwrap_err();
        assert_eq!(error, expected, "{identifier}");
        assert_eq!(error.to_string(), message);
    }
    Ok(())
}

#[laravel::test]
async fn a_trashed_issue_is_not_found(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    ws.trash(&a.issues[0]).await?;

    assert_eq!(resolve(&ws, "AAA-1").await?.unwrap_err(), IssueNotFound::Issue);
    assert!(resolve(&ws, "AAA-2").await?.is_ok());
    Ok(())
}

#[laravel::test]
async fn leak_identifier_of_another_workspace_is_an_unknown_team(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    let foreign = resolve(&ws, "BBB-1").await?.unwrap_err();
    let unknown = resolve(&ws, "QQQ-1").await?.unwrap_err();

    assert_eq!(foreign, unknown);
    assert_eq!(foreign, IssueNotFound::Team);
    assert!(
        resolve(&b.door().await?, "BBB-1").await?.is_ok(),
        "B still resolves its own"
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// `Issue::saving`: a milestone belongs to the issue's project

struct Projects {
    p1: Project,
    m1: ProjectMilestone,
    p2: Project,
    m2: ProjectMilestone,
}

async fn projects(a: &support::WsFixture) -> laravel::Result<Projects> {
    let p1 = create!(Project::factory() { workspace: &a.workspace }).await?;
    let m1 = create!(ProjectMilestone::factory() { project: &p1 }).await?;
    let p2 = create!(Project::factory() { workspace: &a.workspace }).await?;
    let m2 = create!(ProjectMilestone::factory() { project: &p2 }).await?;
    Ok(Projects { p1, m1, p2, m2 })
}

/// The five cases of PHP's rule, on create (`previous: None`) and on update.
#[laravel::test]
async fn milestone_rule_five_cases(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let p = projects(&a).await?;
    let issue = &a.issues[0];

    // no milestone: nothing to check
    assert_eq!(milestone::effective(&ws, None, Some(p.p1.id), None).await?, None);
    // the milestone of the project: kept
    assert_eq!(
        milestone::effective(&ws, None, Some(p.p1.id), Some(p.m1.id)).await?,
        Some(p.m1.id)
    );
    // a milestone of another project: nulled
    assert_eq!(
        milestone::effective(&ws, None, Some(p.p1.id), Some(p.m2.id)).await?,
        None
    );
    // no project at all: nulled
    assert_eq!(milestone::effective(&ws, None, None, Some(p.m1.id)).await?, None);
    // unchanged pair (`isDirty` false): left alone, even when it is stale
    let mut stale = issue.clone();
    stale.project_id = Some(p.p1.id);
    stale.project_milestone_id = Some(p.m2.id);
    assert_eq!(
        milestone::effective(&ws, Some(&stale), Some(p.p1.id), Some(p.m2.id)).await?,
        Some(p.m2.id)
    );
    Ok(())
}

#[laravel::test]
async fn milestone_rule_on_update_follows_the_new_project(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let p = projects(&a).await?;
    let mut issue = a.issues[0].clone();
    issue.project_id = Some(p.p1.id);
    issue.project_milestone_id = Some(p.m1.id);

    // moving to another project drops the milestone it does not belong to
    assert_eq!(
        milestone::effective(&ws, Some(&issue), Some(p.p2.id), Some(p.m1.id)).await?,
        None
    );
    // moving the milestone along with the project keeps it
    assert_eq!(
        milestone::effective(&ws, Some(&issue), Some(p.p2.id), Some(p.m2.id)).await?,
        Some(p.m2.id)
    );
    // clearing the project drops it
    assert_eq!(
        milestone::effective(&ws, Some(&issue), None, Some(p.m1.id)).await?,
        None
    );
    // clearing the milestone stays cleared
    assert_eq!(
        milestone::effective(&ws, Some(&issue), Some(p.p1.id), None).await?,
        None
    );
    Ok(())
}

#[laravel::test]
async fn leak_milestone_of_another_workspace_is_nulled(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let a_project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let b_milestone = create!(ProjectMilestone::factory() { project: &b_project }).await?;

    assert_eq!(
        milestone::effective(&ws, None, Some(a_project.id), Some(b_milestone.id)).await?,
        None
    );
    assert_eq!(
        milestone::effective(&ws, None, Some(b_project.id), Some(b_milestone.id)).await?,
        None,
        "not even with B's project"
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// State-type timestamps

#[laravel::test]
async fn state_types_stamp_their_timestamp(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let fresh = a.issues[0].clone();
    let mut started = fresh.clone();
    started.started_at = Some(laravel::now().into());

    let on_start = stamps("started", &fresh);
    assert!(on_start.started_at.is_some() && on_start.completed_at.is_none() && on_start.canceled_at.is_none());
    assert_eq!(
        stamps("started", &started),
        StateStamps::default(),
        "started_at is set once"
    );

    let done = stamps("completed", &started);
    assert!(done.completed_at.is_some() && done.started_at.is_none() && done.canceled_at.is_none());
    let canceled = stamps("canceled", &fresh);
    assert!(canceled.canceled_at.is_some() && canceled.started_at.is_none() && canceled.completed_at.is_none());

    for other in ["triage", "backlog", "unstarted", "anything"] {
        assert_eq!(stamps(other, &fresh), StateStamps::default(), "{other}");
    }
    Ok(())
}
