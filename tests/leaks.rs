//! One leak test per route and per MCP tool: a member of A must never see or touch B's rows.
//! Later tasks add theirs here, built on `two_workspaces`. Each test also asserts that A's own rows
//! are there, so a door that returned nothing at all would fail it.

mod support;

use app::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use app::models::User;
use app::modules::favourites::models::UserFavourite;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{Label, Team, WorkflowState};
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

/// `GET /issues` as A's member, with B fully populated (team, states, label, project, cycle,
/// issues, a favourite): nothing of B anywhere in the page.
#[laravel::test]
async fn leak_issues_index(app: Application) -> laravel::Result<()> {
    let (a, b) = support::php_dump::php_dump_dataset(&app).await?;
    create!(UserFavourite::factory() {
        workspace: &b.workspace,
        user: &b.user,
        label: "Beta secret favourite",
        href: "/projects/rollout",
    })
    .await?;
    let ws_b = CurrentWorkspace::for_member(b.workspace.clone(), b.user.id)
        .await?
        .unwrap();
    assert_eq!(ws_b.query::<Issue>().count().await?, 3, "B's issues exist");
    assert_eq!(ws_b.query::<UserFavourite>().count().await?, 1, "B's favourite exists");
    assert_eq!(ws_b.query::<Label>().count().await?, 1, "B's label exists");

    let response = app.get("/issues").acting_as(&a.user).await;
    response.assert_ok();
    let page = response.assert_inertia();
    let props = serde_json::Value::Object(page.page().props.clone());
    let text = props.to_string();

    assert!(text.contains("Set up CI pipeline"), "A's issues are on the page");
    for secret in [
        "Beta Works",
        "beta-works",
        "Ben Example",
        "ben@example.test",
        "Operations",
        "\"OPS\"",
        "OPS-",
        "\"infra\"",
        "Rollout",
        "rollout",
        "Provision staging cluster",
        "Document runbooks",
        "Rotate API credentials",
        "Beta secret favourite",
    ] {
        assert!(!text.contains(secret), "{secret} leaked into GET /issues");
    }
    let ids_at = |pointer: &str| -> Vec<u64> {
        props
            .pointer(pointer)
            .and_then(|value| value.as_array())
            .map(|items| items.iter().map(|item| item["id"].as_u64().unwrap()).collect())
            .unwrap_or_default()
    };
    assert_eq!(ids_at("/issues"), ids(&a.issues, |issue| issue.id));
    assert_eq!(ids_at("/states"), ids(&a.states, |state| state.id));
    assert_eq!(ids_at("/labels"), vec![a.label.id]);
    assert_eq!(ids_at("/projects"), vec![a.project.id]);
    assert_eq!(ids_at("/workspace/teams"), vec![a.team.id]);
    assert_eq!(ids_at("/workspace/favourites"), Vec::<u64>::new());
    assert_eq!(ids_at("/user_workspaces"), vec![a.workspace.id]);
    assert_eq!(props["workspace"]["id"], a.workspace.id);
    assert_eq!(props["team"]["id"], a.team.id);

    Ok(())
}

/// Filters carrying B's ids find nothing of B, and answer exactly like an id that exists nowhere.
#[laravel::test]
async fn leak_issues_index_filters_cannot_reach_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = support::php_dump::php_dump_dataset(&app).await?;
    let nowhere = 999_999_999_u64;
    let ws_b = CurrentWorkspace::for_member(b.workspace.clone(), b.user.id)
        .await?
        .unwrap();
    assert_eq!(ws_b.query::<Issue>().count().await?, 3, "B's issues exist");

    for (name, b_value, missing) in [
        ("team", b.team.key.clone(), "NOWHERE".to_owned()),
        ("project", b.project.id.to_string(), nowhere.to_string()),
        ("assignee", b.user.id.to_string(), nowhere.to_string()),
        ("labels", b.label.id.to_string(), nowhere.to_string()),
        (
            "labels",
            format!("{},{}", a.label.id, b.label.id),
            format!("{},{nowhere}", a.label.id),
        ),
    ] {
        let with_b = props_without_filters(&app, &a.user, &format!("{name}={b_value}")).await;
        let with_missing = props_without_filters(&app, &a.user, &format!("{name}={missing}")).await;
        assert_eq!(
            with_b, with_missing,
            "?{name}={b_value} answers differently from a missing id"
        );
        assert_eq!(with_b["issues"], json!([]), "?{name}={b_value} found issues");
        let text = with_b.to_string();
        for secret in [
            "Beta Works",
            "Operations",
            "Rollout",
            "infra",
            "Provision staging cluster",
        ] {
            assert!(!text.contains(secret), "{secret} leaked through ?{name}={b_value}");
        }
    }
    // The state filter takes a type, not an id, and the page has no cycle filter (PHP's neither)...
    let started = props_without_filters(&app, &a.user, &format!("state=started&cycle={}", b.cycle.id)).await;
    assert_eq!(
        ids(started["issues"].as_array().unwrap(), |issue| issue["id"]
            .as_u64()
            .unwrap()),
        vec![a.issues[0].id]
    );

    Ok(())
}

