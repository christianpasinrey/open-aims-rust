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
use laravel::model::{Fill, create};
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

#[derive(Fill)]
#[fills(Issue)]
struct Retitle {
    title: String,
}

#[derive(Fill)]
#[fills(Issue)]
struct MoveTeam {
    team_id: u64,
    number: u64,
}

/// A's door can neither update nor increment B's rows, while A's own rows still change.
#[laravel::test]
async fn leak_update_across_workspaces(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;

    let error = ws_a
        .update(&b.issues[0], Retitle { title: "leak".into() })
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
        .update(
            &a.issues[0],
            MoveTeam {
                team_id: b.team.id,
                number: 500,
            },
        )
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<WorkspaceViolation>().is_some(), "{error}");
    app.assert_database_has(
        "issues",
        json!({ "id": a.issues[0].id, "team_id": a.team.id, "number": a.issues[0].number }),
    )
    .await;

    app.assert_database_missing("issues", json!({ "title": "leak" })).await;
    app.assert_database_has(
        "teams",
        json!({ "id": b.team.id, "issue_counter": b.team.issue_counter }),
    )
    .await;
    let own = ws_a.update(&a.issues[1], Retitle { title: "own".into() }).await?;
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

// ---------------------------------------------------------------------------------------------
// MCP tools, on the PHP dump's dataset: B ("Beta Works", team OPS, label infra, project rollout,
// its own milestone and cycle, issues OPS-1..3) next to A.

/// Everything that names B in the dataset; none of it may appear in an answer to A.
fn b_markers(data: &support::php_dataset::PhpDataset) -> Vec<String> {
    let b = &data.b;
    let mut markers = vec![
        b.workspace.name.clone(),
        b.workspace.slug.clone(),
        b.team.name.clone(),
        format!("{}-", b.team.key),
        b.label.name.clone(),
        b.project.name.clone(),
        b.user.name.clone(),
        b.user.email.clone(),
    ];
    markers.extend(b.issues.iter().map(|issue| issue.title.clone()));
    markers
}

fn assert_nothing_of_b(data: &support::php_dataset::PhpDataset, answer: &str) {
    for marker in b_markers(data) {
        assert!(!answer.contains(&marker), "B's `{marker}` leaked into: {answer}");
    }
}

async fn assert_b_exists(data: &support::php_dataset::PhpDataset) -> laravel::Result<()> {
    let ws_b = data.b.door().await?;
    assert_eq!(ws_b.query::<Issue>().get().await?.len(), 3, "B's issues exist");
    assert!(
        ws_b.query::<Team>().filter(Team::key.eq("OPS")).exists().await?,
        "B's team exists"
    );
    Ok(())
}

/// Rows of the tables `issues-create` writes, in one workspace.
async fn written_rows(ws: &CurrentWorkspace) -> laravel::Result<[usize; 4]> {
    use app::modules::issues::models::IssueActivity;
    use app::modules::teams::models::IssueLabel;

    Ok([
        ws.query_with_trashed::<Issue>().get().await?.len(),
        ws.query::<IssueLabel>().get().await?.len(),
        ws.query::<IssueActivity>().get().await?.len(),
        ws.query::<Plan>().get().await?.len(),
    ])
}

#[laravel::test]
async fn leak_mcp_current(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, error_text, payload, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;

    let own = call_tool(&app, &data.a.user, "current", json!({})).await;
    let own_payload = payload(&own);
    assert_eq!(own_payload["slug"], "alpha-lab", "A sees its own workspace");
    assert_eq!(own_payload["teams"][0]["key"], "ENG");
    assert_eq!(
        own_payload["available_workspaces"],
        json!([{ "slug": "alpha-lab", "name": "Alpha Lab", "is_active": true }])
    );
    assert_nothing_of_b(&data, text(&own));

    let foreign = call_tool(&app, &data.a.user, "current", json!({ "workspace_slug": "beta-works" })).await;
    let unknown = call_tool(&app, &data.a.user, "current", json!({ "workspace_slug": "nowhere" })).await;
    assert_eq!(
        error_text(&foreign).replace("beta-works", "nowhere"),
        error_text(&unknown),
        "B's slug is answered like a slug that does not exist"
    );
    Ok(())
}