/// Rows copied from PHP may point at B. Every relation the page outputs is read through the door, so
/// the page renders A's issues with those references emptied instead of showing B's rows (the one
/// sanctioned change from PHP, which would show them), and never fails the whole list.
#[laravel::test]
async fn leak_issues_index_corrupted_references(app: Application) -> laravel::Result<()> {
    let (a, b) = support::php_dump::php_dump_dataset(&app).await?;
    let (moved, linked, restated) = (a.issues[0].id, a.issues[1].id, a.issues[2].id);
    let b_state = b.state("Backlog").id;
    let b_parent = b.issues[0].id;
    db::query!("UPDATE issues SET team_id = {b.team.id}, number = 1000 WHERE id = {moved}")
        .update()
        .await?;
    db::query!(
        "UPDATE issues SET project_id = {b.project.id}, cycle_id = {b.cycle.id},
         parent_issue_id = {b_parent}, assignee_user_id = {b.user.id} WHERE id = {linked}"
    )
    .update()
    .await?;
    db::query!("INSERT INTO issue_labels (issue_id, label_id) VALUES ({linked}, {b.label.id})")
        .update()
        .await?;
    db::query!("UPDATE issues SET workflow_state_id = {b_state} WHERE id = {restated}")
        .update()
        .await?;

    let response = app.get("/issues").acting_as(&a.user).await;
    response.assert_ok();
    let page = response.assert_inertia();
    let props = serde_json::Value::Object(page.page().props.clone());
    let issues = props["issues"].as_array().unwrap();

    assert_eq!(
        issues
            .iter()
            .map(|issue| issue["id"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![linked, restated],
        "an issue moved to B's team is not one of A's team's issues"
    );
    let linked_row = &issues[0];
    assert_eq!(linked_row["project"], serde_json::Value::Null, "B's project");
    assert_eq!(linked_row["labels"], json!([]), "B's label");
    assert!(linked_row.get("cycle").is_none() && linked_row.get("parent").is_none());
    // Users are not workspace-owned: PHP shows any assignee, and so does the port...
    assert_eq!(
        linked_row["assignee"],
        json!({ "id": b.user.id, "name": "Ben Example", "email": "ben@example.test" })
    );
    let restated_row = &issues[1];
    assert_eq!(restated_row["state"], serde_json::Value::Null, "B's workflow state");
    assert_eq!(
        restated_row["state_id"], b_state,
        "the row's own column, as PHP outputs it"
    );

    let text = props.to_string();
    for secret in [
        "Beta Works",
        "Operations",
        "Rollout",
        "rollout",
        "\"infra\"",
        "Provision staging cluster",
        "Document runbooks",
        "Rotate API credentials",
    ] {
        assert!(!text.contains(secret), "{secret} leaked into GET /issues");
    }

    Ok(())
}

async fn props_without_filters(app: &Application, user: &User, query: &str) -> serde_json::Value {
    let response = app.get(format!("/issues?{query}")).acting_as(user).await;
    response.assert_ok();
    let mut props = response.assert_inertia().page().props.clone();
    props.shift_remove("filters");
    props.shift_remove("head");
    serde_json::Value::Object(props)
}