#[laravel::test]
async fn leak_mcp_issues_list(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let b = &data.b;

    let own = call_tool(&app, &data.a.user, "issues-list", json!({})).await;
    assert!(text(&own).contains("ENG-1"), "A sees its own issues: {own}");
    assert_nothing_of_b(&data, text(&own));

    // Each filter with B's value, next to the same filter with a value that names nothing.
    let pairs = [
        (json!({ "team": "OPS" }), json!({ "team": "NOPE" })),
        (json!({ "project": "rollout" }), json!({ "project": "no-such-project" })),
        (json!({ "labels": ["infra"] }), json!({ "labels": ["no-such-label"] })),
        (
            json!({ "milestone": b.milestone.id.to_string() }),
            json!({ "milestone": "999999999" }),
        ),
        (
            json!({ "project": "rollout", "milestone": "Alpha" }),
            json!({ "project": "no-such-project", "milestone": "Alpha" }),
        ),
        (
            json!({ "assignee": b.user.email }),
            json!({ "assignee": "nobody@example.test" }),
        ),
        (
            json!({ "assignee": b.user.id.to_string() }),
            json!({ "assignee": "999999999" }),
        ),
        (
            json!({ "workspace_slug": "beta-works", "state": "started" }),
            json!({ "workspace_slug": "nowhere", "state": "started" }),
        ),
        (
            json!({ "state": "started", "labels": ["infra"], "project": "rollout", "cycle_number": 1 }),
            json!({ "state": "started", "labels": ["no-such-label"], "project": "no-such-project", "cycle_number": 1 }),
        ),
    ];
    for (with_b, with_nothing) in pairs {
        let leaked = call_tool(&app, &data.a.user, "issues-list", with_b.clone()).await;
        let nothing = call_tool(&app, &data.a.user, "issues-list", with_nothing).await;
        assert_nothing_of_b(&data, text(&leaked));
        assert_eq!(
            text(&leaked).replace("OPS", "NOPE"),
            text(&nothing),
            "B's values answer like values that name nothing: {with_b}"
        );
    }

    // A filter both workspaces could satisfy returns A's rows only.
    let cycle = call_tool(&app, &data.a.user, "issues-list", json!({ "cycle_number": 1 })).await;
    assert!(text(&cycle).contains("ENG-1"), "{cycle}");
    assert_nothing_of_b(&data, text(&cycle));
    Ok(())
}

#[laravel::test]
async fn leak_mcp_issues_create(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, error_text, payload};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let (a, b) = (&data.a, &data.b);
    let (ws_a, ws_b) = (a.door().await?, b.door().await?);
    let create = |extra: serde_json::Value| {
        let mut arguments = json!({ "team_key": "ENG", "title": "Probe", "skip_plan": true, "skip_scrum": true });
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        arguments
    };

    // Refused: each answer equals the one for a value that names nothing (once that value is put in
    // place of B's in the echoed text), and nothing is written.
    let (milestone_id, user_id) = (b.milestone.id.to_string(), b.user.id.to_string());
    let refused = [
        ("team_key", "OPS", "NOPE", json!({})),
        ("parent", "OPS-1", "NOPE-1", json!({})),
        (
            "milestone",
            milestone_id.as_str(),
            "999999999",
            json!({ "project_slug": "platform" }),
        ),
        (
            "project_slug",
            "rollout",
            "no-such-project",
            json!({ "milestone": "Alpha" }),
        ),
        ("assignee", b.user.email.as_str(), "nobody@example.test", json!({})),
        ("assignee", user_id.as_str(), "999999999", json!({})),
        ("workspace_slug", "beta-works", "nowhere", json!({ "team_key": "OPS" })),
    ];
    for (field, b_value, nothing_value, extra) in refused {
        let with = |value: &str| {
            let mut arguments = create(extra.clone());
            arguments[field] = json!(value);
            arguments
        };
        let before = (written_rows(&ws_a).await?, written_rows(&ws_b).await?);
        let leaked = call_tool(&app, &a.user, "issues-create", with(b_value)).await;
        let nothing = call_tool(&app, &a.user, "issues-create", with(nothing_value)).await;

        let echoed_b = b_value.trim_end_matches("-1");
        let echoed_nothing = nothing_value.trim_end_matches("-1");
        assert_eq!(
            error_text(&leaked).replace(echoed_b, echoed_nothing),
            error_text(&nothing),
            "{field} = {b_value}"
        );
        let with_b = format!("{field} = {b_value}");
        assert_eq!(
            (written_rows(&ws_a).await?, written_rows(&ws_b).await?),
            before,
            "nothing written for {with_b}"
        );
    }

    // Accepted, as PHP accepts them: B's project and labels name nothing in A, so the issue is
    // created in A without them, exactly as for unknown values.
    let b_before = written_rows(&ws_b).await?;
    let created = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-create",
            create(json!({ "project_slug": "rollout", "labels": ["infra"], "cycle_number": 1 })),
        )
        .await,
    );
    assert_eq!(created["labels_unknown"], json!(["infra"]));
    assert_eq!(created["labels_applied"], json!([]));
    let identifier = created["identifier"].as_str().unwrap();
    let number: u64 = identifier.trim_start_matches("ENG-").parse().unwrap();
    let issue = ws_a
        .query::<Issue>()
        .filter(Issue::team_id.eq(a.team.id) & Issue::number.eq(number))
        .first()
        .await?
        .expect("created in A");
    assert_eq!(issue.project_id, None, "B's project is not attached");
    assert_eq!(
        issue.cycle_id,
        Some(a.cycle.id),
        "cycle numbers are looked up in A's team"
    );
    assert_eq!(written_rows(&ws_b).await?, b_before, "nothing written in B");
    Ok(())
}
