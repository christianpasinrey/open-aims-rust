//! One leak test per route and per MCP tool: a member of A must never see or touch B's rows.
//! Later tasks add theirs here, built on `two_workspaces`. Each test also asserts that A's own rows
//! are there, so a door that returned nothing at all would fail it.

mod support;

use app::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use app::models::User;
use app::modules::favourites::models::UserFavourite;
use app::modules::issues::models::Issue;
use app::modules::plans::models::{ISSUE_PLANABLE, PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{Label, Team, TeamMember, WorkflowState};
use laravel::db;
use laravel::model::{Fill, create};
use laravel::testing::prelude::*;
use serde_json::json;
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

    // A cycle number that exists only in B names nothing in A: the issue gets no cycle, as for a
    // number that exists nowhere.
    let b_only = create!(app::modules::cycles::models::Cycle::factory() {
        team: &b.team,
        name: "Cycle 7",
        number: 7_u32,
    })
    .await?;
    for number in [7, 99] {
        let created = payload(
            &call_tool(
                &app,
                &a.user,
                "issues-create",
                create(json!({ "cycle_number": number })),
            )
            .await,
        );
        let issue_number: u64 = created["identifier"]
            .as_str()
            .unwrap()
            .trim_start_matches("ENG-")
            .parse()
            .unwrap();
        let issue = ws_a
            .query::<Issue>()
            .filter(Issue::team_id.eq(a.team.id) & Issue::number.eq(issue_number))
            .first()
            .await?
            .expect("created in A");
        assert_eq!(issue.cycle_id, None, "cycle_number {number}");
    }
    assert!(
        ws_b.query::<app::modules::cycles::models::Cycle>()
            .filter(app::modules::cycles::models::Cycle::id.eq(b_only.id))
            .exists()
            .await?,
        "B's cycle 7 exists"
    );
    assert_eq!(written_rows(&ws_b).await?, b_before, "nothing written in B");
    Ok(())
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
    // PHP shows any assignee; the port shows a user only while a member of A (deviation, close-out).
    assert_eq!(linked_row["assignee"], serde_json::Value::Null, "B's user");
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
        "Ben Example",
        "ben@example.test",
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

/// Every label route, with B's label id or B's team key: the answer is the one for ids that name
/// nothing, and B's rows are untouched.
#[laravel::test]
async fn leak_label_routes(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let a_label = create!(Label::factory() { team: &a.team, name: "mine" }).await?;
    let b_label = create!(Label::factory() { team: &b.team, name: "theirs", color: "#abcdef" }).await?;
    let ws_b = b.door().await?;
    let nothing = 9_999_999_u64;

    for (b_uri, none_uri, method) in [
        (
            format!("/labels/{}/preview", b_label.id),
            format!("/labels/{nothing}/preview"),
            "GET",
        ),
        (format!("/labels/{}", b_label.id), format!("/labels/{nothing}"), "PATCH"),
        (
            format!("/labels/{}", b_label.id),
            format!("/labels/{nothing}"),
            "DELETE",
        ),
        ("/teams/BBB/labels".to_owned(), "/teams/ZZZ/labels".to_owned(), "GET"),
        ("/teams/BBB/labels".to_owned(), "/teams/ZZZ/labels".to_owned(), "POST"),
    ] {
        let ask = |uri: &str| match method {
            "GET" => app.get(uri),
            "PATCH" => app.patch(uri),
            "DELETE" => app.delete(uri),
            _ => app.post(uri),
        };
        let body = json!({ "name": "hacked", "color": "#000000" });
        let foreign = ask(&b_uri).acting_as(&a.user).json(&body).await;
        let unknown = ask(&none_uri).acting_as(&a.user).json(&body).await;
        assert_eq!(foreign.status(), unknown.status(), "{method} {b_uri}");
        assert_eq!(foreign.status().as_u16(), 404, "{method} {b_uri}");
        assert_eq!(
            foreign.text(),
            unknown.text(),
            "{method} {b_uri}: same body as a missing one"
        );
    }

    let rows = ws_b.query::<Label>().order_by(Label::id).get().await?;
    assert_eq!(rows.len(), 1, "nothing was created in B");
    assert_eq!((rows[0].name.as_str(), rows[0].color.as_str()), ("theirs", "#abcdef"));
    assert!(
        a.door()
            .await?
            .query::<Label>()
            .filter(Label::id.eq(a_label.id))
            .first()
            .await?
            .is_some()
    );

    Ok(())
}

/// A corrupt `project_labels` row links A's label to B's project: deleting the label is refused
/// rather than cascading into B's row.
#[laravel::test]
async fn leak_label_delete_with_a_corrupt_project_label(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let label = create!(Label::factory() { team: &a.team, name: "linked" }).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let (label_id, project_id) = (label.id, b_project.id);
    db::query!("INSERT INTO project_labels (project_id, label_id) VALUES ({project_id}, {label_id})")
        .update()
        .await?;

    app.delete(format!("/labels/{label_id}"))
        .acting_as(&a.user)
        .await
        .assert_status(403);

    assert!(
        a.door()
            .await?
            .query::<Label>()
            .filter(Label::id.eq(label_id))
            .first()
            .await?
            .is_some()
    );
    let kept: Option<i64> = db::query!("SELECT COUNT(*) FROM project_labels WHERE label_id = {label_id}")
        .scalar()
        .await?;
    assert_eq!(kept, Some(1), "B's link is untouched");

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Teams (Task 1.6): the key in the URL is a key of the current workspace or nothing.

async fn b_member(b: &support::php_dump::DumpWorkspace) -> laravel::Result<()> {
    create!(TeamMember::factory() { team_id: b.team.id, user_id: b.user.id, role: "lead" }).await?;
    Ok(())
}

async fn b_team_is_untouched(b: &support::php_dump::DumpWorkspace) -> laravel::Result<()> {
    let team = Team::find_or_fail(b.team.id).await?;
    assert_eq!(team.name, "Operations");
    assert_eq!(team.color, b.team.color);
    assert_eq!(team.icon, None);
    assert_eq!(team.updated_at, b.team.updated_at);
    let members = TeamMember::query()
        .filter(TeamMember::team_id.eq(b.team.id))
        .get()
        .await?;
    assert_eq!(members.len(), 1, "B's membership row is still there");
    assert_eq!(members[0].role, "lead");
    Ok(())
}

async fn team_answer(
    app: &Application,
    user: &User,
    method: &str,
    key: &str,
    member: u64,
) -> (laravel::http::StatusCode, String) {
    let uri = match method {
        "DELETE" => format!("/teams/{key}/members/{member}"),
        "MEMBERS" | "SETTINGS" => format!("/teams/{key}/{}", method.to_lowercase()),
        "POST" => format!("/teams/{key}/members"),
        _ => format!("/teams/{key}"),
    };
    let request = match method {
        "SETTINGS" | "MEMBERS" => app.get(&uri),
        "PATCH" => app.patch(&uri).json(json!({ "name": "Hijacked", "icon": "x" })),
        "DELETE" => app.delete(&uri),
        _ => app.post(&uri).json(json!({ "user_id": member, "role": "lead" })),
    };
    let response = request.acting_as(user).header("accept", "application/json").await;
    (response.status(), response.text().replace(key, "<key>"))
}

#[laravel::test]
async fn leak_team_routes_answer_a_key_of_another_workspace_like_a_missing_one(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = support::php_dump::php_dump_dataset(&app).await?;
    b_member(&b).await?;
    let colleague = User::factory().create().await?;
    support::join(&a.workspace, &colleague, "member").await?;

    for method in ["SETTINGS", "MEMBERS", "PATCH", "POST", "DELETE"] {
        let member = if method == "DELETE" { b.user.id } else { colleague.id };
        let foreign = team_answer(&app, &a.user, method, &b.team.key, member).await;
        let missing = team_answer(&app, &a.user, method, "ZZZ", member).await;
        assert_eq!(foreign.0.as_u16(), 404, "{method} with B's key");
        assert_eq!(
            foreign, missing,
            "{method}: B's key answers differently from a missing one"
        );
        for secret in ["Operations", "Ben Example", "ben@example.test", "Beta Works"] {
            assert!(!foreign.1.contains(secret), "{secret} leaked ({method})");
        }
    }
    b_team_is_untouched(&b).await?;
    assert_eq!(
        TeamMember::query()
            .filter(TeamMember::user_id.eq(colleague.id))
            .count()
            .await?,
        0,
        "nothing was added to either team"
    );

    // A's own key still works.
    app.get("/teams/ENG/settings").acting_as(&a.user).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn leak_teams_store_checks_the_key_in_this_workspace_only(app: Application) -> laravel::Result<()> {
    let (a, b) = support::php_dump::php_dump_dataset(&app).await?;
    b_member(&b).await?;
    let ws_a = a.door().await?;

    // B's key is free in A: the team is created, in A.
    app.post("/teams")
        .acting_as(&a.user)
        .json(json!({ "name": "Operations Too", "key": "ops" }))
        .await
        .assert_redirect();
    assert_eq!(ws_a.query::<Team>().filter(Team::key.eq("OPS")).count().await?, 1);
    // A's own key is taken.
    app.post("/teams")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .json(json!({ "name": "Again", "key": "eng" }))
        .await
        .assert_status(422)
        .assert_json_path("errors.key.0", "The key has already been taken.");
    assert_eq!(ws_a.query::<Team>().count().await?, 2);

    // B has its one team, unchanged.
    let b_teams = Team::query()
        .filter(Team::workspace_id.eq(b.workspace.id))
        .get()
        .await?;
    assert_eq!(b_teams.len(), 1);
    b_team_is_untouched(&b).await?;

    Ok(())
}

/// A corrupt `issue_labels` row links A's label to B's issue: the preview and the labels page count
/// only A's issues, and deleting the label is refused instead of cascading into B.
#[laravel::test]
async fn leak_label_preview_and_delete_with_a_corrupt_issue_label(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let label = create!(Label::factory() { team: &a.team, name: "linked" }).await?;
    let (mine, theirs) = (a.issues[0].id, b.issues[0].id);
    let label_id = label.id;
    db::query!("INSERT INTO issue_labels (issue_id, label_id) VALUES ({mine}, {label_id})")
        .update()
        .await?;
    db::query!("INSERT INTO issue_labels (issue_id, label_id) VALUES ({theirs}, {label_id})")
        .update()
        .await?;

    app.get(format!("/labels/{label_id}/preview"))
        .acting_as(&a.user)
        .await
        .assert_ok()
        .assert_json_path("issues.total", 1);
    let page = app.get("/teams/AAA/labels").acting_as(&a.user).await;
    page.assert_ok();
    assert_eq!(page.assert_inertia().page().props["labels"][0]["issues_count"], 1);

    app.delete(format!("/labels/{label_id}"))
        .acting_as(&a.user)
        .await
        .assert_status(403);
    assert!(
        a.door()
            .await?
            .query::<Label>()
            .filter(Label::id.eq(label_id))
            .first()
            .await?
            .is_some()
    );
    let linked: Option<i64> = db::query!("SELECT COUNT(*) FROM issue_labels WHERE label_id = {label_id}")
        .scalar()
        .await?;
    assert_eq!(linked, Some(2), "the delete changed nothing");

    Ok(())
}

#[laravel::test]
async fn leak_team_members_cannot_be_users_of_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = support::php_dump::php_dump_dataset(&app).await?;

    app.post("/teams/ENG/members")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .json(json!({ "user_id": b.user.id, "role": "member" }))
        .await
        .assert_status(422)
        .assert_json_path("errors.user_id.0", "That user is not a member of this workspace.");
    assert_eq!(TeamMember::query().count().await?, 0);

    // The door says the same when a handler does not check first.
    let error = a
        .door()
        .await?
        .pivot(TeamMember::team_id, a.team.id, TeamMember::user_id)
        .attach(&[b.user.id])
        .await
        .unwrap_err();
    assert_eq!(
        error.downcast_ref::<WorkspaceViolation>(),
        Some(&WorkspaceViolation::NotAMember { column: "user_id" })
    );

    Ok(())
}

#[laravel::test]
async fn leak_workspace_teams_lists_this_workspace_only(app: Application) -> laravel::Result<()> {
    let (a, b) = support::php_dump::php_dump_dataset(&app).await?;
    b_member(&b).await?;

    let listed = app
        .get("/workspace/teams?json=1")
        .acting_as(&a.user)
        .await
        .assert_ok()
        .json();
    assert_eq!(
        listed,
        json!({ "data": [{
            "key": "ENG", "name": "Engineering", "color": "#6366f1", "icon": null,
            "issue_count": 3, "member_count": 0,
        }] })
    );
    let page = app.get("/workspace/teams").acting_as(&a.user).await;
    page.assert_ok();
    let text = serde_json::Value::Object(page.assert_inertia().page().props.clone()).to_string();
    for secret in ["Operations", "\"OPS\"", "Ben Example", "Beta Works"] {
        assert!(!text.contains(secret), "{secret} leaked into /workspace/teams");
    }

    Ok(())
}

#[laravel::test]
async fn leak_workspace_update(app: Application) -> laravel::Result<()> {
    use app::modules::workspaces::models::Workspace;

    let (a, b) = two_workspaces(&app).await?;
    let body = serde_json::json!({ "name": "Hijack", "color": "#ff0000", "telegram_enabled": true });

    let foreign = app
        .patch(format!("/workspace/{}", b.workspace.slug))
        .json(&body)
        .acting_as(&a.user)
        .await;
    let unknown = app
        .patch("/workspace/no-such-workspace")
        .json(&body)
        .acting_as(&a.user)
        .await;

    assert_eq!(foreign.status(), unknown.status());
    foreign.assert_status(404);
    let untouched = Workspace::find(b.workspace.id).await?.unwrap();
    assert_eq!(untouched.name, b.workspace.name);
    assert_eq!(untouched.settings, b.workspace.settings);
    assert_eq!(untouched.updated_at, b.workspace.updated_at);
    app.patch(format!("/workspace/{}", a.workspace.slug))
        .json(&body)
        .acting_as(&a.user)
        .await
        .assert_status(302);
    assert_eq!(Workspace::find(a.workspace.id).await?.unwrap().name, "Hijack");

    Ok(())
}

#[laravel::test]
async fn leak_workspace_switch(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let session = serde_json::json!({ "current_workspace_id": a.workspace.id });

    let foreign = app
        .post(format!("/workspace/switch?workspace={}", b.workspace.slug))
        .acting_as(&a.user)
        .with_session(&session)
        .await;
    let unknown = app
        .post("/workspace/switch?workspace=no-such-workspace")
        .acting_as(&a.user)
        .with_session(&session)
        .await;

    assert_eq!(foreign.status(), unknown.status());
    foreign.assert_status(404);
    foreign.assert_session_has("current_workspace_id", a.workspace.id);
    app.post(format!("/workspace/switch?workspace={}", a.workspace.slug))
        .acting_as(&a.user)
        .await
        .assert_status(302);

    Ok(())
}

#[laravel::test]
async fn leak_workspace_members_and_settings(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;

    let members = app.get("/workspace/members").acting_as(&a.user).await;
    members
        .assert_ok()
        .assert_inertia()
        .has_count("members", 1)
        .equals("count", 1);
    let json = app.get("/workspace/members?json=1").acting_as(&a.user).await;
    json.assert_ok().assert_json_count_at("data", 1);
    for response in [&members, &json] {
        assert!(!response.text().contains(&b.user.email), "B's member leaked");
    }

    let settings = app.get("/workspace/settings").acting_as(&a.user).await;
    settings
        .assert_ok()
        .assert_inertia()
        .equals("ws.slug", a.workspace.slug.as_str());
    assert!(!settings.text().contains(&b.workspace.slug), "B's workspace leaked");

    // A session that points at B is a 403, with no part of B in it.
    let stale = app
        .get("/workspace/members")
        .acting_as(&a.user)
        .with_session(serde_json::json!({ "current_workspace_id": b.workspace.id }))
        .await;
    stale.assert_status(403);
    assert!(!stale.text().contains(&b.user.email));

    Ok(())
}

/// `teams-list` as A's member lists A's teams only, and B's slug answers like a slug that exists
/// nowhere.
#[laravel::test]
async fn leak_mcp_teams_list(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, error_text, payload, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;

    let own = call_tool(&app, &data.a.user, "teams-list", json!({})).await;
    assert_eq!(
        payload(&own),
        json!({ "data": [{ "key": "ENG", "name": "Engineering", "color": "#6366f1", "issue_count": 3 }] }),
        "A's one team, with A's issues counted"
    );
    assert_nothing_of_b(&data, text(&own));

    let foreign = call_tool(
        &app,
        &data.a.user,
        "teams-list",
        json!({ "workspace_slug": "beta-works" }),
    )
    .await;
    let unknown = call_tool(&app, &data.a.user, "teams-list", json!({ "workspace_slug": "nowhere" })).await;
    assert_eq!(
        error_text(&foreign).replace("beta-works", "nowhere"),
        error_text(&unknown)
    );
    Ok(())
}

/// `teams-create` as A's owner: B's slug is refused like a missing one, B's key is free in A (the
/// team is created in A), and B keeps its one team, unchanged.
#[laravel::test]
async fn leak_mcp_teams_create(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, error_text, payload};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let (ws_a, ws_b) = (data.a.door().await?, data.b.door().await?);
    let b_teams = || async { ws_b.query::<Team>().order_by(Team::id).get().await };
    let before = b_teams().await?;

    let foreign = call_tool(
        &app,
        &data.a.user,
        "teams-create",
        json!({ "workspace_slug": "beta-works", "name": "Sneaky" }),
    )
    .await;
    let unknown = call_tool(
        &app,
        &data.a.user,
        "teams-create",
        json!({ "workspace_slug": "nowhere", "name": "Sneaky" }),
    )
    .await;
    assert_eq!(
        error_text(&foreign).replace("beta-works", "nowhere"),
        error_text(&unknown)
    );

    let created = call_tool(
        &app,
        &data.a.user,
        "teams-create",
        json!({ "name": "Ops Too", "key": "ops" }),
    )
    .await;
    assert_eq!(payload(&created), json!({ "key": "OPS", "name": "Ops Too" }));
    assert!(ws_a.query::<Team>().filter(Team::key.eq("OPS")).exists().await?);
    assert_eq!(
        ws_a.query::<WorkflowState>().count().await?,
        12,
        "the new team got PHP's six states, in A"
    );

    let after = b_teams().await?;
    assert_eq!(
        after
            .iter()
            .map(|team| (team.id, &team.name, team.updated_at))
            .collect::<Vec<_>>(),
        before
            .iter()
            .map(|team| (team.id, &team.name, team.updated_at))
            .collect::<Vec<_>>(),
        "B's teams are unchanged"
    );
    assert_eq!(ws_b.query::<WorkflowState>().count().await?, 6);
    Ok(())
}

// ---- Phase 2 task 1 ----

/// The activity recorder copies names into payloads: a state, project, cycle, milestone, label or
/// assignee outside the workspace must record `null`, never B's name, and B's rows stay as they were.
#[laravel::test]
async fn leak_issue_activity_never_copies_names_of_another_workspace(app: Application) -> laravel::Result<()> {
    use app::modules::cycles::models::Cycle;
    use app::modules::issues::activity::{record, snapshot};
    use app::modules::issues::models::IssueActivity;
    use app::modules::teams::models::{IssueLabel, Label};

    let (a, b) = two_workspaces(&app).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace, name: "Secret B" }).await?;
    let b_milestone = create!(ProjectMilestone::factory() { project: &b_project, name: "Hidden B" }).await?;
    let b_cycle = create!(Cycle::factory() { team: &b.team, name: "Cycle B" }).await?;
    let b_label = create!(Label::factory() { team: &b.team, name: "label-b" }).await?;
    let stranger = create!(User::factory() { name: "Stranger B" }).await?;
    let ws_a = a.door().await?;
    let issue = &a.issues[0];

    let before = snapshot(&ws_a, issue).await?;
    let (issue_id, state, project, milestone, cycle, label, assignee) = (
        issue.id,
        b.states[3].id,
        b_project.id,
        b_milestone.id,
        b_cycle.id,
        b_label.id,
        stranger.id,
    );
    db::query!(
        "UPDATE issues SET workflow_state_id = {state}, project_id = {project}, project_milestone_id = {milestone},
         cycle_id = {cycle}, assignee_user_id = {assignee} WHERE id = {issue_id}"
    )
    .update()
    .await?;
    db::query!("INSERT INTO issue_labels (issue_id, label_id) VALUES ({issue_id}, {label})")
        .update()
        .await?;
    let after = ws_a
        .query::<Issue>()
        .filter(Issue::id.eq(issue_id))
        .first()
        .await?
        .expect("A's issue");

    record(&ws_a, &after, &before, Some(a.user.id)).await?;

    let rows = ws_a
        .query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(issue_id))
        .get()
        .await?;
    assert!(rows.len() >= 5, "the changes are recorded: {}", rows.len());
    let written = serde_json::to_string(&rows).unwrap();
    for secret in ["Secret B", "Hidden B", "Cycle B", "label-b", "Stranger B"] {
        assert!(!written.contains(secret), "{secret} leaked: {written}");
    }
    assert!(!rows.iter().any(|row| row.kind == "label_added"));
    assert_eq!(
        ws_a.query::<IssueLabel>()
            .filter(IssueLabel::issue_id.eq(issue_id))
            .count()
            .await?,
        1,
        "the corrupted pivot row exists but names nothing"
    );
    assert!(
        b.door().await?.query::<IssueActivity>().get().await?.is_empty(),
        "B's activity is untouched"
    );
    Ok(())
}

// ---- Phase 2 task 3 ----

/// `GET /issues/{identifier}` and its preview: B's identifier answers like an unknown one, and rows of
/// B reached through corrupt references of A's issue never reach the page.
mod issue_show {
    use app::models::User;
    use app::modules::cycles::models::Cycle;
    use app::modules::issues::models::{Comment, Issue, IssueActivity, IssueRelation, IssueResource};
    use app::modules::media::models::Media;
    use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
    use app::modules::projects::models::Project;
    use app::modules::teams::models::{IssueLabel, Label};
    use laravel::db;
    use laravel::model::create;
    use laravel::testing::prelude::*;
    use serde_json::{Value, json};

    use super::support::two_workspaces;

    async fn get(app: &Application, user: &User, uri: &str) -> (u16, Value) {
        let response = app.get(uri).acting_as(user).header("accept", "application/json").await;
        let status: u16 = response.status().into();
        let json = if status == 200 && !uri.ends_with("/preview") {
            Value::Null
        } else {
            response.json()
        };
        (status, json)
    }

    #[laravel::test]
    async fn leak_issue_show_and_preview_answer_b_identifiers_like_unknown_ones(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        for suffix in ["", "/preview"] {
            let foreign = get(&app, &a.user, &format!("/issues/BBB-1{suffix}")).await;
            let unknown = get(&app, &a.user, &format!("/issues/QQQ-1{suffix}")).await;
            assert_eq!(foreign, unknown, "{suffix}");
            assert_eq!(foreign.0, 404);
            let own = get(&app, &a.user, &format!("/issues/AAA-1{suffix}")).await;
            assert_eq!(own.0, 200, "A's own issue{suffix}");
        }
        // A's number in B's team, and B's number under A's key.
        assert_eq!(get(&app, &a.user, "/issues/AAA-99").await.0, 404);
        assert_eq!(
            get(&app, &b.user, "/issues/AAA-1").await.0,
            404,
            "and the other way round"
        );
        assert_eq!(
            b.door().await?.query::<Issue>().count().await?,
            3,
            "B's issues are untouched"
        );
        Ok(())
    }

    /// Everything of B that could be reached from A's issue through a corrupt copied row, with names
    /// no row of A has.
    #[laravel::test]
    async fn leak_issue_show_never_renders_rows_of_another_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let issue = &a.issues[0];
        let b_issue = &b.issues[0];

        let b_label = create!(Label::factory() { team: &b.team, name: "Bsecret label" }).await?;
        let b_project =
            create!(Project::factory() { workspace: &b.workspace, name: "Bsecret project", slug: "bsecret-project" })
                .await?;
        let b_cycle = create!(Cycle::factory() { team: &b.team, name: "Bsecret cycle" }).await?;
        let b_resource = create!(IssueResource::factory() {
            issue_id: b_issue.id,
            kind: "file",
            name: "Bsecret resource",
            url: Option::<String>::None,
            created_by_user_id: b.user.id,
        })
        .await?;
        create!(Media::factory() { model_id: b_resource.id, file_name: "bsecret-file.pdf" }).await?;
        create!(Comment::factory() { issue_id: b_issue.id, user_id: b.user.id, body: "Bsecret comment" }).await?;
        create!(Plan::factory() {
            planable_type: ISSUE_PLANABLE,
            planable_id: b_issue.id,
            content: "Bsecret plan",
        })
        .await?;
        create!(IssueActivity::factory() { issue_id: b_issue.id, actor_user_id: b.user.id }).await?;

        // The corrupt rows: A's issue points at B's label, project, cycle, state, parent and
        // assignee; relations, children, a comment, an activity and a resource tie it to B.
        let (b_state, b_child) = (b.states[1].id, b.issues[1].id);
        db::query!(
            "UPDATE issues SET project_id = {b_project.id}, cycle_id = {b_cycle.id}, parent_issue_id = {b_issue.id},
             workflow_state_id = {b_state}, assignee_user_id = {b.user.id} WHERE id = {issue.id}"
        )
        .update()
        .await?;
        create!(IssueLabel::factory() { issue_id: issue.id, label_id: b_label.id }).await?;
        for (source, target, kind) in [
            (issue.id, b_issue.id, "blocks"),
            (b_issue.id, issue.id, "blocks"),
            (issue.id, b_issue.id, "related"),
        ] {
            create!(IssueRelation::factory() { source_issue_id: source, target_issue_id: target, kind: kind }).await?;
        }
        db::query!("UPDATE issues SET parent_issue_id = {issue.id} WHERE id = {b_child}")
            .update()
            .await?;
        create!(Comment::factory() { issue_id: issue.id, user_id: b.user.id, body: "A's own comment text" }).await?;
        create!(IssueActivity::factory() { issue_id: issue.id, actor_user_id: b.user.id }).await?;
        // A's own file resource, created by a user of B's only.
        let a_resource = create!(IssueResource::factory() {
            issue_id: issue.id,
            kind: "file",
            name: "A's file",
            url: Option::<String>::None,
            created_by_user_id: b.user.id,
        })
        .await?;
        create!(Media::factory() { model_id: a_resource.id, file_name: "a-file.pdf" }).await?;

        let response = app.get("/issues/AAA-1").acting_as(&a.user).await;
        response.assert_ok();
        let props = Value::Object(response.assert_inertia().page().props.clone());
        let page = &props["issue"];

        assert_eq!(page["title"], "AAA-1", "A's own issue is there");
        assert_eq!(page["state"], Value::Null, "B's state");
        assert_eq!(page["project"], Value::Null, "B's project");
        assert_eq!(page["cycle"], Value::Null, "B's cycle");
        assert_eq!(page["parent"], Value::Null, "B's parent issue");
        assert_eq!(page["labels"], json!([]), "B's label");
        assert_eq!(page["assignee"], Value::Null, "an assignee who is not a member");
        assert_eq!(page["children"], json!([]), "a child of B's");
        assert_eq!(
            props["relations"],
            json!({ "blocks": [], "blocked_by": [], "related": [], "duplicate_of": [] }),
            "relations to B's issue"
        );
        assert_eq!(props["comments"].as_array().unwrap().len(), 1, "A's own comment row");
        assert_eq!(
            props["comments"][0]["user"],
            Value::Null,
            "a comment author of B's only"
        );
        assert_eq!(props["activities"].as_array().unwrap().len(), 1);
        assert_eq!(props["activities"][0]["actor"], Value::Null, "an actor of B's only");
        assert_eq!(page["resources"][0]["creator"], Value::Null);
        assert_eq!(
            page["resources"][0]["url"].as_str().unwrap().rsplit('/').next(),
            Some(a_resource.id.to_string().as_str()),
            "A's own file"
        );

        let text = props.to_string();
        for secret in [
            "BBB-1",
            "BBB-2",
            "BBB-3",
            "Bsecret",
            "bsecret",
            &b.user.name,
            &b.user.email,
        ] {
            assert!(!text.contains(secret), "{secret} leaked into the page: {text}");
        }

        // The preview of A's issue: B's state, project and assignee are absent too.
        let (status, preview) = get(&app, &a.user, "/issues/AAA-1/preview").await;
        assert_eq!(status, 200);
        assert_eq!(preview["state"], Value::Null);
        assert_eq!(preview["project"], Value::Null);
        assert_eq!(preview["assignee"], Value::Null);
        let text = preview.to_string();
        for secret in ["Bsecret", &b.user.name, &b.user.email] {
            assert!(!text.contains(secret), "{secret} leaked into the preview");
        }

        // B's rows are untouched and still B's.
        assert_eq!(b.door().await?.query::<Comment>().count().await?, 1);
        assert_eq!(b.door().await?.query::<Plan>().count().await?, 1);
        Ok(())
    }
}

// ---- Phase 2 task 3, fix round 1 ----

mod issue_show_payloads {
    use app::modules::cycles::models::Cycle;
    use app::modules::issues::models::IssueActivity;
    use app::modules::projects::models::{Project, ProjectMilestone};
    use app::modules::teams::models::{Label, WorkflowState};
    use laravel::model::create;
    use laravel::testing::prelude::*;
    use serde_json::{Value, json};

    use super::support::two_workspaces;

    /// Activities copied from PHP before decision D2 can name rows of another workspace next to
    /// their ids. The page blanks those names and keeps the names of A's own rows.
    #[laravel::test]
    async fn leak_issue_show_blanks_names_in_activity_payloads_of_another_workspace(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let issue = &a.issues[0];
        let a_label = create!(Label::factory() { team: &a.team, name: "Alabel", color: "#111111" }).await?;
        let b_label = create!(Label::factory() { team: &b.team, name: "Bsecret label", color: "#bbbbbb" }).await?;
        let b_project =
            create!(Project::factory() { workspace: &b.workspace, name: "Bsecret project", slug: "bsecret-slug" })
                .await?;
        let b_cycle = create!(Cycle::factory() { team: &b.team, name: "Bsecret cycle" }).await?;
        let b_milestone =
            create!(ProjectMilestone::factory() { project: &b_project, name: "Bsecret milestone" }).await?;
        let b_state =
            create!(WorkflowState::factory() { team: &b.team, name: "Bsecret state", color: "#bbbbbb" }).await?;

        let rows = [
            (
                "assigned",
                json!({ "user_id": b.user.id, "user_name": "Bsecret person" }),
            ),
            (
                "project_set",
                json!({ "project_id": b_project.id, "project_name": "Bsecret project", "project_slug": "bsecret-slug" }),
            ),
            (
                "cycle_set",
                json!({ "cycle_id": b_cycle.id, "cycle_name": "Bsecret cycle", "cycle_number": 9 }),
            ),
            (
                "milestone_set",
                json!({ "milestone_id": b_milestone.id, "milestone_name": "Bsecret milestone" }),
            ),
            (
                "label_added",
                json!({ "label_id": b_label.id, "label_name": "Bsecret label", "label_color": "#bbbbbb" }),
            ),
            (
                "label_removed",
                json!({ "label_id": b_label.id, "label_name": "Bsecret label", "label_color": "#bbbbbb" }),
            ),
            (
                "status_changed",
                json!({
                    "to": { "id": b_state.id, "name": "Bsecret state", "type": "started", "color": "#bbbbbb" },
                    "from": { "id": a.states[1].id, "name": "Backlog", "type": "backlog", "color": "#64748b" },
                }),
            ),
            (
                "label_added",
                json!({ "label_id": a_label.id, "label_name": "Alabel", "label_color": "#111111" }),
            ),
            // An id that is a numeric string, one that is missing and one that is not a number: the
            // name is shown only when its id was found in the workspace.
            (
                "assigned",
                json!({ "user_id": b.user.id.to_string(), "user_name": "Bsecret person string" }),
            ),
            (
                "project_set",
                json!({ "project_name": "Bsecret missing id", "project_slug": "bsecret-missing" }),
            ),
            (
                "label_added",
                json!({ "label_id": "abc", "label_name": "Bsecret abc", "label_color": "#bbbbbb" }),
            ),
            // A kind the page does not know fails closed: its keys stay, its values are `null`.
            (
                "invented_kind",
                json!({ "thing_id": b.user.id, "thing_name": "Bsecret invented", "nested": { "name": "Bsecret nested" } }),
            ),
            // A numeric string that names A's own row is found, as a number would be.
            (
                "label_removed",
                json!({ "label_id": a_label.id.to_string(), "label_name": "Alabel", "label_color": "#111111" }),
            ),
        ];
        for (kind, payload) in rows {
            create!(IssueActivity::factory() { issue_id: issue.id, kind: kind, payload: payload }).await?;
        }

        let response = app.get("/issues/AAA-1").acting_as(&a.user).await;
        response.assert_ok();
        let props = Value::Object(response.assert_inertia().page().props.clone());
        let payloads: Vec<&Value> = props["activities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| &row["payload"])
            .collect();

        assert_eq!(payloads[0], &json!({ "user_id": b.user.id, "user_name": null }));
        assert_eq!(
            payloads[1],
            &json!({ "project_id": b_project.id, "project_name": null, "project_slug": null })
        );
        assert_eq!(
            payloads[2],
            &json!({ "cycle_id": b_cycle.id, "cycle_name": null, "cycle_number": null }),
            "every field but the id is hidden"
        );
        assert_eq!(
            payloads[8],
            &json!({ "user_id": b.user.id.to_string(), "user_name": null }),
            "a string id"
        );
        assert_eq!(
            payloads[9],
            &json!({ "project_name": null, "project_slug": null }),
            "a missing id"
        );
        assert_eq!(
            payloads[10],
            &json!({ "label_id": "abc", "label_name": null, "label_color": null }),
            "an id that is not a number"
        );
        assert_eq!(
            payloads[12]["label_name"], "Alabel",
            "a string id found in the workspace"
        );
        assert_eq!(
            payloads[11],
            &json!({ "thing_id": null, "thing_name": null, "nested": null }),
            "an unknown kind"
        );
        assert_eq!(payloads[3]["milestone_name"], Value::Null);
        assert_eq!(payloads[4]["label_name"], Value::Null);
        assert_eq!(payloads[4]["label_id"], b_label.id, "the id stays, as stored");
        assert_eq!(payloads[5]["label_name"], Value::Null);
        assert_eq!(
            payloads[6]["to"],
            json!({ "id": b_state.id, "name": null, "type": null, "color": null })
        );
        assert_eq!(payloads[6]["from"]["name"], "Backlog", "A's own state keeps its name");
        assert_eq!(payloads[7]["label_name"], "Alabel", "A's own label keeps its name");
        let keys: Vec<&String> = payloads[6]["to"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["id", "name", "type", "color"], "keys and order as stored");

        let text = props.to_string();
        for secret in ["Bsecret", "bsecret", &b.user.name] {
            assert!(!text.contains(secret), "{secret} leaked into the page: {text}");
        }
        Ok(())
    }
}

// ---- Phase 2 task 2 ----

/// Everything the issue writes can change, in workspace B and in A: rows, history, labels, counters.
async fn p22_state(fixture: &support::WsFixture) -> laravel::Result<serde_json::Value> {
    use app::modules::issues::models::IssueActivity;
    use app::modules::teams::models::IssueLabel;
    let ids = fixture.issue_ids();
    Ok(json!({
        "issues": Issue::query()
            .filter(Issue::workspace_id.eq(fixture.workspace.id))
            .order_by(Issue::id)
            .get()
            .await?,
        "counter": Team::find_or_fail(fixture.team.id).await?.issue_counter,
        "activities": IssueActivity::query().filter(IssueActivity::issue_id.is_in(ids.clone())).count().await?,
        "labels": IssueLabel::query().filter(IssueLabel::issue_id.is_in(ids)).count().await?,
    }))
}

/// B's rows that A's user will point at.
struct P22Foreign {
    state: u64,
    project: u64,
    cycle: u64,
    label: u64,
    user: u64,
}

async fn p22_foreign(b: &support::WsFixture) -> laravel::Result<P22Foreign> {
    let project = create!(Project::factory() { workspace: &b.workspace, name: "Secret B" }).await?;
    let cycle = create!(app::modules::cycles::models::Cycle::factory() { team: &b.team, name: "Cycle B" }).await?;
    let label = create!(Label::factory() { team: &b.team, name: "label-b" }).await?;
    Ok(P22Foreign {
        state: b.states[3].id,
        project: project.id,
        cycle: cycle.id,
        label: label.id,
        user: b.user.id,
    })
}

async fn p22_consistent(app: &Application) -> laravel::Result<(support::WsFixture, support::WsFixture)> {
    let (mut a, mut b) = two_workspaces(app).await?;
    laravel::model::update!(a.team { issue_counter: 3_u64 }).await?;
    laravel::model::update!(b.team { issue_counter: 3_u64 }).await?;
    Ok((a, b))
}

/// A user of A, with B's identifiers on every route that takes one: the answer is the one for an
/// identifier that names nothing, and no row of B changes.
#[laravel::test]
async fn leak_issue_writes_with_identifiers_of_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = p22_consistent(&app).await?;
    let (a_before, b_before) = (p22_state(&a).await?, p22_state(&b).await?);

    for (method, suffix, body) in [
        ("PATCH", "", Some(json!({ "title": "Hijacked", "priority": 1 }))),
        ("POST", "/archive", None),
        ("POST", "/unarchive", None),
        ("DELETE", "", None),
    ] {
        let mut answers = Vec::new();
        for identifier in ["BBB-1", "ZZZ-1"] {
            let uri = format!("/issues/{identifier}{suffix}");
            let request = match method {
                "PATCH" => app.patch(&uri),
                "DELETE" => app.delete(&uri),
                _ => app.post(&uri),
            }
            .acting_as(&a.user)
            .header("accept", "application/json");
            let response = match &body {
                Some(body) => request.json(body.clone()).await,
                None => request.await,
            };
            answers.push((response.status().as_u16(), response.json()));
        }
        assert_eq!(
            answers[0], answers[1],
            "{method} {suffix}: B's key answers like an unknown key"
        );
        assert_eq!(answers[0].0, 404);
    }

    let store = app
        .post("/issues")
        .acting_as(&a.user)
        .json(json!({ "team_key": "BBB", "title": "Hijacked" }))
        .await;
    let unknown = app
        .post("/issues")
        .acting_as(&a.user)
        .json(json!({ "team_key": "ZZZ", "title": "Hijacked" }))
        .await;
    assert_eq!(
        (store.status().as_u16(), store.json()),
        (unknown.status().as_u16(), unknown.json())
    );

    assert_eq!(p22_state(&b).await?, b_before, "B is untouched");
    assert_eq!(p22_state(&a).await?, a_before, "so is A");
    Ok(())
}

/// B's ids in the body of a store and of an update are refused exactly like ids that exist nowhere,
/// and nothing is written (decision D2: PHP accepted them).
#[laravel::test]
async fn leak_issue_writes_with_ids_of_another_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = p22_consistent(&app).await?;
    let foreign = p22_foreign(&b).await?;
    let (a_before, b_before) = (p22_state(&a).await?, p22_state(&b).await?);
    let nowhere = 999_999_999_u64;

    let pairs = |id: fn(&P22Foreign) -> u64, field: &'static str| (field, id(&foreign), nowhere);
    let store_fields = [
        pairs(|f| f.state, "state_id"),
        pairs(|f| f.project, "project_id"),
        pairs(|f| f.cycle, "cycle_id"),
        pairs(|f| f.user, "assignee_user_id"),
    ];
    for (field, theirs, none) in store_fields {
        let answer = |id: u64| {
            let mut body = json!({ "team_key": "AAA", "title": "x" });
            body[field] = json!(id);
            app.post("/issues").acting_as(&a.user).json(body)
        };
        let (theirs, none) = (answer(theirs).await, answer(none).await);
        assert_eq!(theirs.status().as_u16(), 422, "store {field}");
        assert_eq!(
            theirs.json(),
            none.json(),
            "store {field}: like an id that exists nowhere"
        );
    }

    let update_fields = [
        ("workflow_state_id", json!(foreign.state), json!(nowhere)),
        ("project_id", json!(foreign.project), json!(nowhere)),
        ("cycle_id", json!(foreign.cycle), json!(nowhere)),
        ("assignee_user_id", json!(foreign.user), json!(nowhere)),
        ("labels", json!([foreign.label]), json!([nowhere])),
    ];
    for (field, theirs, none) in update_fields {
        let answer = |value: serde_json::Value| {
            app.patch("/issues/AAA-1")
                .acting_as(&a.user)
                .json(json!({ field: value }))
        };
        let (theirs, none) = (answer(theirs).await, answer(none).await);
        assert_eq!(theirs.status().as_u16(), 422, "update {field}");
        assert_eq!(
            theirs.json(),
            none.json(),
            "update {field}: like an id that exists nowhere"
        );
    }

    assert_eq!(p22_state(&a).await?, a_before, "nothing was written in A");
    assert_eq!(p22_state(&b).await?, b_before, "nor in B");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Task 1.5: invitations, join requests, discovery, user search

use app::core::workspace::InviteRole;
use app::modules::workspaces::models::{Workspace, WorkspaceInvitation, WorkspaceJoinRequest, WorkspaceMember};
use laravel::model::update;

/// B's workspace with an `invitee` it invited, and an A that has nothing to do with either.
async fn b_invites(b: &support::WsFixture, email: &str) -> laravel::Result<WorkspaceInvitation> {
    Ok(b.door().await?.invite(email, InviteRole::Admin).await?.invitation)
}

async fn member_of(ws: &CurrentWorkspace, user: &User) -> laravel::Result<bool> {
    ws.query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(user.id))
        .exists()
        .await
}

#[laravel::test]
async fn leak_inbox_by_id_answers_another_workspaces_invitation_as_missing(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let own = a.door().await?.invite(&a.user.email, InviteRole::Member).await?;
    let foreign = b_invites(&b, "someone@example.test").await?;
    let ws_b = b.door().await?;

    for action in ["accept", "decline"] {
        let missing = app
            .post(format!("/invitations/999999/{action}"))
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        let leaked = app
            .post(format!("/invitations/{}/{action}", foreign.id))
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        assert_eq!(leaked.status(), missing.status(), "{action}");
        assert_eq!(
            leaked.json(),
            missing.json(),
            "{action}: same body as an id that does not exist"
        );
    }

    let untouched = ws_b.query::<WorkspaceInvitation>().find(foreign.id).await?.unwrap();
    assert!(untouched.accepted_at.is_none() && untouched.declined_at.is_none());
    assert!(!member_of(&ws_b, &a.user).await?);

    let inbox = app.get("/invitations/pending").acting_as(&a.user).await.json();
    let listed: Vec<_> = inbox["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_u64().unwrap())
        .collect();
    assert_eq!(listed, vec![own.invitation.id], "only what is addressed to A's user");

    Ok(())
}

#[laravel::test]
async fn leak_join_request_decisions_answer_another_workspaces_request_as_missing(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let (mut ws_a, mut ws_b) = (a.workspace.clone(), b.workspace.clone());
    update!(ws_a { join_policy: "request" }).await?;
    update!(ws_b { join_policy: "request" }).await?;
    let in_a = User::factory().create().await?;
    let in_b = User::factory().create().await?;
    app.post(format!("/workspaces/{}/join", a.workspace.slug))
        .acting_as(&in_a)
        .await
        .assert_redirect();
    app.post(format!("/workspaces/{}/join", b.workspace.slug))
        .acting_as(&in_b)
        .await
        .assert_redirect();
    let door_a = a.door().await?;
    let door_b = b.door().await?;
    let own = door_a.query::<WorkspaceJoinRequest>().first().await?.unwrap();
    let foreign = door_b.query::<WorkspaceJoinRequest>().first().await?.unwrap();

    for action in ["approve", "reject"] {
        let missing = app
            .post(format!("/workspace/requests/999999/{action}"))
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        let leaked = app
            .post(format!("/workspace/requests/{}/{action}", foreign.id))
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        assert_eq!(leaked.status(), missing.status(), "{action}");
        assert_eq!(
            leaked.json(),
            missing.json(),
            "{action}: same body as an id that does not exist"
        );
    }

    let untouched = door_b.query::<WorkspaceJoinRequest>().find(foreign.id).await?.unwrap();
    assert_eq!(untouched.status, "pending");
    assert!(untouched.responded_by_user_id.is_none());
    assert!(!member_of(&door_b, &in_b).await?);

    let listed = app.get("/workspace/requests").acting_as(&a.user).await.json();
    let ids: Vec<_> = listed["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids, vec![own.id], "only A's own request is listed");

    Ok(())
}

#[laravel::test]
async fn leak_user_search_flags_only_this_workspaces_invitations(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let target = create!(User {
        name: "Targeted Person",
        email: "targeted@example.test",
        password: "password"
    })
    .await?;
    b_invites(&b, "targeted@example.test").await?;
    let shared = create!(Workspace::factory() { owner: &a.user }).await?;
    for user in [&a.user, &target] {
        support::join(&shared, user, "member").await?;
    }

    let found = app
        .get("/workspace/users/search?q=targeted")
        .acting_as(&a.user)
        .await
        .json();
    assert_eq!(found["data"][0]["email"], target.email);
    assert_eq!(found["data"][0]["invited"], false, "B's invitation is not A's");

    a.door()
        .await?
        .invite("targeted@example.test", InviteRole::Member)
        .await?;
    let found = app
        .get("/workspace/users/search?q=targeted")
        .acting_as(&a.user)
        .await
        .json();
    assert_eq!(found["data"][0]["invited"], true);

    Ok(())
}

#[laravel::test]
async fn leak_inviting_an_address_another_workspace_invited_leaves_that_invitation_alone(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let foreign = b_invites(&b, "both@example.test").await?;
    app.post("/workspace/invitations")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .json(json!({ "email": "both@example.test", "role": "guest" }))
        .await
        .assert_redirect();

    let untouched = b
        .door()
        .await?
        .query::<WorkspaceInvitation>()
        .find(foreign.id)
        .await?
        .unwrap();
    assert_eq!(
        untouched.token.as_str(),
        foreign.token.as_str(),
        "B's token still works"
    );
    assert_eq!(untouched.role, "admin");
    assert_eq!(untouched.invited_by_user_id, b.user.id);
    assert_eq!(a.door().await?.query::<WorkspaceInvitation>().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn leak_a_link_of_another_workspace_is_not_taken_by_someone_it_was_not_sent_to(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let foreign = b_invites(&b, "someone@example.test").await?;
    create!(User {
        name: "Someone",
        email: "someone@example.test",
        password: "password"
    })
    .await?;
    let token = "t".repeat(64);
    laravel::db::query!("UPDATE workspace_invitations SET token = {token} WHERE id = {foreign.id}")
        .statement()
        .await?;

    app.post(format!("/invite/{token}"))
        .acting_as(&a.user)
        .await
        .assert_redirect_to("/login");

    let ws_b = b.door().await?;
    assert!(!member_of(&ws_b, &a.user).await?);
    let untouched = ws_b.query::<WorkspaceInvitation>().find(foreign.id).await?.unwrap();
    assert!(untouched.accepted_at.is_none());

    Ok(())
}

#[laravel::test]
async fn leak_joining_a_private_or_unknown_slug_changes_nothing(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let mut private = b.workspace.clone();
    update!(private { join_policy: "private" }).await?;

    app.post(format!("/workspaces/{}/join", b.workspace.slug))
        .acting_as(&a.user)
        .await
        .assert_forbidden();
    app.post("/workspaces/nowhere/join")
        .acting_as(&a.user)
        .await
        .assert_not_found();

    let ws_b = b.door().await?;
    assert!(!member_of(&ws_b, &a.user).await?);
    assert_eq!(ws_b.query::<WorkspaceJoinRequest>().count().await?, 0);
    assert!(
        member_of(&a.door().await?, &a.user).await?,
        "A's own membership is there"
    );

    Ok(())
}

// ---- Phase 2 task 4 ----

/// A resource of B's issue: a link, and a file with its media row and its stored file.
struct P24Foreign {
    link: u64,
    file: u64,
    media: app::modules::media::models::Media,
}

async fn p24_foreign(b: &support::WsFixture, disk: &laravel::storage::FakeDisk) -> laravel::Result<P24Foreign> {
    use app::modules::issues::models::IssueResource;
    use app::modules::media::models::Media;
    let link = create!(IssueResource::factory() { issue_id: b.issues[0].id, name: "B link" }).await?;
    let file = create!(IssueResource::factory() {
        issue_id: b.issues[0].id,
        kind: "file",
        name: "B secret.pdf",
        url: None::<String>,
    })
    .await?;
    let media = create!(Media::factory() { model_id: file.id, file_name: "secret.pdf", name: "B secret.pdf" }).await?;
    disk.put(&app::modules::media::files::path_of(&media), "B's file")
        .await?;
    Ok(P24Foreign {
        link: link.id,
        file: file.id,
        media,
    })
}

/// Every resource, media row, activity and stored file there is, for a before/after comparison.
async fn p24_state(disk: &laravel::storage::FakeDisk) -> laravel::Result<serde_json::Value> {
    use app::modules::issues::models::{IssueActivity, IssueResource};
    use app::modules::media::models::Media;
    use laravel::stream::TryStreamExt;
    let mut files: Vec<String> = disk.all_files("").try_collect().await?;
    files.sort();
    Ok(json!({
        "resources": IssueResource::query().order_by(IssueResource::id).get().await?,
        "media": Media::query().order_by(Media::id).get().await?,
        "activities": IssueActivity::query().count().await?,
        "files": files,
    }))
}

/// A user of A, with B's identifiers and B's resource ids: the answer is the one for something that
/// names nothing, and no row or file of B changes.
#[laravel::test]
async fn leak_issue_resources_with_identifiers_and_ids_of_another_workspace(app: Application) -> laravel::Result<()> {
    use app::modules::media::models::Media;
    use laravel::http::client::Attachment;
    let disk = laravel::storage::fake("local")?;
    let (a, b) = two_workspaces(&app).await?;
    let foreign = p24_foreign(&b, &disk).await?;
    let before = p24_state(&disk).await?;

    let mut answers = Vec::new();
    for identifier in ["BBB-1", "ZZZ-1"] {
        let link = app
            .post(format!("/issues/{identifier}/resources"))
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(json!({ "type": "link", "name": "x", "url": "https://example.test/x" }))
            .await;
        let file = app
            .post(format!("/issues/{identifier}/resources"))
            .acting_as(&a.user)
            .attach("file", Attachment::from_data("x", "x.txt"))
            .form([("type", "file")])
            .header("accept", "application/json")
            .await;
        answers.push((link.status().as_u16(), link.json(), file.status().as_u16(), file.json()));
    }
    assert_eq!(answers[0], answers[1], "B's key answers like an unknown key");
    assert_eq!(answers[0].0, 404);

    // B's resource ids through B's identifier, through A's own, and an id that exists nowhere.
    let mut deletes = Vec::new();
    for uri in [
        format!("/issues/BBB-1/resources/{}", foreign.link),
        format!("/issues/BBB-1/resources/{}", foreign.file),
        format!("/issues/AAA-1/resources/{}", foreign.link),
        format!("/issues/AAA-1/resources/{}", foreign.file),
        "/issues/AAA-1/resources/999999".to_owned(),
    ] {
        let response = app
            .delete(&uri)
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        deletes.push((response.status().as_u16(), response.json()["message"].clone()));
    }
    assert_eq!(deletes[0].0, 404);
    assert_eq!(
        deletes[2], deletes[4],
        "B's resource on A's issue is one that does not exist"
    );
    assert_eq!(deletes[3], deletes[4]);
    assert_eq!(deletes[4].1, json!("Resource not found."));

    assert_eq!(
        p24_state(&disk).await?,
        before,
        "nothing of B changed, no file was stored or removed"
    );
    disk.assert_exists(&app::modules::media::files::path_of(&foreign.media))
        .await;

    assert_eq!(
        a.door().await?.query::<Media>().count().await?,
        0,
        "B's media row is invisible from A's door"
    );
    assert_eq!(
        b.door().await?.query::<Media>().count().await?,
        1,
        "and visible from B's own"
    );
    Ok(())
}

// ---- Phase 2 task 5 ----

/// `GET /inbox` and `GET /plans/{plan}/raw`: B's rows never reach A's inbox (not even through a corrupt
/// row that names A's user), a preview of B's identifier is `null`, a user who is not a member is never
/// named, and B's plans answer like an id that does not exist.
mod inbox_and_raw_plans {
    use crate::support::{join, two_workspaces};
    use app::models::User;
    use app::modules::issues::models::{Comment, Issue, IssueActivity};
    use app::modules::plans::models::{ISSUE_PLANABLE, PROJECT_PLANABLE, Plan};
    use app::modules::projects::models::Project;
    use app::modules::teams::models::{IssueLabel, Label};
    use laravel::db;
    use laravel::model::{create, update};
    use laravel::testing::prelude::*;
    use serde_json::{Value, json};

    fn props(response: &laravel::testing::TestResponse) -> serde_json::Map<String, Value> {
        let page = response.assert_inertia();
        page.page().props.clone().into_iter().collect()
    }

    #[laravel::test]
    async fn leak_the_inbox_never_shows_rows_of_another_workspace(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        // Corrupt rows of B that name A's user: assigned to them, created by them.
        let secret = Issue::factory()
            .in_team(&b.team, &b.states[1], &a.user)
            .create()
            .number(10)
            .title("Secret of B")
            .assignee_user_id(a.user.id)
            .await?;
        // Someone else worked on it, and (corrupt) an activity of A's issue names B's state and user.
        for (issue_id, kind, payload) in [
            (secret.id, "title_changed", json!({ "to": "Secret of B" })),
            (
                a.issues[1].id,
                "status_changed",
                json!({ "to": { "id": b.states[3].id, "name": "B secret state" } }),
            ),
            (
                a.issues[2].id,
                "assigned",
                json!({ "user_id": b.user.id, "user_name": b.user.name }),
            ),
        ] {
            create!(IssueActivity::factory() { issue_id: issue_id, kind: kind, payload: payload }).await?;
        }
        // B's person comments on B's issue, and (corrupt) on A's issue.
        create!(Comment::factory() { issue_id: secret.id, user_id: b.user.id, body: "B comment on B" }).await?;
        create!(Comment::factory() { issue_id: a.issues[0].id, user_id: b.user.id, body: "from outside" }).await?;

        let response = app.get("/inbox").acting_as(&a.user).await;
        response.assert_ok();
        let feed = props(&response)["feed"].clone();
        let feed = feed.as_array().unwrap();
        let titles: Vec<_> = feed
            .iter()
            .map(|entry| entry["issue"]["title"].as_str().unwrap())
            .collect();
        assert!(!titles.contains(&"Secret of B"), "B's issue never shows: {titles:?}");
        assert!(
            titles.iter().all(|title| title.starts_with("AAA-")),
            "only A's issues: {titles:?}"
        );
        let text = response.text();
        for forbidden in [
            "Secret of B",
            "B comment on B",
            "B secret state",
            &b.user.email,
            &b.user.name,
        ] {
            assert!(!text.contains(forbidden), "the page names {forbidden}");
        }

        // A's own rows are there: the two activities, and the comment of the outsider with no actor.
        assert_eq!(feed.len(), 3);
        let says = |kind: &str| feed.iter().find(|entry| entry["kind"] == kind).unwrap()["summary"].clone();
        assert_eq!(says("status_changed"), "moved it to another state");
        assert_eq!(says("assigned"), "assigned it to someone else");
        let outside = feed
            .iter()
            .find(|entry| entry["kind"] == "commented")
            .expect("the comment on A's issue");
        assert_eq!(outside["snippet"], "from outside");
        assert_eq!(outside["actor"], Value::Null, "a user who is not a member is not named");
        Ok(())
    }

    #[laravel::test]
    async fn leak_a_user_who_left_is_not_named_in_the_inbox(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let leaver = User::factory().create().await?;
        join(&a.workspace, &leaver, "member").await?;
        create!(Comment::factory() { issue_id: a.issues[0].id, user_id: leaver.id, body: "bye" }).await?;
        let issue = Issue::factory()
            .in_team(&a.team, &a.states[1], &leaver)
            .create()
            .number(20)
            .title("By the leaver")
            .assignee_user_id(a.user.id)
            .await?;
        create!(IssueActivity::factory() {
            issue_id: issue.id,
            actor_user_id: leaver.id,
            kind: "assigned",
            payload: json!({ "user_id": a.user.id, "user_name": a.user.name }),
        })
        .await?;

        let named = props(&app.get("/inbox?preview=AAA-1").acting_as(&a.user).await);
        let comment = named["feed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "commented")
            .unwrap()
            .clone();
        assert_eq!(comment["actor"]["email"], leaver.email, "a member is named");
        let assigned = named["feed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "assigned")
            .unwrap()
            .clone();
        assert_eq!(assigned["actor"]["email"], leaver.email);

        db::query!("DELETE FROM workspace_members WHERE user_id = {leaver.id}")
            .statement()
            .await?;
        let response = app.get("/inbox?preview=AAA-1").acting_as(&a.user).await;
        let gone = props(&response);
        let comment = gone["feed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "commented")
            .unwrap()
            .clone();
        assert_eq!(comment["actor"], Value::Null);
        assert_eq!(comment["snippet"], "bye", "the comment itself stays");
        let assigned = gone["feed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "assigned")
            .unwrap()
            .clone();
        assert_eq!(assigned["actor"], Value::Null);
        assert_eq!(gone["preview"]["comments"][0]["user"], Value::Null);
        assert!(
            !response.text().contains(&leaver.email),
            "the page never names the user who left"
        );
        Ok(())
    }

    #[laravel::test]
    async fn leak_an_inbox_preview_of_another_workspace_is_null(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let own = props(&app.get("/inbox?preview=AAA-1").acting_as(&a.user).await);
        assert_eq!(own["preview"]["identifier"], "AAA-1", "A's own issue previews");

        let foreign = app.get("/inbox?preview=BBB-1").acting_as(&a.user).await;
        let unknown = app.get("/inbox?preview=ZZZ-1").acting_as(&a.user).await;
        foreign.assert_ok();
        assert_eq!(props(&foreign)["preview"], Value::Null);
        assert_eq!(props(&unknown)["preview"], Value::Null);
        assert_eq!(props(&foreign)["feed"], props(&unknown)["feed"]);
        let shown = serde_json::to_string(&props(&foreign)).unwrap();
        assert!(
            !shown.contains(&b.issues[0].title),
            "the page's props never name B's issue"
        );
        Ok(())
    }

    #[laravel::test]
    async fn leak_a_raw_plan_of_another_workspace_is_not_found(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let own = create!(Plan::factory() {
            planable_type: ISSUE_PLANABLE, planable_id: a.issues[0].id, format: "html", content: "<p>A's plan</p>",
        })
        .await?;
        let foreign = create!(Plan::factory() {
            planable_type: ISSUE_PLANABLE, planable_id: b.issues[0].id, format: "html", content: "<p>secret of B</p>",
        })
        .await?;
        let project = create!(Project::factory() { workspace: &b.workspace }).await?;
        let foreign_project = create!(Plan::factory() {
            planable_type: PROJECT_PLANABLE, planable_id: project.id, format: "html", content: "<p>B project plan</p>",
        })
        .await?;

        let served = app.get(format!("/plans/{}/raw", own.id)).acting_as(&a.user).await;
        served.assert_ok();
        assert_eq!(served.text(), "<p>A's plan</p>");

        let unknown = app.get("/plans/999999999/raw").acting_as(&a.user).await;
        for plan in [&foreign, &foreign_project] {
            let response = app.get(format!("/plans/{}/raw", plan.id)).acting_as(&a.user).await;
            assert_eq!(response.status().as_u16(), 404);
            assert_eq!(response.status(), unknown.status());
            assert!(!response.text().contains("secret of B") && !response.text().contains("B project plan"));
            let policy = "content-security-policy";
            assert_eq!(
                response.header(policy),
                unknown.header(policy),
                "not the plan's own policy"
            );
        }
        // B's plans stay as they were.
        let still = Plan::query()
            .filter(Plan::id.is_in([foreign.id, foreign_project.id]))
            .count()
            .await?;
        assert_eq!(still, 2);
        Ok(())
    }

    /// A corrupt plan whose owner is trashed answers 404 to the owner's own workspace too.
    #[laravel::test]
    async fn leak_a_plan_of_a_trashed_issue_is_not_served(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let plan = create!(Plan::factory() {
            planable_type: ISSUE_PLANABLE, planable_id: a.issues[1].id, format: "html", content: "<p>gone</p>",
        })
        .await?;
        app.get(format!("/plans/{}/raw", plan.id))
            .acting_as(&a.user)
            .await
            .assert_ok();
        let mut issue = a.issues[1].clone();
        update!(issue {
            deleted_at: laravel::now().timestamp()
        })
        .await?;
        app.get(format!("/plans/{}/raw", plan.id))
            .acting_as(&a.user)
            .await
            .assert_not_found();
        Ok(())
    }

    /// A plan of a trashed project and a plan with an unexpected owner type answer 404, like an unknown id.
    #[laravel::test]
    async fn leak_a_plan_of_a_trashed_project_or_an_unknown_owner_type_is_not_served(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let mut project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let plan = create!(Plan::factory() {
            planable_type: PROJECT_PLANABLE, planable_id: project.id, format: "html", content: "<p>project</p>",
        })
        .await?;
        app.get(format!("/plans/{}/raw", plan.id))
            .acting_as(&a.user)
            .await
            .assert_ok();
        update!(project {
            deleted_at: laravel::now().timestamp()
        })
        .await?;
        app.get(format!("/plans/{}/raw", plan.id))
            .acting_as(&a.user)
            .await
            .assert_not_found();

        let odd = create!(Plan::factory() {
            planable_type: "App\\Models\\Other", planable_id: a.issues[0].id, format: "html", content: "<p>odd</p>",
        })
        .await?;
        app.get(format!("/plans/{}/raw", odd.id))
            .acting_as(&a.user)
            .await
            .assert_not_found();
        Ok(())
    }

    /// A's own rows that point at B's team, state, project or label show nothing of B in the inbox or its
    /// preview (PHP would show B's team key and names): every lookup goes through the door.
    #[laravel::test]
    async fn leak_a_row_of_a_pointing_at_rows_of_b_shows_nothing_of_b(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let b_project = create!(Project::factory() { workspace: &b.workspace, name: "B secret project" }).await?;
        let b_label = create!(Label::factory() { team: &b.team, name: "b-secret-label", color: "#111111" }).await?;

        // A's issue, assigned to A's user, then pointed at B's team and state.
        let corrupt = Issue::factory()
            .in_team(&a.team, &a.states[1], &a.user)
            .create()
            .number(77)
            .title("A issue of B team")
            .assignee_user_id(a.user.id)
            .await?;
        create!(IssueActivity::factory() { issue_id: corrupt.id }).await?;
        let (corrupt_id, state_id, team_id) = (corrupt.id, b.states[1].id, b.team.id);
        db::query!("UPDATE issues SET team_id = {team_id}, workflow_state_id = {state_id} WHERE id = {corrupt_id}")
            .statement()
            .await?;
        // A's AAA-1, pointed at B's project and label.
        let (issue_id, project_id) = (a.issues[0].id, b_project.id);
        db::query!("UPDATE issues SET project_id = {project_id} WHERE id = {issue_id}")
            .statement()
            .await?;
        create!(IssueLabel::factory() { issue_id: a.issues[0].id, label_id: b_label.id }).await?;

        let response = app.get("/inbox?preview=AAA-1").acting_as(&a.user).await;
        response.assert_ok();
        let shown = props(&response);
        let feed = shown["feed"].as_array().unwrap();
        let entry = feed
            .iter()
            .find(|entry| entry["issue"]["title"] == "A issue of B team")
            .expect("A's own row is listed");
        assert_eq!(entry["issue"]["identifier"], "?-77");
        assert_eq!(entry["issue"]["team"], Value::Null);
        assert_eq!(entry["issue"]["state"], Value::Null);
        assert_eq!(shown["preview"]["identifier"], "AAA-1", "A's own issue still previews");
        assert_eq!(shown["preview"]["project"], Value::Null);
        assert_eq!(shown["preview"]["labels"], json!([]));
        let text = serde_json::to_string(&shown).unwrap();
        for forbidden in [b.team.key.as_str(), "B secret project", "b-secret-label"] {
            assert!(!text.contains(forbidden), "the page shows {forbidden} of B");
        }
        Ok(())
    }
}

// ---- Phase 2 task 6 ----
// The MCP read tools, on the PHP dump's dataset. B's values answer like values that name nothing.

/// Calls `tool` as A with `with_b` and with `with_nothing`; the answers must be the same once B's
/// spelling is replaced by the other, and neither may contain anything of B.
async fn assert_like_nothing(
    app: &Application,
    data: &support::php_dataset::PhpDataset,
    tool: &str,
    pairs: Vec<(serde_json::Value, serde_json::Value)>,
    spellings: &[(&str, &str)],
) {
    use support::mcp::{call_tool, text};

    for (with_b, with_nothing) in pairs {
        let leaked = call_tool(app, &data.a.user, tool, with_b.clone()).await;
        let nothing = call_tool(app, &data.a.user, tool, with_nothing).await;
        // What the caller typed may be echoed back; nothing else of B may be.
        let mut answer = text(&leaked).to_owned();
        for (b, other) in spellings {
            answer = answer.replace(b, other);
        }
        assert_nothing_of_b(data, &answer);
        assert_eq!(
            answer,
            text(&nothing),
            "{tool}: B's values answer like values that name nothing: {with_b}"
        );
        assert_eq!(leaked["isError"], nothing["isError"], "{tool}: {with_b}");
    }
}

#[laravel::test]
async fn leak_mcp_issues_get(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let own = call_tool(&app, &data.a.user, "issues-get", json!({ "identifier": "ENG-1" })).await;
    assert!(text(&own).contains("Set up CI pipeline"));
    assert_nothing_of_b(&data, text(&own));

    assert_like_nothing(
        &app,
        &data,
        "issues-get",
        vec![
            (json!({ "identifier": "OPS-1" }), json!({ "identifier": "ZZZ-1" })),
            (json!({ "identifier": "ops-3" }), json!({ "identifier": "zzz-3" })),
            (
                json!({ "identifier": "OPS-1", "workspace_slug": "beta-works" }),
                json!({ "identifier": "ZZZ-1", "workspace_slug": "nowhere" }),
            ),
        ],
        &[("OPS", "ZZZ"), ("ops", "zzz"), ("beta-works", "nowhere")],
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn leak_mcp_board_issues(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let b = &data.b;
    let own = call_tool(&app, &data.a.user, "board-issues", json!({})).await;
    assert!(text(&own).contains("ENG-1"));
    assert_nothing_of_b(&data, text(&own));

    assert_like_nothing(
        &app,
        &data,
        "board-issues",
        vec![
            (json!({ "team": "OPS" }), json!({ "team": "NOPE" })),
            (json!({ "project": "rollout" }), json!({ "project": "no-such-project" })),
            (json!({ "labels": ["infra"] }), json!({ "labels": ["no-such-label"] })),
            (
                json!({ "assignee": b.user.email }),
                json!({ "assignee": "nobody@example.test" }),
            ),
            (
                json!({ "assignee": b.user.id.to_string() }),
                json!({ "assignee": "999999999" }),
            ),
            // Text only B's issues match, an identifier only B's team has, and one that names nothing.
            (
                json!({ "query": "staging cluster" }),
                json!({ "query": "no such text" }),
            ),
            (json!({ "query": "OPS-1" }), json!({ "query": "ZZZ-1" })),
            (
                json!({ "workspace_slug": "beta-works", "view": "mine" }),
                json!({ "workspace_slug": "nowhere", "view": "mine" }),
            ),
        ],
        &[("OPS", "NOPE"), ("beta-works", "nowhere")],
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn leak_mcp_board_issue(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let own = call_tool(&app, &data.a.user, "board-issue", json!({ "identifier": "ENG-1" })).await;
    assert!(text(&own).contains("alpha-lab"));
    assert_nothing_of_b(&data, text(&own));

    assert_like_nothing(
        &app,
        &data,
        "board-issue",
        vec![
            (json!({ "identifier": "OPS-1" }), json!({ "identifier": "ZZZ-1" })),
            (
                json!({ "identifier": "OPS-2", "workspace_slug": "beta-works" }),
                json!({ "identifier": "ZZZ-2", "workspace_slug": "nowhere" }),
            ),
        ],
        &[("OPS", "ZZZ"), ("beta-works", "nowhere")],
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn leak_mcp_inbox_list(app: Application) -> laravel::Result<()> {
    use app::modules::issues::models::{Comment, IssueActivity};
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    // A corrupt B issue assigned to A's user, with a comment of B's member on it.
    let b_issue = data.b.issues[1].id;
    db::query!("UPDATE issues SET assignee_user_id = {data.a.user.id} WHERE id = {b_issue}")
        .update()
        .await?;
    create!(Comment::factory() { issue_id: b_issue, user_id: data.b.user.id, body: "secret of B" }).await?;

    // The app itself moved ENG-1, which is A's.
    create!(IssueActivity::factory() { issue_id: data.a.issues[0].id }).await?;

    let own = call_tool(&app, &data.a.user, "inbox-list", json!({})).await;
    assert!(text(&own).contains("ENG-1"));
    assert_nothing_of_b(&data, text(&own));
    assert!(!text(&own).contains("secret of B"));

    assert_like_nothing(
        &app,
        &data,
        "inbox-list",
        vec![(
            json!({ "workspace_slug": "beta-works" }),
            json!({ "workspace_slug": "nowhere" }),
        )],
        &[],
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn leak_mcp_labels_list(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let own = call_tool(&app, &data.a.user, "labels-list", json!({ "team_key": "ENG" })).await;
    assert!(text(&own).contains("backend"));
    assert_nothing_of_b(&data, text(&own));

    assert_like_nothing(
        &app,
        &data,
        "labels-list",
        vec![
            (json!({ "team_key": "OPS" }), json!({ "team_key": "ZZZ" })),
            (json!({ "team_key": "ops" }), json!({ "team_key": "zzz" })),
            (
                json!({ "team_key": "OPS", "workspace_slug": "beta-works" }),
                json!({ "team_key": "ZZZ", "workspace_slug": "nowhere" }),
            ),
        ],
        &[("OPS", "ZZZ"), ("ops", "zzz"), ("beta-works", "nowhere")],
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn leak_mcp_search(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let own = call_tool(&app, &data.a.user, "search", json!({ "query": "pipeline" })).await;
    assert!(text(&own).contains("ENG-1"));
    assert_nothing_of_b(&data, text(&own));

    assert_like_nothing(
        &app,
        &data,
        "search",
        vec![
            (json!({ "query": "staging" }), json!({ "query": "zzzxxqq" })),
            (json!({ "query": "Rollout" }), json!({ "query": "Zzzxxqq" })),
            (
                json!({ "query": "Operations", "limit": 50 }),
                json!({ "query": "zzzxxqq", "limit": 50 }),
            ),
            (
                json!({ "query": "staging", "workspace_slug": "beta-works" }),
                json!({ "query": "zzzxxqq", "workspace_slug": "nowhere" }),
            ),
        ],
        &[("beta-works", "nowhere")],
    )
    .await;
    Ok(())
}

/// A's rows pointing at B's (corrupt, as rows copied from PHP can be): the board rows, `issues-get`
/// and the graph show A's side only and never fail, and a user who is not a member of A is never
/// named (an assignee or a comment's author who left).
#[laravel::test]
async fn leak_mcp_read_tools_with_corrupt_rows(app: Application) -> laravel::Result<()> {
    use app::modules::issues::models::{Comment, IssueRelation};
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    let (a, b) = (&data.a, &data.b);
    let (linked, restated, related) = (a.issues[0].id, a.issues[1].id, a.issues[2].id);
    let b_state = b.state("Backlog").id;
    let b_issue = b.issues[0].id;
    db::query!(
        "UPDATE issues SET project_id = {b.project.id}, cycle_id = {b.cycle.id}, parent_issue_id = {b_issue},
         assignee_user_id = {b.user.id} WHERE id = {linked}"
    )
    .update()
    .await?;
    db::query!("INSERT INTO issue_labels (issue_id, label_id) VALUES ({linked}, {b.label.id})")
        .update()
        .await?;
    db::query!("UPDATE issues SET workflow_state_id = {b_state} WHERE id = {restated}")
        .update()
        .await?;
    // A relation of A's issue to B's, in both directions, and a comment of B's user on A's issue.
    for (source, target) in [(linked, b_issue), (b_issue, linked)] {
        create!(IssueRelation::factory() { source_issue_id: source, target_issue_id: target, kind: "blocks" }).await?;
    }
    create!(Comment::factory() { issue_id: related, user_id: b.user.id, body: "from outside" }).await?;

    for (tool, arguments) in [
        ("board-issues", json!({})),
        ("board-issue", json!({ "identifier": "ENG-1" })),
        ("board-issue", json!({ "identifier": "ENG-2" })),
        ("issues-get", json!({ "identifier": "ENG-1" })),
        ("issues-get", json!({ "identifier": "ENG-3" })),
        ("inbox-list", json!({})),
        ("search", json!({ "query": "e" })),
    ] {
        let answer = call_tool(&app, &a.user, tool, arguments.clone()).await;
        assert_eq!(answer["isError"], false, "{tool} {arguments}: {answer}");
        let shown = text(&answer);
        for secret in [
            "Beta Works",
            "Rollout",
            "rollout",
            "infra",
            "Ben Example",
            "ben@example.test",
            "Provision staging cluster",
            "OPS-",
        ] {
            assert!(
                !shown.contains(secret),
                "{secret} leaked into {tool} {arguments}: {shown}"
            );
        }
    }
    let detail = support::mcp::payload(&call_tool(&app, &a.user, "issues-get", json!({ "identifier": "ENG-1" })).await);
    assert_eq!(
        detail["assignee"],
        serde_json::Value::Null,
        "a non-member assignee is not named"
    );
    assert_eq!(detail["blocks"], json!([]), "a relation to B's issue is invisible");
    assert_eq!(detail["blocked_by"], json!([]));
    let comments =
        support::mcp::payload(&call_tool(&app, &a.user, "issues-get", json!({ "identifier": "ENG-3" })).await);
    assert_eq!(
        comments["comments"][0]["user"],
        serde_json::Value::Null,
        "the author who is not a member"
    );
    Ok(())
}

// ---- Phase 2 door 2 ----

/// A comment or a plan hanging off a trashed issue, and a plan of a trashed project, reach neither
/// `GET /issues/{identifier}` nor `issues-get`, as in PHP (the parent is reached through a
/// `SoftDeletes` relation there): A's live issue sits in the trashed project and under the trashed
/// issue, and the trashed issue's identifier answers like an unknown one.
#[laravel::test]
async fn leak_rows_under_a_trashed_parent_reach_neither_the_issue_page_nor_issues_get(
    app: Application,
) -> laravel::Result<()> {
    use app::modules::issues::models::Comment;
    use support::mcp::{call_tool, text};

    let (a, _b) = two_workspaces(&app).await?;
    let ws_a = a.door().await?;
    let (live, trashed) = (&a.issues[0], &a.issues[1]);
    let project = create!(Project::factory() { workspace: &a.workspace, name: "Hidden project" }).await?;
    create!(Comment::factory() { issue_id: live.id, user_id: a.user.id, body: "Live comment" }).await?;
    create!(Plan::factory() { planable_type: ISSUE_PLANABLE, planable_id: live.id, content: "Live plan" }).await?;
    create!(Comment::factory() { issue_id: trashed.id, user_id: a.user.id, body: "Hidden comment" }).await?;
    create!(Plan::factory() { planable_type: ISSUE_PLANABLE, planable_id: trashed.id, content: "Hidden issue plan" })
        .await?;
    create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: project.id, content: "Hidden project plan" })
        .await?;
    db::query!("UPDATE issues SET project_id = {project.id}, parent_issue_id = {trashed.id} WHERE id = {live.id}")
        .update()
        .await?;
    ws_a.trash(trashed).await?;
    ws_a.trash(&project).await?;
    let hidden = ["Hidden", "AAA-2"];

    let response = app.get("/issues/AAA-1").acting_as(&a.user).await;
    response.assert_ok();
    let page = serde_json::Value::Object(response.assert_inertia().page().props.clone()).to_string();
    assert!(page.contains("Live comment") && page.contains("Live plan"), "{page}");
    for secret in hidden {
        assert!(!page.contains(secret), "{secret} reached the page: {page}");
    }
    let json_get = async |uri: &str| {
        let response = app
            .get(uri)
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        let status: u16 = response.status().into();
        let json: serde_json::Value = response.json();
        (status, json)
    };
    let gone = json_get("/issues/AAA-2").await;
    assert_eq!(gone.0, 404);
    assert_eq!(
        gone,
        json_get("/issues/AAA-99").await,
        "a trashed issue answers like an unknown one"
    );

    let own = call_tool(&app, &a.user, "issues-get", json!({ "identifier": "AAA-1" })).await;
    assert_eq!(own["isError"], false, "{own}");
    let shown = text(&own);
    assert!(shown.contains("Live comment") && shown.contains("Live plan"), "{shown}");
    for secret in hidden {
        assert!(!shown.contains(secret), "{secret} reached issues-get: {shown}");
    }
    let gone = call_tool(&app, &a.user, "issues-get", json!({ "identifier": "AAA-2" })).await;
    let unknown = call_tool(&app, &a.user, "issues-get", json!({ "identifier": "AAA-99" })).await;
    assert_eq!(gone["isError"], true);
    assert_eq!(text(&gone).replace("AAA-2", "AAA-99"), text(&unknown));

    // The rows are still there: only `query_with_trashed` sees them.
    assert_eq!(ws_a.query::<Plan>().count().await?, 1);
    assert_eq!(ws_a.query_with_trashed::<Plan>().count().await?, 3);
    Ok(())
}

// ---- Phase 2 task 7 ----
// The MCP write tools `issues-update`, `issues-transition` and `issues-link`, on the PHP dump's
// dataset. B's values answer like values that name nothing, and B's rows do not change.

/// Everything the three tools can write in one workspace, as JSON, to compare before and after.
async fn write_tools_state(ws: &CurrentWorkspace) -> laravel::Result<serde_json::Value> {
    use app::modules::issues::models::{IssueActivity, IssueRelation};
    use app::modules::teams::models::IssueLabel;

    Ok(json!({
        "issues": ws.query_with_trashed::<Issue>().order_by(Issue::id).get().await?,
        "labels": ws.query::<IssueLabel>().get().await?.len(),
        "activities": ws.query::<IssueActivity>().order_by(IssueActivity::id).get().await?,
        "plans": ws.query::<Plan>().order_by(Plan::id).get().await?,
        "relations": ws.query::<IssueRelation>().order_by(IssueRelation::id).get().await?,
    }))
}

#[laravel::test]
async fn leak_mcp_issues_update(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, payload, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let (a, b) = (&data.a, &data.b);
    let (ws_a, ws_b) = (a.door().await?, b.door().await?);
    let b_before = write_tools_state(&ws_b).await?;
    let a_before = write_tools_state(&ws_a).await?;

    let (milestone_id, user_id) = (b.milestone.id.to_string(), b.user.id.to_string());
    let probe = |extra: serde_json::Value| {
        let mut arguments = json!({ "identifier": "ENG-2", "skip_plan": true });
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        arguments
    };
    let pairs = [
        ("identifier", "OPS-1", "ZZZ-1", json!({})),
        ("parent", "OPS-1", "ZZZ-1", json!({})),
        (
            "milestone",
            milestone_id.as_str(),
            "999999999",
            json!({ "project_slug": "platform" }),
        ),
        ("assignee", b.user.email.as_str(), "nobody@example.test", json!({})),
        ("assignee", user_id.as_str(), "999999999", json!({})),
        (
            "workspace_slug",
            "beta-works",
            "nowhere",
            json!({ "identifier": "OPS-1" }),
        ),
    ];
    let mut cases = Vec::new();
    for (field, b_value, nothing_value, extra) in pairs {
        let with = |value: &str| {
            let mut arguments = probe(extra.clone());
            arguments[field] = json!(value);
            arguments
        };
        cases.push((with(b_value), with(nothing_value)));
    }
    // What the caller typed is echoed back inside quotes; those spellings are swapped, nothing else.
    let (quoted_milestone, quoted_user) = (format!("'{milestone_id}'"), format!("'{user_id}'"));
    assert_like_nothing(
        &app,
        &data,
        "issues-update",
        cases,
        &[
            ("OPS", "ZZZ"),
            ("beta-works", "nowhere"),
            (quoted_milestone.as_str(), "'999999999'"),
            (quoted_user.as_str(), "'999999999'"),
            (b.user.email.as_str(), "nobody@example.test"),
        ],
    )
    .await;
    assert_eq!(
        write_tools_state(&ws_a).await?,
        a_before,
        "a refused call writes nothing"
    );
    assert_eq!(write_tools_state(&ws_b).await?, b_before, "B is unchanged");

    // Accepted as PHP accepts them: B's project and labels name nothing in A.
    let done = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-update",
            probe(json!({ "project_slug": "rollout", "labels": ["infra"], "cycle_number": 1, "state": "Done" })),
        )
        .await,
    );
    assert_eq!(done["labels_unknown"], json!(["infra"]));
    let issue = ws_a
        .query::<Issue>()
        .filter(Issue::team_id.eq(a.team.id) & Issue::number.eq(2_u64))
        .first()
        .await?
        .expect("A's issue");
    assert_eq!(issue.project_id, None, "B's project is not attached");
    assert_eq!(issue.workflow_state_id, a.state("Done").id);
    // No name of B's reaches the history written for the call.
    let activities = serde_json::to_string(&write_tools_state(&ws_a).await?["activities"]).unwrap();
    assert_nothing_of_b(&data, &activities);
    assert_eq!(
        write_tools_state(&ws_b).await?,
        b_before,
        "B is unchanged after the accepted call"
    );

    // The tool shows A's plan summary and nothing of B.
    let planned = call_tool(
        &app,
        &a.user,
        "issues-update",
        json!({ "identifier": "ENG-2", "plan_content": "A plan", "assignee": "me" }),
    )
    .await;
    assert_nothing_of_b(&data, text(&planned));
    assert_eq!(write_tools_state(&ws_b).await?, b_before, "B is unchanged after a plan");
    Ok(())
}

#[laravel::test]
async fn leak_mcp_issues_update_milestones_of_a_trashed_project_answer_like_missing_ones(
    app: Application,
) -> laravel::Result<()> {
    use support::mcp::{call_tool, error_text};

    let data = support::php_dataset::php_dataset(&app).await?;
    let a = &data.a;
    let ws_a = a.door().await?;
    let mut issue = a.issues[0].clone();
    laravel::model::update!(issue {
        project_id: a.project.id,
        project_milestone_id: a.milestone.id
    })
    .await?;
    ws_a.trash(&a.milestone).await?;
    ws_a.trash(&a.project).await?;

    let by_name = |name: &str| json!({ "identifier": "ENG-1", "milestone": name, "skip_plan": true });
    let existing = call_tool(&app, &a.user, "issues-update", by_name("Alpha")).await;
    let missing = call_tool(&app, &a.user, "issues-update", by_name("Nowhere")).await;
    assert_eq!(
        error_text(&existing).replace("Alpha", "Nowhere"),
        error_text(&missing),
        "the trashed project's milestone is not there"
    );
    Ok(())
}

#[laravel::test]
async fn leak_mcp_issues_transition(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, error_text, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let (a, b) = (&data.a, &data.b);
    let (ws_a, ws_b) = (a.door().await?, b.door().await?);
    // A state only B's team has: it must not be offered, nor found.
    create!(WorkflowState::factory() { team: &b.team, name: "B only", kind: "started", position: 9_u16 }).await?;
    let (a_before, b_before) = (write_tools_state(&ws_a).await?, write_tools_state(&ws_b).await?);

    assert_like_nothing(
        &app,
        &data,
        "issues-transition",
        vec![
            (
                json!({ "identifier": "OPS-1", "to": "Done" }),
                json!({ "identifier": "ZZZ-1", "to": "Done" }),
            ),
            (
                json!({ "identifier": "ENG-1", "to": "B only" }),
                json!({ "identifier": "ENG-1", "to": "Nowhere" }),
            ),
        ],
        &[("OPS", "ZZZ"), ("B only", "Nowhere")],
    )
    .await;
    let workspace_error = call_tool(
        &app,
        &a.user,
        "issues-transition",
        json!({ "identifier": "OPS-1", "to": "Done", "workspace_slug": "beta-works" }),
    )
    .await;
    let nowhere = call_tool(
        &app,
        &a.user,
        "issues-transition",
        json!({ "identifier": "OPS-1", "to": "Done", "workspace_slug": "nowhere" }),
    )
    .await;
    // The text repeats the slug the caller typed, and that is the only difference.
    let workspace_error = error_text(&workspace_error).replace("beta-works", "nowhere");
    assert_eq!(workspace_error, error_text(&nowhere));
    assert_nothing_of_b(&data, &workspace_error);

    // A trashed issue answers like a number that was never used.
    ws_a.trash(&a.issues[2]).await?;
    let trashed = call_tool(
        &app,
        &a.user,
        "issues-transition",
        json!({ "identifier": "ENG-3", "to": "Done" }),
    )
    .await;
    let unknown = call_tool(
        &app,
        &a.user,
        "issues-transition",
        json!({ "identifier": "ENG-99", "to": "Done" }),
    )
    .await;
    assert_eq!(error_text(&trashed).replace("ENG-3", "ENG-99"), error_text(&unknown));

    let a_after = write_tools_state(&ws_a).await?;
    assert_eq!(a_after["activities"], a_before["activities"], "nothing written in A");
    assert_eq!(write_tools_state(&ws_b).await?, b_before, "B is unchanged");
    Ok(())
}

#[laravel::test]
async fn leak_mcp_issues_link(app: Application) -> laravel::Result<()> {
    use app::modules::issues::models::IssueRelation;
    use support::mcp::{call_tool, error_text, payload, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let (a, b) = (&data.a, &data.b);
    let (ws_a, ws_b) = (a.door().await?, b.door().await?);
    // A corrupt row, as rows copied from PHP can be: A's issue related to B's.
    create!(IssueRelation::factory() {
        source_issue_id: a.issues[0].id,
        target_issue_id: b.issues[0].id,
        kind: "related",
    })
    .await?;
    let (a_before, b_before) = (write_tools_state(&ws_a).await?, write_tools_state(&ws_b).await?);

    let mut cases = Vec::new();
    for kind in ["blocks", "related", "duplicate"] {
        for remove in [false, true] {
            cases.push((
                json!({ "from": "ENG-1", "to": "OPS-1", "type": kind, "remove": remove }),
                json!({ "from": "ENG-1", "to": "ZZZ-1", "type": kind, "remove": remove }),
            ));
            cases.push((
                json!({ "from": "OPS-1", "to": "ENG-1", "type": kind, "remove": remove }),
                json!({ "from": "ZZZ-1", "to": "ENG-1", "type": kind, "remove": remove }),
            ));
        }
    }
    cases.push((
        json!({ "from": "OPS-1", "to": "OPS-2", "type": "blocks", "workspace_slug": "beta-works" }),
        json!({ "from": "ZZZ-1", "to": "ZZZ-2", "type": "blocks", "workspace_slug": "nowhere" }),
    ));
    assert_like_nothing(
        &app,
        &data,
        "issues-link",
        cases,
        &[("OPS", "ZZZ"), ("beta-works", "nowhere")],
    )
    .await;
    assert_eq!(write_tools_state(&ws_a).await?, a_before, "nothing written in A");
    assert_eq!(write_tools_state(&ws_b).await?, b_before, "B is unchanged");

    // The corrupt row is invisible from A's side: a link made next to it shows A's graph only.
    let linked = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-link",
            json!({ "from": "ENG-1", "to": "ENG-2", "type": "related" }),
        )
        .await,
    );
    assert_eq!(linked["action"], "created");
    assert_eq!(linked["relations"]["related"][0]["identifier"], "ENG-2");
    assert_eq!(linked["relations"]["related"].as_array().unwrap().len(), 1);
    assert_nothing_of_b(&data, &linked.to_string());

    // A trashed issue answers like a number that was never used.
    ws_a.trash(&a.issues[2]).await?;
    for (trashed, unknown) in [
        (
            json!({ "from": "ENG-1", "to": "ENG-3", "type": "blocks" }),
            json!({ "from": "ENG-1", "to": "ENG-99", "type": "blocks" }),
        ),
        (
            json!({ "from": "ENG-3", "to": "ENG-1", "type": "blocks", "remove": true }),
            json!({ "from": "ENG-99", "to": "ENG-1", "type": "blocks", "remove": true }),
        ),
    ] {
        let trashed = call_tool(&app, &a.user, "issues-link", trashed).await;
        let unknown = call_tool(&app, &a.user, "issues-link", unknown).await;
        assert_eq!(error_text(&trashed).replace("ENG-3", "ENG-99"), error_text(&unknown));
        assert!(!text(&trashed).contains("OPS"));
    }
    assert_eq!(write_tools_state(&ws_b).await?, b_before, "B is unchanged at the end");
    Ok(())
}
// ---- end task 7 ----

// ---- Phase 2 task 8 ----
// The MCP action tools `issues-start`, `issues-archive`, `issues-delete`, `issues-comment` and
// `labels-ensure`, on the PHP dump's dataset. B's values answer like values that name nothing, and
// B's rows are the same afterwards.

/// What these tools can change in B: its issues (trashed ones too, with the columns they write),
/// its comments, its labels and its activity.
async fn b_rows(data: &support::php_dataset::PhpDataset) -> laravel::Result<String> {
    use app::modules::issues::models::{Comment, IssueActivity};

    let ws_b = data.b.door().await?;
    let issues = ws_b.query_with_trashed::<Issue>().order_by(Issue::id).get().await?;
    let issues: Vec<_> = issues
        .iter()
        .map(|issue| {
            (
                issue.id,
                issue.workflow_state_id,
                issue.assignee_user_id,
                issue.started_at,
                issue.archived_at,
                issue.deleted_at,
                issue.git_branch_name.clone(),
                issue.updated_at,
            )
        })
        .collect();
    let labels = ws_b.query::<Label>().order_by(Label::id).pluck(Label::name).await?;
    Ok(format!(
        "{issues:?} comments={} labels={labels:?} activity={}",
        ws_b.query_with_trashed::<Comment>().count().await?,
        ws_b.query::<IssueActivity>().count().await?,
    ))
}

/// `assert_like_nothing`, and B's rows are what they were.
async fn assert_like_nothing_and_b_unchanged(
    app: &Application,
    data: &support::php_dataset::PhpDataset,
    tool: &str,
    pairs: Vec<(serde_json::Value, serde_json::Value)>,
    spellings: &[(&str, &str)],
) -> laravel::Result<()> {
    assert_b_exists(data).await?;
    let before = b_rows(data).await?;
    assert_like_nothing(app, data, tool, pairs, spellings).await;
    assert_eq!(b_rows(data).await?, before, "{tool} changed a row of B");
    Ok(())
}

/// A's own issue, trashed, answers like a number nothing has.
async fn trash_eng_3(data: &support::php_dataset::PhpDataset) -> laravel::Result<()> {
    let ws_a = data.a.door().await?;
    ws_a.trash(&data.a.issues[2]).await
}

#[laravel::test]
async fn leak_mcp_issues_start(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let own = call_tool(&app, &data.a.user, "issues-start", json!({ "identifier": "ENG-2" })).await;
    assert!(text(&own).contains("ENG-2"), "{own}");
    assert_nothing_of_b(&data, text(&own));
    trash_eng_3(&data).await?;

    assert_like_nothing_and_b_unchanged(
        &app,
        &data,
        "issues-start",
        vec![
            (json!({ "identifier": "OPS-1" }), json!({ "identifier": "ZZZ-1" })),
            (json!({ "identifier": "ops-3" }), json!({ "identifier": "zzz-3" })),
            (
                json!({ "identifier": "OPS-2", "workspace_slug": "beta-works" }),
                json!({ "identifier": "ZZZ-2", "workspace_slug": "nowhere" }),
            ),
            (json!({ "identifier": "ENG-3" }), json!({ "identifier": "ENG-99" })),
        ],
        &[
            ("OPS", "ZZZ"),
            ("ops", "zzz"),
            ("beta-works", "nowhere"),
            ("ENG-3", "ENG-99"),
        ],
    )
    .await
}

#[laravel::test]
async fn leak_mcp_issues_archive(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let own = call_tool(&app, &data.a.user, "issues-archive", json!({ "identifier": "ENG-2" })).await;
    assert!(text(&own).contains("ENG-2"), "{own}");
    assert_nothing_of_b(&data, text(&own));
    trash_eng_3(&data).await?;

    assert_like_nothing_and_b_unchanged(
        &app,
        &data,
        "issues-archive",
        vec![
            (json!({ "identifier": "OPS-1" }), json!({ "identifier": "ZZZ-1" })),
            (
                json!({ "identifier": "ops-2", "unarchive": true }),
                json!({ "identifier": "zzz-2", "unarchive": true }),
            ),
            (
                json!({ "identifier": "OPS-2", "workspace_slug": "beta-works" }),
                json!({ "identifier": "ZZZ-2", "workspace_slug": "nowhere" }),
            ),
            (json!({ "identifier": "ENG-3" }), json!({ "identifier": "ENG-99" })),
        ],
        &[
            ("OPS", "ZZZ"),
            ("ops", "zzz"),
            ("beta-works", "nowhere"),
            ("ENG-3", "ENG-99"),
        ],
    )
    .await
}

#[laravel::test]
async fn leak_mcp_issues_delete(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    trash_eng_3(&data).await?;

    assert_like_nothing_and_b_unchanged(
        &app,
        &data,
        "issues-delete",
        vec![
            (
                json!({ "identifier": "OPS-1", "confirm": true }),
                json!({ "identifier": "ZZZ-1", "confirm": true }),
            ),
            (
                json!({ "identifier": "ops-3", "confirm": 1 }),
                json!({ "identifier": "zzz-3", "confirm": 1 }),
            ),
            (
                json!({ "identifier": "OPS-2", "confirm": true, "workspace_slug": "beta-works" }),
                json!({ "identifier": "ZZZ-2", "confirm": true, "workspace_slug": "nowhere" }),
            ),
            (
                json!({ "identifier": "ENG-3", "confirm": true }),
                json!({ "identifier": "ENG-99", "confirm": true }),
            ),
        ],
        &[
            ("OPS", "ZZZ"),
            ("ops", "zzz"),
            ("beta-works", "nowhere"),
            ("ENG-3", "ENG-99"),
        ],
    )
    .await?;

    // Its own: deleted in A, and only there.
    let own = call_tool(
        &app,
        &data.a.user,
        "issues-delete",
        json!({ "identifier": "ENG-2", "confirm": true }),
    )
    .await;
    assert!(text(&own).contains("ENG-2"), "{own}");
    assert_nothing_of_b(&data, text(&own));
    assert_eq!(data.b.door().await?.query::<Issue>().count().await?, 3);
    Ok(())
}

#[laravel::test]
async fn leak_mcp_issues_comment(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let own = call_tool(
        &app,
        &data.a.user,
        "issues-comment",
        json!({ "identifier": "ENG-2", "body": "mine" }),
    )
    .await;
    assert!(text(&own).contains("ENG-2"), "{own}");
    assert_nothing_of_b(&data, text(&own));
    trash_eng_3(&data).await?;

    // A comment on B's issue through A's token answers like an unknown issue and writes nothing.
    assert_like_nothing_and_b_unchanged(
        &app,
        &data,
        "issues-comment",
        vec![
            (
                json!({ "identifier": "OPS-1", "body": "hi" }),
                json!({ "identifier": "ZZZ-1", "body": "hi" }),
            ),
            (
                json!({ "identifier": "ops-3", "body": "hi" }),
                json!({ "identifier": "zzz-3", "body": "hi" }),
            ),
            (
                json!({ "identifier": "OPS-2", "body": "hi", "workspace_slug": "beta-works" }),
                json!({ "identifier": "ZZZ-2", "body": "hi", "workspace_slug": "nowhere" }),
            ),
            (
                json!({ "identifier": "ENG-3", "body": "hi" }),
                json!({ "identifier": "ENG-99", "body": "hi" }),
            ),
        ],
        &[
            ("OPS", "ZZZ"),
            ("ops", "zzz"),
            ("beta-works", "nowhere"),
            ("ENG-3", "ENG-99"),
        ],
    )
    .await?;
    let ws_a = data.a.door().await?;
    let comments = ws_a
        .query_with_trashed::<app::modules::issues::models::Comment>()
        .count()
        .await?;
    assert_eq!(comments, 1, "only the comment on A's own live issue exists");
    Ok(())
}

#[laravel::test]
async fn leak_mcp_labels_ensure(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, payload, text};

    let data = support::php_dataset::php_dataset(&app).await?;
    assert_b_exists(&data).await?;
    let own = call_tool(
        &app,
        &data.a.user,
        "labels-ensure",
        json!({ "team_key": "ENG", "labels": ["backend", "ops-only"] }),
    )
    .await;
    assert_eq!(payload(&own)["existing"], json!(["backend"]));
    assert_nothing_of_b(&data, text(&own));

    assert_like_nothing_and_b_unchanged(
        &app,
        &data,
        "labels-ensure",
        vec![
            (
                json!({ "team_key": "OPS", "labels": ["infra", "new"] }),
                json!({ "team_key": "ZZZ", "labels": ["infra", "new"] }),
            ),
            (
                json!({ "team_key": "ops", "labels": ["x"] }),
                json!({ "team_key": "zzz", "labels": ["x"] }),
            ),
            (
                json!({ "team_key": "OPS", "labels": ["x"], "workspace_slug": "beta-works" }),
                json!({ "team_key": "ZZZ", "labels": ["x"], "workspace_slug": "nowhere" }),
            ),
        ],
        &[("OPS", "ZZZ"), ("ops", "zzz"), ("beta-works", "nowhere")],
    )
    .await?;

    // B's label name is not A's: ensuring it on A's team creates A's own and leaves B's alone.
    let before = b_rows(&data).await?;
    let created = call_tool(
        &app,
        &data.a.user,
        "labels-ensure",
        json!({ "team_key": "ENG", "labels": ["infra"] }),
    )
    .await;
    assert_eq!(payload(&created)["created"], json!(["infra"]));
    assert_eq!(payload(&created)["existing"], json!([]));
    assert_eq!(b_rows(&data).await?, before);
    Ok(())
}
// ---- end Phase 2 task 8 ----

// ---- Phase 2 task 11 ----
/// `GET /issues` and `issues-list` name an assignee only while they are a member of the current
/// workspace, as `issues/Show` and the read tools do (deviation: PHP names any user row).
#[laravel::test]
async fn leak_issues_index_and_issues_list_name_assignees_only_while_members(app: Application) -> laravel::Result<()> {
    use support::mcp::{call_tool, payload};

    let (a, b) = two_workspaces(&app).await?;
    let leaver = User::factory().create().await?;
    support::join(&a.workspace, &leaver, "member").await?;
    let (kept, left, foreign) = (a.issues[0].id, a.issues[1].id, a.issues[2].id);
    db::query!("UPDATE issues SET assignee_user_id = {a.user.id} WHERE id = {kept}")
        .update()
        .await?;
    db::query!("UPDATE issues SET assignee_user_id = {leaver.id} WHERE id = {left}")
        .update()
        .await?;
    db::query!("UPDATE issues SET assignee_user_id = {b.user.id} WHERE id = {foreign}")
        .update()
        .await?;
    let assignees = |props: &serde_json::Value| {
        let mut rows: Vec<(u64, serde_json::Value)> = props["issues"]
            .as_array()
            .unwrap()
            .iter()
            .map(|issue| (issue["id"].as_u64().unwrap(), issue["assignee"].clone()))
            .collect();
        rows.sort_by_key(|(id, _)| *id);
        rows
    };
    let listed = |answer: &serde_json::Value| {
        let mut rows: Vec<(String, serde_json::Value)> = payload(answer)["issues"]
            .as_array()
            .unwrap()
            .iter()
            .map(|issue| {
                (
                    issue["identifier"].as_str().unwrap().to_owned(),
                    issue["assignee"].clone(),
                )
            })
            .collect();
        rows.sort_by(|left, right| left.0.cmp(&right.0));
        rows
    };
    let page = props_without_filters(&app, &a.user, "").await;
    let user_json = |user: &User| json!({ "id": user.id, "name": user.name, "email": user.email });
    assert_eq!(
        assignees(&page),
        vec![
            (kept, user_json(&a.user)),
            (left, user_json(&leaver)),
            (foreign, serde_json::Value::Null),
        ],
        "a member is named, B's user is not"
    );
    assert!(!page.to_string().contains(&b.user.email));
    let tool = call_tool(&app, &a.user, "issues-list", json!({})).await;
    assert_eq!(
        listed(&tool),
        vec![
            ("AAA-1".to_owned(), json!(a.user.name)),
            ("AAA-2".to_owned(), json!(leaver.name)),
            ("AAA-3".to_owned(), serde_json::Value::Null),
        ],
        "{tool}"
    );

    db::query!("DELETE FROM workspace_members WHERE user_id = {leaver.id}")
        .statement()
        .await?;
    let page = props_without_filters(&app, &a.user, "").await;
    assert_eq!(assignees(&page)[1], (left, serde_json::Value::Null), "a user who left");
    assert!(!page.to_string().contains(&leaver.email));
    let tool = call_tool(&app, &a.user, "issues-list", json!({})).await;
    assert_eq!(
        listed(&tool)[1],
        ("AAA-2".to_owned(), serde_json::Value::Null),
        "{tool}"
    );
    Ok(())
}
// ---- end Phase 2 task 11 ----

// ---- Phase 3 task 6 ----
/// The cycles routes with B's team key, B's cycle numbers and B's rows pointing at A's cycles: the
/// answer is the one for keys and numbers that name nothing, and B's rows are untouched.
mod phase_3_cycles {
    use app::models::User;
    use app::modules::cycles::models::Cycle;
    use app::modules::issues::models::Issue;
    use app::modules::projects::models::Project;
    use laravel::model::create;
    use laravel::testing::prelude::*;
    use laravel::time::ToSpan;
    use serde_json::{Value, json};

    use crate::support::{WsFixture, two_workspaces};

    async fn current_cycle(team: &WsFixture, number: u32) -> laravel::Result<Cycle> {
        let now = laravel::now().timestamp();
        create!(Cycle::factory() {
            team: &team.team,
            number: number,
            starts_at: now - 48.hours(),
            ends_at: now + 48.hours(),
        })
        .await
    }

    async fn answer(app: &Application, user: &User, method: &str, uri: &str, body: Value) -> (u16, Value) {
        let request = match method {
            "GET" => app.get(uri),
            "POST" => app.post(uri),
            _ => app.patch(uri),
        }
        .acting_as(user)
        .header("accept", "application/json");
        let response = if method == "GET" {
            request.await
        } else {
            request.json(body).await
        };
        (response.status().as_u16(), response.json())
    }

    async fn cycles_of(team: &WsFixture) -> laravel::Result<Vec<(u32, String)>> {
        let rows = Cycle::query()
            .filter(Cycle::team_id.eq(team.team.id))
            .order_by(Cycle::number)
            .get()
            .await?;
        Ok(rows.into_iter().map(|cycle| (cycle.number, cycle.name)).collect())
    }

    #[laravel::test]
    async fn leak_cycle_routes_with_the_keys_and_numbers_of_b(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        current_cycle(&a, 1).await?;
        current_cycle(&b, 7).await?;
        let b_before = cycles_of(&b).await?;
        let a_before = cycles_of(&a).await?;
        let dates = json!({ "starts_at": "2026-05-01", "ends_at": "2026-05-08" });

        // B's team key is a key that names nothing.
        for (method, uri) in [
            ("GET", "/cycles/7?team=BBB"),
            ("GET", "/cycles/7?team=NOPE"),
            ("POST", "/cycles?team=BBB"),
            ("POST", "/cycles?team=NOPE"),
            ("PATCH", "/cycles/7?team=BBB"),
            ("PATCH", "/cycles/7?team=NOPE"),
            ("POST", "/cycles/7/close?team=BBB"),
            ("POST", "/cycles/7/close?team=NOPE"),
        ] {
            let (status, body) = answer(&app, &a.user, method, uri, dates.clone()).await;
            assert_eq!(
                (status, &body["message"]),
                (404, &json!("Team not found.")),
                "{method} {uri}"
            );
        }
        // B's number on A's team is a number that names nothing.
        for (method, uri) in [
            ("GET", "/cycles/7?team=AAA"),
            ("PATCH", "/cycles/7?team=AAA"),
            ("POST", "/cycles/7/close?team=AAA"),
        ] {
            let stolen = json!({ "name": "stolen", "carry_to": "backlog" });
            let (status, body) = answer(&app, &a.user, method, uri, stolen).await;
            assert_eq!(
                (status, &body["message"]),
                (404, &json!("Cycle not found.")),
                "{method} {uri}"
            );
        }
        assert_eq!(cycles_of(&b).await?, b_before, "B's cycles are untouched");
        assert_eq!(cycles_of(&a).await?, a_before, "and so are A's");
        Ok(())
    }

    #[laravel::test]
    async fn leak_the_index_with_the_key_of_b_is_the_empty_page(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        current_cycle(&a, 1).await?;
        current_cycle(&b, 7).await?;
        let page = |uri: &'static str| {
            let (app, user) = (&app, &a.user);
            async move {
                let response = app.get(uri).acting_as(user).await;
                response.assert_ok();
                let props = response.assert_inertia().page().props.clone();
                (props["cycles"].clone(), props["team"].clone(), props["filters"].clone())
            }
        };
        for key in ["BBB", "NOPE"] {
            let (cycles, team, filters) = page(if key == "BBB" {
                "/cycles?team=BBB"
            } else {
                "/cycles?team=NOPE"
            })
            .await;
            assert_eq!(
                (cycles, team, filters),
                (json!([]), Value::Null, json!({ "team": key }))
            );
        }
        let (cycles, team, _) = page("/cycles?team=AAA").await;
        assert_eq!(
            (cycles.as_array().unwrap().len(), team["key"].as_str()),
            (1, Some("AAA"))
        );
        Ok(())
    }

    #[laravel::test]
    async fn leak_an_issue_of_b_pointing_at_a_cycle_of_a_shows_nothing_of_b(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let cycle = current_cycle(&a, 1).await?;
        Issue::factory()
            .in_team(&a.team, &a.states[4], &a.user)
            .create()
            .number(50)
            .title("Mine")
            .cycle_id(cycle.id)
            .await?;
        // A corrupt copy: B's issue carries A's cycle id.
        Issue::factory()
            .in_team(&b.team, &b.states[4], &b.user)
            .create()
            .number(50)
            .title("Secret title of B")
            .cycle_id(cycle.id)
            .assignee_user_id(b.user.id)
            .await?;

        // And A's issues pointing at B's state and B's label.
        let b_label =
            create!(app::modules::teams::models::Label::factory() { team: &b.team, name: "Secret label of B" }).await?;
        let corrupt = Issue::factory()
            .in_team(&a.team, &a.states[4], &a.user)
            .create()
            .number(51)
            .title("Mine, with a state of B")
            .cycle_id(cycle.id)
            .workflow_state_id(b.states[4].id)
            .await?;
        create!(app::modules::teams::models::IssueLabel::factory() { issue_id: corrupt.id, label_id: b_label.id })
            .await?;

        let show = app.get("/cycles/1?team=AAA").acting_as(&a.user).await;
        show.assert_ok();
        let page = show.assert_inertia();
        let props = &page.page().props;
        let text = serde_json::to_string(props).unwrap();
        assert!(text.contains("Mine"));
        assert!(!text.contains("Secret title of B"), "B's issue is not on the page");
        assert!(!text.contains(&b.user.email), "nor is B's user");
        assert!(!text.contains("Secret label of B"), "nor B's label");
        assert_eq!(
            props["progress"],
            json!({ "total": 2, "completed": 1, "started": 0, "percent": 50, "scope_change_percent": null }),
            "B's issue is not counted and an issue with a state of B is not completed"
        );
        let own = props["issues"]
            .as_array()
            .unwrap()
            .iter()
            .find(|issue| issue["number"] == 51)
            .unwrap();
        assert_eq!((&own["state"], &own["labels"]), (&Value::Null, &json!([])));
        assert_eq!(props["labels_breakdown"], json!([]));

        let index = app.get("/cycles?team=AAA").acting_as(&a.user).await;
        let rows = index.assert_inertia().page().props["cycles"].clone();
        assert_eq!(rows[0]["scope"], 2, "the index does not count B's issue either");
        Ok(())
    }

    #[laravel::test]
    async fn leak_a_project_of_b_on_an_issue_of_a_is_shown_as_none(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let cycle = current_cycle(&a, 1).await?;
        let b_project = create!(Project::factory() { workspace: &b.workspace, name: "Secret project of B" }).await?;
        Issue::factory()
            .in_team(&a.team, &a.states[4], &a.user)
            .create()
            .number(50)
            .cycle_id(cycle.id)
            .project_id(b_project.id)
            .await?;
        let show = app.get("/cycles/1?team=AAA").acting_as(&a.user).await;
        show.assert_ok();
        let page = show.assert_inertia();
        let props = &page.page().props;
        assert_eq!(props["issues"][0]["project"], Value::Null);
        assert_eq!(props["projects_breakdown"][0]["project"], Value::Null);
        assert!(!serde_json::to_string(props).unwrap().contains("Secret project of B"));
        Ok(())
    }
}
// ---- end Phase 3 task 6 ----
// ---- Phase 3 task 4 ----
mod projects_read_leaks {
    use super::*;
    use app::modules::projects::models::ProjectActivity;

    async fn get_json(app: &Application, user: &User, uri: &str) -> (u16, serde_json::Value) {
        let response = app.get(uri).acting_as(user).header("accept", "application/json").await;
        let text = response.text();
        // A page answers HTML to a plain GET: keep its text; errors and previews are JSON.
        let body = serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text));
        (response.status().into(), body)
    }

    /// B's project slug and B's milestone id, asked by a member of A: the answer of a nonexistent
    /// one, on the four read routes; A's own rows are listed.
    #[laravel::test]
    async fn leak_project_read_routes(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let a_project = create!(Project::factory() { workspace: &a.workspace, slug: "mine", name: "Mine" }).await?;
        let a_milestone = create!(ProjectMilestone::factory() { project: &a_project }).await?;
        let b_project = create!(Project::factory() { workspace: &b.workspace, slug: "theirs", name: "Theirs" }).await?;
        let b_milestone = create!(ProjectMilestone::factory() { project: &b_project }).await?;

        let list = get_json(&app, &a.user, "/projects").await;
        assert_eq!(list.0, 200);
        let page = app.get("/projects").acting_as(&a.user).await;
        let names: Vec<String> = page.assert_inertia().page().props["projects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|project| project["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["Mine"]);
        let filtered = app.get("/projects?team=BBB").acting_as(&a.user).await;
        // B's team key is no team here (PHP: an unknown key filters nothing): A's own list, no team.
        assert_eq!(
            filtered.assert_inertia().page().props["projects"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(filtered.assert_inertia().page().props["team"], json!(null));

        for (route, own) in [("/projects/{}", 200), ("/projects/{}/preview", 200)] {
            let mine = get_json(&app, &a.user, &route.replace("{}", "mine")).await;
            assert_eq!(mine.0, own, "{route}: A's own project");
            let theirs = get_json(&app, &a.user, &route.replace("{}", "theirs")).await;
            let nothing = get_json(&app, &a.user, &route.replace("{}", "nothing")).await;
            assert_eq!(theirs, nothing, "{route}: B's project answers like a nonexistent one");
            assert_eq!(theirs.0, 404);
        }
        let milestone = |slug: &str, id: u64| format!("/projects/{slug}/milestones/{id}");
        assert_eq!(get_json(&app, &a.user, &milestone("mine", a_milestone.id)).await.0, 200);
        let theirs = get_json(&app, &a.user, &milestone("theirs", b_milestone.id)).await;
        let nothing = get_json(&app, &a.user, &milestone("nothing", b_milestone.id)).await;
        assert_eq!(theirs, nothing, "B's project and milestone");
        // B's milestone under A's project: the message of a milestone that is not there.
        let crossed = get_json(&app, &a.user, &milestone("mine", b_milestone.id)).await;
        let unknown = get_json(&app, &a.user, &milestone("mine", 999_999_999)).await;
        assert_eq!(crossed, unknown);
        assert_eq!(crossed.0, 404);
        Ok(())
    }

    /// Corrupt rows of A's project that point at B: an issue of B, a label of B, an activity naming
    /// B's label, milestone and user, B's user as lead and member. Nothing of B shows, nothing is a 500.
    #[laravel::test]
    async fn leak_project_read_corrupt_rows(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let project = create!(Project::factory() {
            workspace: &a.workspace, slug: "mine", name: "Mine", lead_user_id: b.user.id,
        })
        .await?;
        let milestone = create!(ProjectMilestone::factory() { project: &project, name: "Own milestone" }).await?;
        let b_label = create!(Label::factory() { team: &b.team, name: "secret-label" }).await?;
        let b_project = create!(Project::factory() { workspace: &b.workspace, name: "Theirs" }).await?;
        let b_milestone = create!(ProjectMilestone::factory() { project: &b_project, name: "secret-ms" }).await?;

        // An issue of B (B's team and state, a title of B's) claiming A's project and milestone, and
        // one of A as the control.
        // B's issue is in a state that is not `completed` but has `completed_at`, so the preview's
        // count and the state-based counts and percentages each tell it from A's (Done) issue.
        let leaked = Issue::factory()
            .in_team(&b.team, &b.states[2], &b.user)
            .create()
            .number(77)
            .title("secret-issue")
            .project_id(project.id)
            .project_milestone_id(milestone.id)
            .completed_at(laravel::now().timestamp())
            .await?;
        // A's own issue is assigned to B's user: not a member here, so unassigned.
        let own = Issue::factory()
            .in_team(&a.team, &a.states[4], &a.user)
            .create()
            .number(78)
            .title("own-issue")
            .project_id(project.id)
            .project_milestone_id(milestone.id)
            .assignee_user_id(b.user.id)
            .await?;
        // Join rows and resources that point at B: A's team and B's team on the project, B's label
        // on A's issue, a file resource created by B's user, and a resource and file of B's own.
        let (project_id, own_id, a_team, b_team) = (project.id, own.id, a.team.id, b.team.id);
        let b_label_id = b_label.id;
        db::query!(
            "INSERT INTO project_teams (project_id, team_id) VALUES ({project_id}, {a_team}), ({project_id}, {b_team})"
        )
        .statement()
        .await?;
        db::query!("INSERT INTO issue_labels (issue_id, label_id) VALUES ({own_id}, {b_label_id})")
            .statement()
            .await?;
        let own_file = create!(app::modules::projects::models::ProjectResource::factory() {
            project_id: project.id, kind: "file", name: "own.pdf", url: Option::<String>::None,
            created_by_user_id: b.user.id,
        })
        .await?;
        create!(app::modules::media::models::Media::factory() {
            model_type: app::modules::media::models::PROJECT_RESOURCE_MEDIA,
            model_id: own_file.id, file_name: "own.pdf",
        })
        .await?;
        let b_file = create!(app::modules::projects::models::ProjectResource::factory() {
            project_id: b_project.id, kind: "file", name: "secret-file.pdf", url: Option::<String>::None,
        })
        .await?;
        create!(app::modules::media::models::Media::factory() {
            model_type: app::modules::media::models::PROJECT_RESOURCE_MEDIA,
            model_id: b_file.id, file_name: "secret-file.pdf",
        })
        .await?;
        let (project_id, label_id) = (project.id, b_label.id);
        db::query!("INSERT INTO project_labels (project_id, label_id) VALUES ({project_id}, {label_id})")
            .statement()
            .await?;
        let (project_id, user_id) = (project.id, b.user.id);
        db::query!("INSERT INTO project_members (project_id, user_id, role) VALUES ({project_id}, {user_id}, 'lead')")
            .statement()
            .await?;
        for (kind, payload) in [
            (
                "label_added",
                json!({ "label_id": b_label.id, "label_name": "secret-label", "label_color": "#000" }),
            ),
            (
                "milestone_added",
                json!({ "milestone_id": b_milestone.id, "milestone_name": "secret-ms" }),
            ),
            ("lead_set", json!({ "user_id": b.user.id, "user_name": "secret-user" })),
        ] {
            create!(ProjectActivity::factory() {
                project_id: project.id, actor_user_id: b.user.id, kind: kind, payload: payload,
            })
            .await?;
        }

        for uri in [
            "/projects".to_owned(),
            "/projects/mine".to_owned(),
            "/projects/mine/preview".to_owned(),
            format!("/projects/mine/milestones/{}", milestone.id),
        ] {
            let (status, body) = get_json(&app, &a.user, &uri).await;
            assert_eq!(status, 200, "{uri}");
            let text = body.to_string();
            for secret in [
                "secret-issue",
                "secret-label",
                "secret-ms",
                "secret-user",
                "secret-file",
                b.user.email.as_str(),
                b.user.name.as_str(),
                b.team.key.as_str(),
            ] {
                assert!(!text.contains(secret), "{uri} shows {secret}");
            }
        }
        let page = app.get("/projects/mine").acting_as(&a.user).await;
        let props = page.assert_inertia().page().props.clone();
        assert_eq!(
            props["progress"]["total"], 1,
            "only A's issue is counted ({} is B's)",
            leaked.id
        );
        assert_eq!(props["issues"][0]["title"], "own-issue");
        assert_eq!(props["issues"][0]["id"], own.id);
        assert_eq!(props["project"]["lead"], json!(null));
        assert_eq!(props["labels"], json!([]));
        assert_eq!(
            props["issues"][0]["assignee"],
            json!(null),
            "B's user is not a member here"
        );
        assert_eq!(
            props["issues"][0]["labels"],
            json!([]),
            "B's label is not readable here"
        );
        assert_eq!(
            props["assignees"],
            json!([{ "user": null, "total": 1, "completed": 1, "percent": 100 }])
        );
        // The project's teams: A's own, not B's; so are the states and the label pool.
        let team_ids: Vec<u64> = props["project"]["teams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|team| team["id"].as_u64().unwrap())
            .collect();
        assert_eq!(team_ids, [a.team.id]);
        let state_ids: Vec<u64> = props["states"]
            .as_array()
            .unwrap()
            .iter()
            .map(|state| state["id"].as_u64().unwrap())
            .collect();
        assert!(!state_ids.is_empty() && state_ids.iter().all(|id| a.state_ids().contains(id)));
        assert_eq!(props["available_labels"], json!([]), "B's label is not in the pool");
        // The milestone's counts and the resource's creator.
        assert_eq!(props["project"]["milestones"][0]["issue_count"], 1);
        assert_eq!(props["project"]["milestones"][0]["completed_count"], 1);
        assert_eq!(props["project"]["milestones"][0]["percent"], 100);
        assert_eq!(props["project"]["resources"][0]["creator"], json!(null));
        assert_eq!(props["project"]["resources"].as_array().unwrap().len(), 1);

        let (_, preview) = get_json(&app, &a.user, "/projects/mine/preview").await;
        assert_eq!(preview["issues"]["total"], 1, "the preview counts only A's issues");
        assert_eq!(preview["issues"]["completed"], 0, "B's completed_at is not counted");

        let page = app
            .get(format!("/projects/mine/milestones/{}", milestone.id))
            .acting_as(&a.user)
            .await;
        let props = page.assert_inertia().page().props.clone();
        assert_eq!(props["progress"]["total"], 1);
        assert_eq!(props["progress"]["completed"], 1);
        assert_eq!(props["progress"]["percent"], 100);
        assert_eq!(props["milestones"][0]["percent"], 100);
        assert_eq!(props["assignees"].as_array().unwrap().len(), 1);
        assert_eq!(props["assignees"][0]["user"], json!(null));
        let team_ids: Vec<u64> = props["project"]["teams"]
            .as_array()
            .unwrap()
            .iter()
            .map(|team| team["id"].as_u64().unwrap())
            .collect();
        assert_eq!(team_ids, [a.team.id]);

        let list = app.get("/projects").acting_as(&a.user).await;
        let list = list.assert_inertia().page().props["projects"][0].clone();
        assert_eq!(list["total_issues"], 1);
        assert_eq!(list["completed_issues"], 1);
        assert_eq!(list["lead"], json!(null));
        assert_eq!(list["members"], json!([]));
        Ok(())
    }
}
// ---- end Phase 3 task 4 ----

// ---- Phase 3 task 2: project create and edit routes ----

/// B's slug answers like an unknown one on all three routes that take a slug, with a valid body and
/// with an invalid one (the project is found, or not, before anything is validated); B's rows are
/// untouched.
#[laravel::test]
async fn leak_project_write_routes_take_b_slug_for_an_unknown_one(app: Application) -> laravel::Result<()> {
    use app::modules::projects::models::{ProjectActivity, ProjectTeam};

    let (a, b) = two_workspaces(&app).await?;
    let own = create!(Project::factory() { workspace: &a.workspace }).await?;
    let foreign = create!(Project::factory() { workspace: &b.workspace }).await?;
    let foreign_milestone = create!(ProjectMilestone::factory() { project: &foreign }).await?;
    let b_state = || async {
        Ok::<_, laravel::Error>(json!({
            "projects": Project::query().filter(Project::workspace_id.eq(b.workspace.id)).order_by(Project::id).get().await?,
            "milestones": ProjectMilestone::query().filter(ProjectMilestone::project_id.eq(foreign.id)).order_by(ProjectMilestone::id).get().await?,
            "activities": ProjectActivity::query().filter(ProjectActivity::project_id.eq(foreign.id)).count().await?,
            "teams": ProjectTeam::query().filter(ProjectTeam::project_id.eq(foreign.id)).count().await?,
        }))
    };
    let before = b_state().await?;

    let tries = |slug: String, milestone: u64| {
        vec![
            ("patch", format!("/projects/{slug}"), json!({ "name": "Taken" })),
            ("patch", format!("/projects/{slug}"), json!({ "name": "" })),
            (
                "post",
                format!("/projects/{slug}/milestones"),
                json!({ "name": "Taken" }),
            ),
            ("post", format!("/projects/{slug}/milestones"), json!({})),
            (
                "patch",
                format!("/projects/{slug}/milestones/{milestone}"),
                json!({ "name": "Taken" }),
            ),
            (
                "patch",
                format!("/projects/{slug}/milestones/{milestone}"),
                json!({ "name": "" }),
            ),
        ]
    };
    let answer = |response: &laravel::testing::TestResponse| (response.status().as_u16(), response.json());
    for (foreign_try, unknown_try) in tries(foreign.slug.clone(), foreign_milestone.id)
        .into_iter()
        .zip(tries("no-such-project".to_owned(), foreign_milestone.id))
    {
        let mut answers = Vec::new();
        for (verb, uri, body) in [foreign_try, unknown_try] {
            let request = if verb == "post" {
                app.post(&uri)
            } else {
                app.patch(&uri)
            };
            let response = request
                .acting_as(&a.user)
                .header("accept", "application/json")
                .json(body)
                .await;
            answers.push(answer(&response));
        }
        assert_eq!(answers[0].0, 404, "{answers:?}");
        assert_eq!(answers[0], answers[1], "B's slug answers like an unknown one");
    }
    assert_eq!(b_state().await?, before, "B's rows are unchanged");
    assert!(Project::find(own.id).await?.is_some(), "A's own project is there");
    Ok(())
}

/// B's milestone id on A's project is "Milestone not found.", like an unknown id, with a valid and
/// with an invalid body.
#[laravel::test]
async fn leak_project_milestone_update_of_b_milestone_on_a_project(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let own = create!(Project::factory() { workspace: &a.workspace }).await?;
    let own_milestone = create!(ProjectMilestone::factory() { project: &own, name: "Mine" }).await?;
    let foreign = create!(Project::factory() { workspace: &b.workspace }).await?;
    let foreign_milestone = create!(ProjectMilestone::factory() { project: &foreign, name: "Theirs" }).await?;
    for body in [json!({ "name": "Taken" }), json!({ "name": "" })] {
        let mut answers = Vec::new();
        for id in [foreign_milestone.id, 999_999] {
            let response = app
                .patch(format!("/projects/{}/milestones/{id}", own.slug))
                .acting_as(&a.user)
                .header("accept", "application/json")
                .json(body.clone())
                .await;
            answers.push((response.status().as_u16(), response.json()));
        }
        assert_eq!(answers[0].0, 404);
        assert_eq!(answers[0], answers[1]);
    }
    assert_eq!(
        ProjectMilestone::find_or_fail(foreign_milestone.id).await?.name,
        "Theirs"
    );
    assert_eq!(ProjectMilestone::find_or_fail(own_milestone.id).await?.name, "Mine");
    Ok(())
}

/// A user of B as the lead is refused like a user nobody knows; B's team key is dropped; nothing of
/// A's or B's changes.
#[laravel::test]
async fn leak_project_create_with_b_lead_and_b_team(app: Application) -> laravel::Result<()> {
    use app::modules::projects::models::ProjectTeam;

    let (a, b) = two_workspaces(&app).await?;
    let answer = |lead: u64| {
        let app = &app;
        let user = &a.user;
        async move {
            let response = app
                .post("/projects")
                .acting_as(user)
                .header("accept", "application/json")
                .json(json!({ "name": "Led", "lead_user_id": lead }))
                .await;
            (response.status().as_u16(), response.json())
        }
    };
    let foreign = answer(b.user.id).await;
    assert_eq!(foreign.0, 422);
    assert_eq!(foreign, answer(999_999).await, "B's user answers like nobody");
    assert_eq!(Project::query().count().await?, 0);

    let response = app
        .post("/projects")
        .acting_as(&a.user)
        .json(json!({ "name": "Mine", "team_keys": [b.team.key, a.team.key] }))
        .await;
    assert_eq!(response.status().as_u16(), 302);
    let project = Project::query()
        .filter(Project::name.eq("Mine"))
        .first()
        .await?
        .unwrap();
    assert_eq!(project.workspace_id, a.workspace.id);
    let links = ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(project.id))
        .get()
        .await?;
    assert_eq!(
        links.iter().map(|link| link.team_id).collect::<Vec<_>>(),
        vec![a.team.id]
    );
    Ok(())
}
// ---- end Phase 3 task 2 ----

// ---- Phase 3 task 3 ----

/// Every row of workspace B the task 3.3 routes could reach, for a before/after comparison.
async fn p33_b_rows(b: &support::WsFixture) -> laravel::Result<serde_json::Value> {
    use app::modules::media::models::Media;
    use app::modules::projects::models::{ProjectActivity, ProjectLabel, ProjectMember, ProjectResource};
    let projects: Vec<u64> = Project::query()
        .filter(Project::workspace_id.eq(b.workspace.id))
        .pluck(Project::id)
        .await?;
    Ok(json!({
        "projects": Project::query().filter(Project::workspace_id.eq(b.workspace.id)).order_by(Project::id).get().await?,
        "issues": Issue::query().filter(Issue::workspace_id.eq(b.workspace.id)).order_by(Issue::id).get().await?,
        "milestones": ProjectMilestone::query().filter(ProjectMilestone::project_id.is_in(projects.clone())).order_by(ProjectMilestone::id).get().await?,
        "members": ProjectMember::query().filter(ProjectMember::project_id.is_in(projects.clone())).order_by(ProjectMember::id).get().await?,
        "labels": ProjectLabel::query().filter(ProjectLabel::project_id.is_in(projects.clone())).order_by(ProjectLabel::id).get().await?,
        "activities": ProjectActivity::query().filter(ProjectActivity::project_id.is_in(projects.clone())).count().await?,
        "resources": ProjectResource::query().filter(ProjectResource::project_id.is_in(projects.clone())).count().await?,
        "plans": Plan::query().filter(Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::planable_id.is_in(projects)).count().await?,
        "media": Media::query().count().await?,
        "b_labels": Label::query().filter(Label::team_id.eq(b.team.id)).get().await?,
    }))
}

/// B's projects (a live one and one in the trash, each with a milestone, a member, a label, a plan
/// and a file) named by a user of A on every task 3.3 route: the answer is the one for a slug nobody
/// has, and nothing of B changes.
#[laravel::test]
async fn leak_project_lifecycle_routes_with_another_workspaces_slugs(app: Application) -> laravel::Result<()> {
    use app::modules::media::models::{Media, PROJECT_RESOURCE_MEDIA};
    use app::modules::projects::models::{ProjectLabel, ProjectMember, ProjectResource, ProjectTeam};
    let (a, b) = two_workspaces(&app).await?;
    let b_door = b.door().await?;
    let b_label = create!(Label::factory() { team: &b.team, name: "b-label" }).await?;
    for (slug, trashed) in [("b-live", false), ("b-trashed", true)] {
        let mut project = create!(Project::factory() { workspace: &b.workspace, slug: slug }).await?;
        create!(ProjectMilestone::factory() { project: &project, name: "B milestone" }).await?;
        create!(ProjectMember::factory() { project_id: project.id, user_id: b.user.id }).await?;
        b_door
            .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[b.team.id])
            .await?;
        b_door
            .pivot(ProjectLabel::project_id, project.id, ProjectLabel::label_id)
            .attach(&[b_label.id])
            .await?;
        create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: project.id, format: "md", content: "B" }).await?;
        let file = create!(ProjectResource::factory() { project_id: project.id, kind: "file", name: "b.pdf", url: None::<String> }).await?;
        create!(Media::factory() { model_type: PROJECT_RESOURCE_MEDIA, model_id: file.id }).await?;
        if trashed {
            laravel::model::update!(project {
                deleted_at: laravel::now()
            })
            .await?;
        }
    }
    let before = p33_b_rows(&b).await?;

    let answer = |method: &'static str, uri: String, body: serde_json::Value| {
        let app = &app;
        let user = &a.user;
        async move {
            let request = match method {
                "POST" => app.post(&uri),
                _ => app.delete(&uri),
            };
            let response = request
                .acting_as(user)
                .header("accept", "application/json")
                .json(body)
                .await;
            (response.status().as_u16(), response.json())
        }
    };
    for slug in ["b-live", "b-trashed"] {
        for (method, path, body) in [
            ("DELETE", String::new(), json!({})),
            ("POST", "/restore".to_owned(), json!({})),
            ("DELETE", "/force".to_owned(), json!({})),
            ("POST", "/members".to_owned(), json!({ "user_id": a.user.id })),
            ("DELETE", format!("/members/{}", b.user.id), json!({})),
            ("POST", "/labels".to_owned(), json!({ "label_id": b_label.id })),
            ("DELETE", format!("/labels/{}", b_label.id), json!({})),
        ] {
            let foreign = answer(method, format!("/projects/{slug}{path}"), body.clone()).await;
            let nobody = answer(method, format!("/projects/nope{path}"), body).await;
            assert_eq!(foreign.0, 404, "{method} {slug}{path}");
            assert_eq!(foreign, nobody, "{method} {slug}{path}: like a slug nobody has");
        }
    }
    assert_eq!(p33_b_rows(&b).await?, before, "nothing of B changed");
    Ok(())
}

/// B's user and B's label named in A's own project: the same answer as an id nobody has, byte for
/// byte, and nothing written (decisions D22 and the ruling on D23).
#[laravel::test]
async fn leak_project_member_and_label_ids_of_another_workspace(app: Application) -> laravel::Result<()> {
    use app::modules::projects::models::{ProjectActivity, ProjectLabel, ProjectMember, ProjectTeam};
    let (a, b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "mine" }).await?;
    a.door()
        .await?
        .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    let b_label = create!(Label::factory() { team: &b.team, name: "b-label" }).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace, slug: "theirs" }).await?;
    create!(ProjectMember::factory() { project_id: b_project.id, user_id: b.user.id }).await?;
    let before = p33_b_rows(&b).await?;

    let post = |uri: &'static str, body: serde_json::Value| {
        let app = &app;
        let user = &a.user;
        async move {
            let response = app
                .post(uri)
                .acting_as(user)
                .header("accept", "application/json")
                .json(body)
                .await;
            (response.status().as_u16(), response.text())
        }
    };
    let foreign_user = post("/projects/mine/members", json!({ "user_id": b.user.id })).await;
    let nobody = post("/projects/mine/members", json!({ "user_id": 999_999 })).await;
    assert_eq!(foreign_user.0, 422);
    assert_eq!(foreign_user, nobody, "B's user answers like nobody, byte for byte");
    let foreign_label = post("/projects/mine/labels", json!({ "label_id": b_label.id })).await;
    let no_label = post("/projects/mine/labels", json!({ "label_id": 999_999 })).await;
    assert_eq!(foreign_label.0, 422);
    assert_eq!(
        foreign_label, no_label,
        "B's label answers like no label, byte for byte"
    );

    for uri in [
        format!("/projects/mine/members/{}", b.user.id),
        "/projects/mine/members/999999".to_owned(),
        format!("/projects/mine/labels/{}", b_label.id),
        "/projects/mine/labels/999999".to_owned(),
    ] {
        let response = app.delete(&uri).acting_as(&a.user).from("/projects/mine").await;
        assert_eq!(response.status().as_u16(), 302, "{uri}");
    }
    assert_eq!(
        ProjectMember::query()
            .filter(ProjectMember::project_id.eq(project.id))
            .count()
            .await?,
        0
    );
    assert_eq!(
        ProjectLabel::query()
            .filter(ProjectLabel::project_id.eq(project.id))
            .count()
            .await?,
        0
    );
    assert_eq!(
        ProjectActivity::query()
            .filter(ProjectActivity::project_id.eq(project.id))
            .count()
            .await?,
        0
    );
    assert_eq!(p33_b_rows(&b).await?, before, "nothing of B changed");
    Ok(())
}

/// An issue of B carrying the id of A's project (a corrupt row): trashing and restoring A's project
/// never touches it (PHP's restore revives it: decision D24), and a force delete that would have to
/// null its `project_id` is refused whole.
#[laravel::test]
async fn leak_project_cascades_never_reach_another_workspaces_issue(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "mine" }).await?;
    let mut corrupt = b.issues[0].clone();
    laravel::model::update!(corrupt { project_id: project.id }).await?;
    let before = p33_b_rows(&b).await?;

    let response = app.delete("/projects/mine").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(p33_b_rows(&b).await?, before, "the trash left B alone");

    // Trashed by B in the same second as A's project: A's restore must leave it in B's trash.
    let deleted_at = Project::query()
        .filter(Project::id.eq(project.id))
        .first()
        .await?
        .unwrap()
        .deleted_at;
    let mut corrupt = Issue::query().filter(Issue::id.eq(corrupt.id)).first().await?.unwrap();
    laravel::model::update!(corrupt { deleted_at: deleted_at }).await?;
    let before = p33_b_rows(&b).await?;
    let response = app.post("/projects/mine/restore").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(p33_b_rows(&b).await?, before, "the restore left B alone");

    let response = app.delete("/projects/mine").acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    let before = p33_b_rows(&b).await?;
    let response = app
        .delete("/projects/mine/force")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .await;
    assert!(response.status().is_client_error(), "{}", response.status());
    assert!(
        Project::query()
            .filter(Project::id.eq(project.id))
            .first()
            .await?
            .is_some()
    );
    assert_eq!(p33_b_rows(&b).await?, before, "the force delete left B alone");
    Ok(())
}
// ---- end Phase 3 task 3 ----

// ---- Phase 3 task 7: initiatives ----
mod initiative_leaks {
    use super::*;
    use app::modules::initiatives::models::{Initiative, InitiativeMember, InitiativeProject};
    use laravel::testing::TestResponse;
    use serde_json::Value;

    fn answer(response: &TestResponse) -> (u16, Value) {
        (
            response.status().as_u16(),
            serde_json::from_str(&response.text()).unwrap_or(Value::Null),
        )
    }

    fn props(response: &TestResponse) -> Value {
        serde_json::to_value(&response.assert_inertia().page().props).unwrap()
    }

    fn names(list: &Value) -> Vec<String> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Everything B's initiatives hold: the rows, their links and their members.
    async fn b_state(b: &support::WsFixture) -> laravel::Result<Value> {
        Ok(json!({
            "initiatives": Initiative::query().filter(Initiative::workspace_id.eq(b.workspace.id)).order_by(Initiative::id).get().await?,
            "links": InitiativeProject::query().count().await?,
            "members": InitiativeMember::query().count().await?,
            "projects": Project::query().filter(Project::workspace_id.eq(b.workspace.id)).order_by(Project::id).get().await?,
        }))
    }

    /// B's initiative slug answers like an unknown one on all six routes, with a valid body and an
    /// invalid one (the initiative is found, or not, before anything is validated); B's rows are
    /// untouched and A's own initiative is there.
    #[laravel::test]
    async fn leak_initiative_routes_take_b_slug_for_an_unknown_one(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let own = create!(Initiative::factory() { workspace_id: a.workspace.id, slug: "mine", name: "Mine" }).await?;
        let foreign =
            create!(Initiative::factory() { workspace_id: b.workspace.id, slug: "theirs", name: "Theirs" }).await?;
        let a_project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
        create!(InitiativeProject::factory() { initiative_id: foreign.id, project_id: b_project.id }).await?;
        create!(InitiativeMember::factory() { initiative_id: foreign.id, user_id: b.user.id }).await?;
        let before = b_state(&b).await?;

        let tries = |slug: &str| {
            vec![
                ("get", format!("/initiatives/{slug}"), json!(null)),
                ("patch", format!("/initiatives/{slug}"), json!({ "name": "Taken" })),
                ("patch", format!("/initiatives/{slug}"), json!({ "name": "" })),
                (
                    "post",
                    format!("/initiatives/{slug}/projects"),
                    json!({ "project_id": a_project.id }),
                ),
                (
                    "post",
                    format!("/initiatives/{slug}/projects"),
                    json!({ "project_id": b_project.id }),
                ),
                ("post", format!("/initiatives/{slug}/projects"), json!({})),
                (
                    "delete",
                    format!("/initiatives/{slug}/projects/{}", b_project.id),
                    json!(null),
                ),
                (
                    "delete",
                    format!("/initiatives/{slug}/projects/{}", a_project.id),
                    json!(null),
                ),
            ]
        };
        for (theirs, nothing) in tries("theirs").into_iter().zip(tries("no-such-initiative")) {
            let mut answers = Vec::new();
            for (verb, uri, body) in [theirs, nothing] {
                let request = match verb {
                    "get" => app.get(&uri),
                    "patch" => app.patch(&uri),
                    "post" => app.post(&uri),
                    _ => app.delete(&uri),
                };
                let request = request.acting_as(&a.user).header("accept", "application/json");
                let response = if body.is_null() {
                    request.await
                } else {
                    request.json(body).await
                };
                answers.push(answer(&response));
            }
            assert_eq!(answers[0].0, 404, "{answers:?}");
            assert_eq!(answers[0], answers[1], "B's slug answers like an unknown one");
        }
        assert_eq!(b_state(&b).await?, before, "B's rows are unchanged");
        assert!(Initiative::find(own.id).await?.is_some(), "A's own initiative is there");
        Ok(())
    }

    /// B's project id on A's initiative is "Project not found.", like an unknown id and like a trashed
    /// project of A, and nothing is linked.
    #[laravel::test]
    async fn leak_initiative_attach_of_b_project(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let own = create!(Initiative::factory() { workspace_id: a.workspace.id, slug: "mine" }).await?;
        let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
        let mut trashed = create!(Project::factory() { workspace: &a.workspace }).await?;
        laravel::model::update!(trashed {
            deleted_at: laravel::now()
        })
        .await?;
        let a_project = create!(Project::factory() { workspace: &a.workspace }).await?;

        let mut answers = Vec::new();
        for id in [b_project.id, 999_999, trashed.id] {
            let response = app
                .post("/initiatives/mine/projects")
                .acting_as(&a.user)
                .header("accept", "application/json")
                .json(json!({ "project_id": id }))
                .await;
            answers.push(answer(&response));
        }
        assert_eq!(answers[0].0, 404);
        assert_eq!(answers[0].1["message"], "Project not found.");
        assert_eq!(answers[0], answers[1], "B's project answers like an unknown one");
        assert_eq!(answers[0], answers[2], "and like a trashed one");
        assert_eq!(InitiativeProject::query().count().await?, 0, "nothing is linked");

        let response = app
            .post("/initiatives/mine/projects")
            .acting_as(&a.user)
            .json(json!({ "project_id": a_project.id }))
            .await;
        assert_eq!(response.status().as_u16(), 302);
        let links = InitiativeProject::query().get().await?;
        assert_eq!(
            links
                .iter()
                .map(|link| (link.initiative_id, link.project_id))
                .collect::<Vec<_>>(),
            vec![(own.id, a_project.id)]
        );
        Ok(())
    }

    /// B's user as the owner is refused like a user nobody knows, and like a user of no workspace of
    /// A's; B's initiative and unknown ids as the parent are stored as nothing, as PHP does. On both
    /// the create and the update route; nothing of B is touched.
    #[laravel::test]
    async fn leak_initiative_owner_and_parent_of_b(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let own = create!(Initiative::factory() { workspace_id: a.workspace.id, slug: "mine" }).await?;
        let foreign = create!(Initiative::factory() { workspace_id: b.workspace.id, slug: "theirs" }).await?;
        let stranger = create!(User::factory() {}).await?;
        let before = b_state(&b).await?;

        let write = |create: bool, body: Value| {
            let app = &app;
            let user = &a.user;
            async move {
                let request = if create {
                    app.post("/initiatives")
                } else {
                    app.patch("/initiatives/mine")
                };
                answer(
                    &request
                        .acting_as(user)
                        .header("accept", "application/json")
                        .json(body)
                        .await,
                )
            }
        };
        for create in [true, false] {
            let body = |owner: u64| {
                if create {
                    json!({ "name": "Owned", "owner_user_id": owner })
                } else {
                    json!({ "owner_user_id": owner })
                }
            };
            let foreign_owner = write(create, body(b.user.id)).await;
            assert_eq!(foreign_owner.0, 422, "create: {create}");
            assert_eq!(
                foreign_owner.1["errors"]["owner_user_id"][0],
                "The selected owner user id is invalid."
            );
            assert_eq!(
                foreign_owner,
                write(create, body(999_999)).await,
                "B's user answers like nobody"
            );
            assert_eq!(
                foreign_owner,
                write(create, body(stranger.id)).await,
                "and like a user of no workspace"
            );
        }
        assert_eq!(
            Initiative::query()
                .filter(Initiative::workspace_id.eq(a.workspace.id))
                .count()
                .await?,
            1
        );
        assert_eq!(Initiative::find_or_fail(own.id).await?.owner_user_id, None);

        let created = write(true, json!({ "name": "Child", "parent_initiative_id": foreign.id })).await;
        let unknown = write(true, json!({ "name": "Child", "parent_initiative_id": 999_999 })).await;
        assert_eq!((created.0, unknown.0), (302, 302));
        let patched = write(false, json!({ "parent_initiative_id": foreign.id })).await;
        assert_eq!(patched.0, 302);
        for row in Initiative::query()
            .filter(Initiative::workspace_id.eq(a.workspace.id))
            .get()
            .await?
        {
            assert_eq!(row.parent_initiative_id, None, "{} points at nothing", row.slug);
        }
        assert_eq!(
            Initiative::query()
                .filter(Initiative::workspace_id.eq(a.workspace.id))
                .count()
                .await?,
            3
        );
        assert_eq!(b_state(&b).await?, before, "B's rows are unchanged");
        Ok(())
    }

    /// Corrupt rows of A's initiative that point at B: B's project linked, B's user as owner and member,
    /// B's initiative as parent, B's initiative as a child. Counts and lists show only A's rows, and
    /// nothing of B is named anywhere in the pages.
    #[laravel::test]
    async fn leak_initiative_pages_with_corrupt_rows(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let a_project =
            create!(Project::factory() { workspace: &a.workspace, name: "Alpha project", slug: "alpha" }).await?;
        let _a_free = create!(Project::factory() { workspace: &a.workspace, name: "Free project" }).await?;
        let b_project = create!(Project::factory() {
            workspace: &b.workspace,
            name: "Secret project",
            slug: "secret",
            lead_user_id: b.user.id,
        })
        .await?;
        for (project, state, number) in [
            (&a_project, 4, 10),
            (&a_project, 2, 11),
            (&b_project, 4, 20),
            (&b_project, 4, 21),
        ] {
            let owner = if project.id == a_project.id { &a } else { &b };
            Issue::factory()
                .in_team(&owner.team, &owner.states[state], &owner.user)
                .create()
                .number(number)
                .project_id(project.id)
                .await?;
        }
        let secret_initiative = create!(Initiative::factory() {
            workspace_id: b.workspace.id,
            slug: "secret-initiative",
            name: "Secret initiative",
        })
        .await?;
        let own = create!(Initiative::factory() {
            workspace_id: a.workspace.id,
            slug: "mine",
            name: "Mine",
            owner_user_id: b.user.id,
            parent_initiative_id: secret_initiative.id,
        })
        .await?;
        create!(Initiative::factory() {
            workspace_id: b.workspace.id,
            slug: "their-child",
            name: "Their child",
            parent_initiative_id: own.id,
        })
        .await?;
        create!(InitiativeProject::factory() { initiative_id: own.id, project_id: a_project.id, sort_order: 1_u32 })
            .await?;
        create!(InitiativeProject::factory() { initiative_id: own.id, project_id: b_project.id, sort_order: 2_u32 })
            .await?;
        create!(InitiativeMember::factory() { initiative_id: own.id, user_id: b.user.id, role: "lead" }).await?;
        create!(InitiativeMember::factory() { initiative_id: own.id, user_id: a.user.id, role: "member" }).await?;

        let show = app.get("/initiatives/mine").acting_as(&a.user).await;
        show.assert_ok();
        let page = props(&show);
        assert_eq!(
            names(&page["projects"]),
            ["Alpha project"],
            "only A's project is listed"
        );
        assert_eq!(names(&page["available_projects"]), ["Free project"]);
        assert_eq!(page["progress"]["total_projects"], 1);
        assert_eq!(page["progress"]["total_issues"], 2, "B's issues are not counted");
        assert_eq!(page["progress"]["completed_issues"], 1);
        assert_eq!(page["initiative"]["parent"], Value::Null);
        assert_eq!(page["initiative"]["owner"], Value::Null);
        assert_eq!(page["initiative"]["children"], json!([]));
        assert_eq!(
            page["initiative"]["members"].as_array().unwrap().len(),
            1,
            "only A's member of the initiative"
        );
        assert_eq!(page["initiative"]["members"][0]["email"], json!(a.user.email));
        assert_eq!(page["members"].as_array().unwrap().len(), 1);
        let text = page.to_string();
        for secret in [
            "Secret project",
            "secret",
            "Secret initiative",
            "Their child",
            b.user.email.as_str(),
            b.user.name.as_str(),
        ] {
            assert!(!text.contains(secret), "the page of A's initiative names {secret}");
        }

        let index = app.get("/initiatives").acting_as(&a.user).await;
        index.assert_ok();
        let list = props(&index);
        assert_eq!(names(&list["initiatives"]), ["Mine"], "B's initiatives are not listed");
        let row = &list["initiatives"][0];
        assert_eq!(row["projects_count"], 1);
        assert_eq!(row["total_issues"], 2);
        assert_eq!(row["completed_issues"], 1);
        assert_eq!(row["completion_percent"], 50);
        assert_eq!(row["owner"], Value::Null, "B's user is not shown as the owner");
        assert_eq!(list["members"].as_array().unwrap().len(), 1);
        let text = list.to_string();
        for secret in ["Secret", "Their child", b.user.email.as_str(), b.user.name.as_str()] {
            assert!(!text.contains(secret), "the list names {secret}");
        }
        Ok(())
    }

    /// Review 3.7 M6: a linked project that is trashed while its issues stay live (a row the trash
    /// route never leaves, but a copied database can hold) counts nowhere: neither the project nor
    /// its issues reach the totals of the list or of the page. A regression that counted the links'
    /// issues instead of the live projects' would show 4 issues here.
    #[laravel::test]
    async fn initiative_counts_skip_a_trashed_project_with_live_issues(app: Application) -> laravel::Result<()> {
        let (a, _b) = two_workspaces(&app).await?;
        let live = create!(Project::factory() { workspace: &a.workspace, name: "Live project" }).await?;
        let mut gone = create!(Project::factory() { workspace: &a.workspace, name: "Gone project" }).await?;
        for (project, state, number) in [(&live, 4, 30), (&live, 2, 31), (&gone, 4, 32), (&gone, 4, 33)] {
            Issue::factory()
                .in_team(&a.team, &a.states[state], &a.user)
                .create()
                .number(number)
                .project_id(project.id)
                .await?;
        }
        laravel::model::update!(gone {
            deleted_at: Some(laravel::now())
        })
        .await?;
        let own =
            create!(Initiative::factory() { workspace_id: a.workspace.id, slug: "counted", name: "Counted" }).await?;
        for (project, order) in [(&live, 1_u32), (&gone, 2)] {
            create!(InitiativeProject::factory() { initiative_id: own.id, project_id: project.id, sort_order: order })
                .await?;
        }

        let show = app.get("/initiatives/counted").acting_as(&a.user).await;
        show.assert_ok();
        let page = props(&show);
        assert_eq!(names(&page["projects"]), ["Live project"]);
        assert_eq!(page["progress"]["total_projects"], 1);
        assert_eq!(
            page["progress"]["total_issues"], 2,
            "the trashed project's issues are not counted"
        );
        assert_eq!(page["progress"]["completed_issues"], 1);

        let index = app.get("/initiatives").acting_as(&a.user).await;
        index.assert_ok();
        let list = props(&index);
        let row = &list["initiatives"][0];
        assert_eq!(row["projects_count"], 1);
        assert_eq!(row["total_issues"], 2);
        assert_eq!(row["completed_issues"], 1);
        assert_eq!(row["completion_percent"], 50);
        Ok(())
    }

    /// Detach: B's project id on A's initiative leaves B's own link alone, and B's slug is not found.
    #[laravel::test]
    async fn leak_initiative_detach_leaves_b_links_alone(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let own = create!(Initiative::factory() { workspace_id: a.workspace.id, slug: "mine" }).await?;
        let foreign = create!(Initiative::factory() { workspace_id: b.workspace.id, slug: "theirs" }).await?;
        let a_project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
        create!(InitiativeProject::factory() { initiative_id: own.id, project_id: a_project.id }).await?;
        create!(InitiativeProject::factory() { initiative_id: foreign.id, project_id: b_project.id }).await?;

        let theirs = app
            .delete(format!("/initiatives/mine/projects/{}", b_project.id))
            .acting_as(&a.user)
            .await;
        assert_eq!(theirs.status().as_u16(), 302);
        let gone = app
            .delete(format!("/initiatives/theirs/projects/{}", b_project.id))
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        let nothing = app
            .delete(format!("/initiatives/nothing/projects/{}", b_project.id))
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        assert_eq!(answer(&gone), answer(&nothing));
        assert_eq!(gone.status().as_u16(), 404);
        let links: Vec<(u64, u64)> = InitiativeProject::query()
            .order_by(InitiativeProject::id)
            .get()
            .await?
            .into_iter()
            .map(|link| (link.initiative_id, link.project_id))
            .collect();
        assert_eq!(links, vec![(own.id, a_project.id), (foreign.id, b_project.id)]);
        Ok(())
    }
}
// ---- end Phase 3 task 7 ----

// ---- Phase 3 task 5: project and cycle resources ----
mod resources_leaks {
    use app::models::User;
    use app::modules::cycles::models::{Cycle, CycleResource};
    use app::modules::media::files::path_of;
    use app::modules::media::models::Media;
    use app::modules::projects::models::{Project, ProjectActivity, ProjectResource};
    use laravel::http::client::Attachment;
    use laravel::model::create;
    use laravel::storage::FakeDisk;
    use laravel::testing::TestResponse;
    use laravel::testing::prelude::*;
    use serde_json::{Value, json};

    use crate::support::{WsFixture, two_workspaces};

    /// Everything these routes can write, and the files on the disk.
    async fn state(disk: &FakeDisk) -> laravel::Result<Value> {
        use laravel::stream::TryStreamExt;
        let mut files: Vec<String> = disk.all_files("").try_collect().await?;
        files.sort();
        Ok(json!({
            "project_resources": ProjectResource::query().order_by(ProjectResource::id).get().await?,
            "cycle_resources": CycleResource::query().order_by(CycleResource::id).get().await?,
            "media": Media::query().order_by(Media::id).get().await?,
            "activities": ProjectActivity::query().count().await?,
            "files": files,
        }))
    }

    fn answer(response: &TestResponse) -> (u16, Value) {
        (response.status().as_u16(), response.json())
    }

    async fn link(app: &Application, user: &User, uri: &str) -> TestResponse {
        link_with(app, user, uri, json!({})).await
    }

    async fn link_with(app: &Application, user: &User, uri: &str, extra: Value) -> TestResponse {
        let mut body = json!({ "type": "link", "name": "x", "url": "https://example.test/x" });
        for (key, value) in extra.as_object().unwrap() {
            body[key] = value.clone();
        }
        app.post(uri)
            .acting_as(user)
            .header("accept", "application/json")
            .json(body)
            .await
    }

    async fn file(app: &Application, user: &User, uri: &str) -> TestResponse {
        app.post(uri)
            .acting_as(user)
            .attach("file", Attachment::from_data("x", "x.txt"))
            .form([("type", "file")])
            .header("accept", "application/json")
            .await
    }

    async fn delete(app: &Application, user: &User, uri: &str) -> TestResponse {
        app.delete(uri)
            .acting_as(user)
            .header("accept", "application/json")
            .await
    }

    async fn a_door_sees_no_media_of(a: &WsFixture, media: &Media) -> laravel::Result<()> {
        let seen = a
            .door()
            .await?
            .query::<Media>()
            .filter(Media::id.eq(media.id))
            .first()
            .await?;
        assert!(seen.is_none(), "B's media row is invisible from A's door");
        Ok(())
    }

    /// B's project holds a link and a file; a user of A names B's slug, B's resource ids (through B's
    /// slug and through A's own project) and ids that exist nowhere: B's slug answers like an unknown
    /// one, B's ids like ids that do not exist, and no row or file of B changes.
    #[laravel::test]
    async fn leak_project_resources_with_slugs_and_ids_of_another_workspace(app: Application) -> laravel::Result<()> {
        let disk = laravel::storage::fake("local")?;
        let (a, b) = two_workspaces(&app).await?;
        let own = create!(Project::factory() { workspace: &a.workspace, slug: "mine" }).await?;
        create!(Project::factory() { workspace: &b.workspace, slug: "theirs" }).await?;
        assert_eq!(
            link(&app, &b.user, "/projects/theirs/resources")
                .await
                .status()
                .as_u16(),
            302
        );
        assert_eq!(
            file(&app, &b.user, "/projects/theirs/resources")
                .await
                .status()
                .as_u16(),
            302
        );
        let foreign = ProjectResource::query().order_by(ProjectResource::id).get().await?;
        let foreign_media = Media::query().first().await?.expect("B's file has a media row");
        assert_eq!(foreign.len(), 2);
        assert_eq!(
            link(&app, &a.user, "/projects/mine/resources").await.status().as_u16(),
            302
        );
        assert_eq!(
            file(&app, &a.user, "/projects/mine/resources").await.status().as_u16(),
            302
        );
        let before = state(&disk).await?;

        let theirs = (
            link(&app, &a.user, "/projects/theirs/resources").await,
            file(&app, &a.user, "/projects/theirs/resources").await,
        );
        let nobody = (
            link(&app, &a.user, "/projects/nobody/resources").await,
            file(&app, &a.user, "/projects/nobody/resources").await,
        );
        assert_eq!(answer(&theirs.0), answer(&nobody.0), "B's slug is a slug nobody has");
        assert_eq!(answer(&theirs.1), answer(&nobody.1));
        assert_eq!(theirs.0.status().as_u16(), 404);

        let unknown = answer(&delete(&app, &a.user, "/projects/mine/resources/999999").await);
        assert_eq!(unknown.0, 404);
        for resource in &foreign {
            let through_a = format!("/projects/mine/resources/{}", resource.id);
            assert_eq!(
                answer(&delete(&app, &a.user, &through_a).await),
                unknown,
                "B's resource id through A's project: {through_a}"
            );
            // Through B's slug it is a slug nobody has: the same answer, body and all.
            let through_b = format!("/projects/theirs/resources/{}", resource.id);
            let nobody = format!("/projects/nobody/resources/{}", resource.id);
            assert_eq!(
                answer(&delete(&app, &a.user, &through_b).await),
                answer(&delete(&app, &a.user, &nobody).await),
                "{through_b}"
            );
        }

        assert_eq!(
            state(&disk).await?,
            before,
            "nothing changed, no file stored or removed"
        );
        disk.assert_exists(&path_of(&foreign_media)).await;
        a_door_sees_no_media_of(&a, &foreign_media).await?;
        // A's own rows are there: its resources are not B's.
        assert_eq!(
            ProjectResource::query()
                .filter(ProjectResource::project_id.eq(own.id))
                .count()
                .await?,
            2
        );
        Ok(())
    }

    /// The same for cycles: B's team key in the query and in the body, B's cycle numbers and B's
    /// resource ids.
    #[laravel::test]
    async fn leak_cycle_resources_with_team_keys_numbers_and_ids_of_another_workspace(
        app: Application,
    ) -> laravel::Result<()> {
        let disk = laravel::storage::fake("local")?;
        let (a, b) = two_workspaces(&app).await?;
        let own = create!(Cycle::factory() { team: &a.team, number: 1_u32 }).await?;
        create!(Cycle::factory() { team: &b.team, number: 1_u32 }).await?;
        create!(Cycle::factory() { team: &b.team, number: 7_u32 }).await?;
        for number in [1, 7] {
            let uri = format!("/cycles/{number}/resources?team={}", b.team.key);
            assert_eq!(link(&app, &b.user, &uri).await.status().as_u16(), 302);
            assert_eq!(file(&app, &b.user, &uri).await.status().as_u16(), 302);
        }
        let foreign = CycleResource::query().order_by(CycleResource::id).get().await?;
        let foreign_media = Media::query().first().await?.expect("B's file has a media row");
        assert_eq!(foreign.len(), 4);
        let a_uri = format!("/cycles/1/resources?team={}", a.team.key);
        assert_eq!(link(&app, &a.user, &a_uri).await.status().as_u16(), 302);
        assert_eq!(file(&app, &a.user, &a_uri).await.status().as_u16(), 302);
        let before = state(&disk).await?;

        // B's key, in the query and in the body, answers like a key nobody has.
        let b_key = b.team.key.clone();
        let in_query = |key: &str| format!("/cycles/1/resources?team={key}");
        let by_query = (
            answer(&link(&app, &a.user, &in_query(&b_key)).await),
            answer(&link(&app, &a.user, &in_query("ZZZ")).await),
        );
        assert_eq!(by_query.0, by_query.1, "B's team key is a key nobody has");
        assert_eq!(by_query.0.0, 404);
        let by_body = (
            answer(&link_with(&app, &a.user, "/cycles/1/resources", json!({ "team": b_key })).await),
            answer(&link_with(&app, &a.user, "/cycles/1/resources", json!({ "team": "ZZZ" })).await),
        );
        assert_eq!(by_body.0, by_body.1);
        assert_eq!(by_body.0, by_query.0);

        // B's cycle number 7 through A's team is a cycle that does not exist, with or without a team.
        let seven = answer(&link(&app, &a.user, &format!("/cycles/7/resources?team={}", a.team.key)).await);
        let ninety_nine = answer(&link(&app, &a.user, &format!("/cycles/99/resources?team={}", a.team.key)).await);
        assert_eq!(seven, ninety_nine);
        assert_eq!(seven.0, 404);
        assert_eq!(answer(&link(&app, &a.user, "/cycles/7/resources").await), seven);

        // B's resource ids through A's cycle, with and without the team, and through B's key.
        let unknown = answer(
            &delete(
                &app,
                &a.user,
                &format!("/cycles/1/resources/999999?team={}", a.team.key),
            )
            .await,
        );
        assert_eq!(unknown.0, 404);
        for resource in &foreign {
            for uri in [
                format!("/cycles/1/resources/{}?team={}", resource.id, a.team.key),
                format!("/cycles/1/resources/{}", resource.id),
            ] {
                assert_eq!(answer(&delete(&app, &a.user, &uri).await), unknown, "{uri}");
            }
            // Through B's key it is a key nobody has: the same answer, body and all.
            let through_b = format!("/cycles/1/resources/{}?team={b_key}", resource.id);
            let nobody = format!("/cycles/1/resources/{}?team=ZZZ", resource.id);
            assert_eq!(
                answer(&delete(&app, &a.user, &through_b).await),
                answer(&delete(&app, &a.user, &nobody).await),
                "{through_b}"
            );
        }

        assert_eq!(
            state(&disk).await?,
            before,
            "nothing changed, no file stored or removed"
        );
        disk.assert_exists(&path_of(&foreign_media)).await;
        a_door_sees_no_media_of(&a, &foreign_media).await?;
        assert_eq!(
            CycleResource::query()
                .filter(CycleResource::cycle_id.eq(own.id))
                .count()
                .await?,
            2
        );
        Ok(())
    }
}
// ---- end Phase 3 task 5 ----
// ---- Phase 3 task 9 ----
// The project tools (`projects-list`, `projects-get`, `projects-create`, `projects-update`,
// `projects-add-milestone`) on the PHP dump's dataset. B's values answer like values that name
// nothing, B's names and numbers never appear in an answer to A (also through corrupt rows that
// point from A's project at B's), and B's rows are the same afterwards.
mod phase_3_task_9 {
    use super::*;
    use app::modules::initiatives::models::{Initiative, InitiativeProject};
    use app::modules::projects::models::{ProjectActivity, ProjectMember, ProjectTeam};
    use support::mcp::{call_tool, error_text, payload, text};
    use support::php_dataset::{PhpDataset, php_dataset};

    /// The dataset, with each project linked to its team (the dump's copy leaves it out), and B's
    /// rows planted on A's project: a team link, a member, an initiative, an issue and the lead (a
    /// corrupt database; the door must hide all of it from A).
    async fn world(app: &Application) -> laravel::Result<PhpDataset> {
        let data = php_dataset(app).await?;
        let (ws_a, ws_b) = (data.a.door().await?, data.b.door().await?);
        ws_a.pivot(ProjectTeam::project_id, data.a.project.id, ProjectTeam::team_id)
            .attach(&[data.a.team.id])
            .await?;
        ws_b.pivot(ProjectTeam::project_id, data.b.project.id, ProjectTeam::team_id)
            .attach(&[data.b.team.id])
            .await?;
        let (project_id, team_id) = (data.a.project.id, data.b.team.id);
        laravel::db::query!("INSERT INTO project_teams (project_id, team_id) VALUES ({project_id}, {team_id})")
            .update()
            .await?;
        create!(ProjectMember::factory() { project_id: data.a.project.id, user_id: data.b.user.id, role: "lead" })
            .await?;
        let initiative = Initiative::factory()
            .create()
            .workspace_id(data.b.workspace.id)
            .name("Beta initiative")
            .slug("beta-initiative")
            .await?;
        create!(InitiativeProject::factory() { initiative_id: initiative.id, project_id: data.a.project.id }).await?;
        Issue::factory()
            .in_team(&data.b.team, data.b.state("Todo"), &data.b.user)
            .create()
            .number(40_u64)
            .title("Beta stray issue")
            .project_id(data.a.project.id)
            .project_milestone_id(data.a.milestone.id)
            .await?;
        // An issue of A whose workflow state is B's (a corrupt row): its state is B's to name.
        Issue::factory()
            .in_team(&data.a.team, data.a.state("Todo"), &data.a.user)
            .create()
            .number(41_u64)
            .workflow_state_id(data.b.state("Done").id)
            .title("Alpha issue in a state of B")
            .project_id(data.a.project.id)
            .await?;
        let mut platform = data.a.project.clone();
        laravel::model::update!(platform {
            lead_user_id: data.b.user.id
        })
        .await?;
        Ok(data)
    }

    /// What these tools can change in B: its projects (trashed too), milestones, team links,
    /// activity and plans.
    async fn b_projects(data: &PhpDataset) -> laravel::Result<String> {
        let ws_b = data.b.door().await?;
        let projects = ws_b.query_with_trashed::<Project>().order_by(Project::id).get().await?;
        let rows: Vec<_> = projects
            .iter()
            .map(|project| {
                (
                    project.id,
                    project.name.clone(),
                    project.state.clone(),
                    project.description.clone(),
                    project.lead_user_id,
                    project.completed_at,
                    project.deleted_at,
                )
            })
            .collect();
        Ok(format!(
            "{rows:?} milestones={} teams={} activities={} plans={}",
            ws_b.query_with_trashed::<ProjectMilestone>().count().await?,
            ws_b.query::<ProjectTeam>().count().await?,
            ws_b.query::<ProjectActivity>().count().await?,
            ws_b.query::<Plan>().count().await?,
        ))
    }

    async fn like_nothing(
        app: &Application,
        data: &PhpDataset,
        tool: &str,
        pairs: Vec<(serde_json::Value, serde_json::Value)>,
        spellings: &[(&str, &str)],
    ) -> laravel::Result<()> {
        // B's three issues and the stray one planted on A's project.
        assert_eq!(
            data.b.door().await?.query::<Issue>().get().await?.len(),
            4,
            "B's issues exist"
        );
        let before = b_projects(data).await?;
        assert_like_nothing(app, data, tool, pairs, spellings).await;
        assert_eq!(b_projects(data).await?, before, "{tool} changed a row of B");
        Ok(())
    }

    #[laravel::test]
    async fn leak_mcp_projects_list(app: Application) -> laravel::Result<()> {
        let data = world(&app).await?;
        let own = call_tool(&app, &data.a.user, "projects-list", json!({})).await;
        let listed = payload(&own);
        assert_eq!(listed["count"], 1);
        assert_eq!(listed["projects"][0]["slug"], "platform");
        // B's issue, team link and lead on A's project show nothing of B, and count for nothing.
        assert_eq!(listed["projects"][0]["teams"], json!(["ENG"]));
        // ENG-1 and the issue with B's state: B's stray issue counts for nothing, and B's "Done" is no
        // completed state of A's.
        assert_eq!(listed["projects"][0]["total_issues"], 2);
        assert_eq!(listed["projects"][0]["completed_issues"], 0);
        assert_eq!(listed["projects"][0]["progress_percent"], 0);
        assert_eq!(listed["projects"][0]["lead"], serde_json::Value::Null);
        assert_nothing_of_b(&data, text(&own));

        like_nothing(
            &app,
            &data,
            "projects-list",
            vec![
                (json!({ "team": "OPS" }), json!({ "team": "ZZZ" })),
                (json!({ "team": "ops" }), json!({ "team": "zzz" })),
                (
                    json!({ "lead": data.b.user.email }),
                    json!({ "lead": "nobody@example.test" }),
                ),
                (
                    json!({ "lead": data.b.user.id.to_string() }),
                    json!({ "lead": "999999" }),
                ),
                (
                    json!({ "workspace_slug": "beta-works" }),
                    json!({ "workspace_slug": "nowhere" }),
                ),
            ],
            &[
                ("OPS", "ZZZ"),
                ("ops", "zzz"),
                (&data.b.user.email, "nobody@example.test"),
                (&data.b.user.id.to_string(), "999999"),
                ("beta-works", "nowhere"),
            ],
        )
        .await
    }

    #[laravel::test]
    async fn leak_mcp_projects_get(app: Application) -> laravel::Result<()> {
        let data = world(&app).await?;
        let own = call_tool(&app, &data.a.user, "projects-get", json!({ "slug": "platform" })).await;
        let got = payload(&own);
        assert_eq!(got["name"], "Platform");
        assert_eq!(got["milestones"][0]["name"], "Alpha");
        assert_eq!(
            (got["total_issues"].clone(), got["teams"].clone()),
            (json!(2), json!(["ENG"]))
        );
        assert_eq!(
            (got["completed_issues"].clone(), got["progress_percent"].clone()),
            (json!(0), json!(0))
        );
        // The milestone has ENG-1 only: B's issue on its id is not counted.
        assert_eq!(got["milestones"].as_array().unwrap().len(), 1);
        assert_eq!(
            (
                got["milestones"][0]["total_issues"].clone(),
                got["milestones"][0]["completed_issues"].clone(),
                got["milestones"][0]["progress_percent"].clone()
            ),
            (json!(1), json!(0), json!(0))
        );
        // The state of B is unknown to A: its issue is "Unknown" (first: position 0), never "Done".
        assert_eq!(
            got["issue_breakdown"],
            json!([
                { "state": "Unknown", "type": serde_json::Value::Null, "count": 1 },
                { "state": "In Progress", "type": "started", "count": 1 },
            ])
        );
        assert_eq!(got["members"], json!([]), "B's user is no member of A");
        assert_eq!(got["initiative"], serde_json::Value::Null, "B's initiative is not A's");
        assert_eq!(got["lead"], serde_json::Value::Null);
        assert_nothing_of_b(&data, text(&own));
        assert!(!text(&own).contains("Beta"), "{}", text(&own));

        like_nothing(
            &app,
            &data,
            "projects-get",
            vec![
                (json!({ "slug": "rollout" }), json!({ "slug": "nowhere" })),
                (
                    json!({ "slug": "rollout", "workspace_slug": "beta-works" }),
                    json!({ "slug": "nowhere", "workspace_slug": "nowhere" }),
                ),
            ],
            &[("rollout", "nowhere"), ("beta-works", "nowhere")],
        )
        .await?;
        // A's own project, trashed, answers like a slug nothing has.
        data.a.door().await?.trash(&data.a.project).await?;
        let trashed = call_tool(&app, &data.a.user, "projects-get", json!({ "slug": "platform" })).await;
        assert_eq!(error_text(&trashed), "Project 'platform' not found.");
        Ok(())
    }

    #[laravel::test]
    async fn leak_mcp_projects_create(app: Application) -> laravel::Result<()> {
        let data = world(&app).await?;
        let own = call_tool(
            &app,
            &data.a.user,
            "projects-create",
            json!({ "name": "Mine", "team_keys": ["ENG", "OPS"], "skip_scrum": true, "skip_plan": true }),
        )
        .await;
        let made = payload(&own);
        assert_nothing_of_b(&data, text(&own));
        let slug = made["slug"].as_str().unwrap();
        let ws_a = data.a.door().await?;
        let mine = ws_a
            .query::<Project>()
            .filter(Project::slug.eq(slug))
            .first()
            .await?
            .unwrap();
        let linked = ws_a
            .query::<ProjectTeam>()
            .filter(ProjectTeam::project_id.eq(mine.id))
            .pluck(ProjectTeam::team_id)
            .await?;
        assert_eq!(linked, vec![data.a.team.id], "B's team key is dropped, A's kept");

        let quiet = json!({ "skip_scrum": true, "skip_plan": true });
        let with = |extra: serde_json::Value| {
            let mut arguments = quiet.clone();
            for (key, value) in extra.as_object().unwrap() {
                arguments[key] = value.clone();
            }
            arguments
        };
        like_nothing(
            &app,
            &data,
            "projects-create",
            vec![
                (
                    with(json!({ "name": "X", "team_keys": ["OPS"] })),
                    with(json!({ "name": "X", "team_keys": ["ZZZ"] })),
                ),
                (
                    with(json!({ "name": "X", "team_keys": ["ENG"], "lead": data.b.user.email })),
                    with(json!({ "name": "X", "team_keys": ["ENG"], "lead": "nobody@example.test" })),
                ),
                (
                    with(json!({ "name": "X", "team_keys": ["ENG"], "lead": data.b.user.id.to_string() })),
                    with(json!({ "name": "X", "team_keys": ["ENG"], "lead": "999999" })),
                ),
                (
                    with(json!({ "name": "X", "team_keys": ["OPS"], "workspace_slug": "beta-works" })),
                    with(json!({ "name": "X", "team_keys": ["OPS"], "workspace_slug": "nowhere" })),
                ),
            ],
            &[
                ("OPS", "ZZZ"),
                (&data.b.user.email, "nobody@example.test"),
                (&data.b.user.id.to_string(), "999999"),
                ("beta-works", "nowhere"),
            ],
        )
        .await
    }

    #[laravel::test]
    async fn leak_mcp_projects_update(app: Application) -> laravel::Result<()> {
        let data = world(&app).await?;
        let own = call_tool(
            &app,
            &data.a.user,
            "projects-update",
            json!({ "slug": "platform", "name": "Platform renamed", "lead": "me", "plan_content": "plan" }),
        )
        .await;
        assert_eq!(payload(&own)["updated_fields"], json!(["name", "lead_user_id"]));
        assert_nothing_of_b(&data, text(&own));

        like_nothing(
            &app,
            &data,
            "projects-update",
            vec![
                (
                    json!({ "slug": "rollout", "name": "Hijacked", "skip_plan": true }),
                    json!({ "slug": "nowhere", "name": "Hijacked", "skip_plan": true }),
                ),
                (
                    json!({ "slug": "rollout", "name": "Hijacked", "plan_content": "p" }),
                    json!({ "slug": "nowhere", "name": "Hijacked", "plan_content": "p" }),
                ),
                (
                    json!({ "slug": "platform", "lead": data.b.user.email, "skip_plan": true }),
                    json!({ "slug": "platform", "lead": "nobody@example.test", "skip_plan": true }),
                ),
                (
                    json!({ "slug": "rollout", "name": "H", "workspace_slug": "beta-works", "skip_plan": true }),
                    json!({ "slug": "nowhere", "name": "H", "workspace_slug": "nowhere", "skip_plan": true }),
                ),
            ],
            &[
                ("rollout", "nowhere"),
                (&data.b.user.email, "nobody@example.test"),
                ("beta-works", "nowhere"),
            ],
        )
        .await
    }

    #[laravel::test]
    async fn leak_mcp_projects_add_milestone(app: Application) -> laravel::Result<()> {
        let data = world(&app).await?;
        let own = call_tool(
            &app,
            &data.a.user,
            "projects-add-milestone",
            json!({ "project_slug": "platform", "name": "Beta" }),
        )
        .await;
        assert_eq!(payload(&own)["project_slug"], "platform");
        assert_nothing_of_b(&data, text(&own));

        like_nothing(
            &app,
            &data,
            "projects-add-milestone",
            vec![
                (
                    json!({ "project_slug": "rollout", "name": "Hijacked" }),
                    json!({ "project_slug": "nowhere", "name": "Hijacked" }),
                ),
                (
                    json!({ "project_slug": "rollout", "name": "H", "workspace_slug": "beta-works" }),
                    json!({ "project_slug": "nowhere", "name": "H", "workspace_slug": "nowhere" }),
                ),
            ],
            &[("rollout", "nowhere"), ("beta-works", "nowhere")],
        )
        .await
    }

    /// `milestone_counts_including_archived` reads the issues through the door: B's issues, archived
    /// or not, on the id of A's milestone are not A's.
    #[laravel::test]
    async fn leak_milestone_counts_including_archived(app: Application) -> laravel::Result<()> {
        let data = world(&app).await?;
        Issue::factory()
            .in_team(&data.b.team, data.b.state("Done"), &data.b.user)
            .create()
            .number(42_u64)
            .title("Beta archived stray")
            .project_id(data.a.project.id)
            .project_milestone_id(data.a.milestone.id)
            .archived_at(laravel::now())
            .await?;
        let ws_a = data.a.door().await?;
        let counts =
            app::modules::projects::counts::milestone_counts_including_archived(&ws_a, &[data.a.milestone.id]).await?;
        assert_eq!(counts.get(&data.a.milestone.id), Some(&(1, 0)), "only ENG-1");
        // And an archived issue of A's own counts, which the milestone page's count leaves out.
        Issue::factory()
            .in_team(&data.a.team, data.a.state("Done"), &data.a.user)
            .create()
            .number(43_u64)
            .title("Alpha archived done")
            .project_id(data.a.project.id)
            .project_milestone_id(data.a.milestone.id)
            .archived_at(laravel::now())
            .await?;
        let counts =
            app::modules::projects::counts::milestone_counts_including_archived(&ws_a, &[data.a.milestone.id]).await?;
        assert_eq!(counts.get(&data.a.milestone.id), Some(&(2, 1)));
        let page = app::modules::projects::counts::milestone_counts(&ws_a, &[data.a.milestone.id]).await?;
        assert_eq!(page.get(&data.a.milestone.id), Some(&(1, 0)));
        Ok(())
    }

    /// A caller in two workspaces that both have a project with the same slug: each `workspace_slug`
    /// reaches its own project only, for the reads and the writes.
    #[laravel::test]
    async fn leak_a_caller_in_two_workspaces_with_the_same_project_slug(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        support::join(&b.workspace, &a.user, "member").await?;
        let mine = create!(Project::factory() { workspace: &a.workspace, name: "Shared in A", slug: "shared" }).await?;
        let theirs =
            create!(Project::factory() { workspace: &b.workspace, name: "Shared in B", slug: "shared" }).await?;
        let (slug_a, slug_b) = (a.workspace.slug.clone(), b.workspace.slug.clone());

        for (workspace, name) in [(&slug_a, "Shared in A"), (&slug_b, "Shared in B")] {
            let got = payload(
                &call_tool(
                    &app,
                    &a.user,
                    "projects-get",
                    json!({ "slug": "shared", "workspace_slug": workspace }),
                )
                .await,
            );
            assert_eq!(got["name"], name);
            let listed =
                payload(&call_tool(&app, &a.user, "projects-list", json!({ "workspace_slug": workspace })).await);
            assert_eq!(listed["count"], 1);
            assert_eq!(listed["projects"][0]["name"], name);
        }

        let updated = call_tool(
            &app,
            &a.user,
            "projects-update",
            json!({ "slug": "shared", "name": "Renamed in B", "workspace_slug": slug_b, "skip_plan": true }),
        )
        .await;
        assert_eq!(updated["isError"], false, "{updated}");
        let added = call_tool(
            &app,
            &a.user,
            "projects-add-milestone",
            json!({ "project_slug": "shared", "name": "Only in A", "workspace_slug": slug_a }),
        )
        .await;
        assert_eq!(added["isError"], false, "{added}");

        let (ws_a, ws_b) = (a.door().await?, b.door().await?);
        assert_eq!(ws_a.query::<Project>().pluck(Project::name).await?, vec!["Shared in A"]);
        assert_eq!(
            ws_b.query::<Project>().pluck(Project::name).await?,
            vec!["Renamed in B"]
        );
        let milestones = |project: &Project| {
            ProjectMilestone::query()
                .filter(ProjectMilestone::project_id.eq(project.id))
                .count()
        };
        assert_eq!((milestones(&mine).await?, milestones(&theirs).await?), (1, 0));
        Ok(())
    }
}
// ---- end Phase 3 task 9 ----

// ---- Phase 3 task 8: views and favourites ----
// The leak tests live in `tests/views.rs`, module `leaks` (one binary with the replay):
// `the_view_routes_answer_alike_for_b_another_members_and_missing_views`,
// `the_favourites_toggle_answers_alike_for_views_the_caller_cannot_see`,
// `the_favourite_routes_answer_alike_for_other_peoples_and_missing_favourites`,
// `a_team_key_of_b_names_no_team_in_a`, `the_views_page_shows_nothing_of_b_or_other_members`,
// `a_view_with_a_team_of_b_shows_no_team`.
// ---- end Phase 3 task 8 ----

// ---- Phase 3 task 10 ----
// The planning tools (`cycles-list`, `cycles-get`, `cycles-create`, `initiatives-list`,
// `initiatives-create`, `views-list`, `board-overview`): B's keys, numbers, people and rows answer
// like values that name nothing, nothing of B shows in an answer to A (also through corrupt rows
// that point from A's rows at B's), and B's rows are the same afterwards.
mod phase_3_task_10 {
    use super::*;
    use app::modules::cycles::models::Cycle;
    use app::modules::initiatives::models::{Initiative, InitiativeProject};
    use app::modules::projects::models::ProjectTeam;
    use app::modules::views::models::IssueView;
    use laravel::time::ToSpan;
    use serde_json::Value;
    use support::mcp::{call_tool, error_text, payload, text};

    fn now() -> laravel::time::ZonedDateTime {
        laravel::now()
    }

    #[laravel::test]
    async fn leak_mcp_cycles_list(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        create!(Cycle::factory() { team: &b.team, number: 1_u32, name: "Beta secret sprint", starts_at: now(), ends_at: now() + 3.days() })
            .await?;

        let foreign = call_tool(&app, &a.user, "cycles-list", json!({ "team_key": "BBB" })).await;
        let nothing = call_tool(&app, &a.user, "cycles-list", json!({ "team_key": "ZZZ" })).await;
        assert_eq!(error_text(&foreign).replace("BBB", "ZZZ"), error_text(&nothing));
        let own = call_tool(&app, &a.user, "cycles-list", json!({ "team_key": "AAA" })).await;
        assert!(!text(&own).contains("Beta secret sprint"));
        assert_eq!(payload(&own)["count"], 0);
        Ok(())
    }

    #[laravel::test]
    async fn leak_mcp_cycles_get(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let theirs = create!(Cycle::factory() { team: &b.team, number: 1_u32, name: "Beta secret sprint", starts_at: now(), ends_at: now() + 3.days() })
            .await?;
        let mine = create!(Cycle::factory() { team: &a.team, number: 2_u32, name: "Mine", starts_at: now() - 1.days(), ends_at: now() + 3.days() })
            .await?;

        // B's team, and B's number under A's team, answer like ones that name nothing.
        let foreign = call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "BBB", "number": 1 })).await;
        let nothing = call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "ZZZ", "number": 1 })).await;
        assert_eq!(error_text(&foreign).replace("BBB", "ZZZ"), error_text(&nothing));
        let foreign = call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 1 })).await;
        let nothing = call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 99 })).await;
        assert_eq!(error_text(&foreign).replace(" 1 ", " 99 "), error_text(&nothing));

        // Corrupt rows in A's cycle: an issue of B (team, state and assignee all B's), an issue of A
        // assigned to B's user and one in a state of B's.
        let secret = create!(WorkflowState::factory() { team: &b.team, name: "Beta secret state", kind: "completed", position: 9_u16 })
            .await?;
        Issue::factory()
            .in_team(&b.team, &b.states[4], &b.user)
            .create()
            .number(40_u64)
            .title("Beta stray issue")
            .cycle_id(mine.id)
            .assignee_user_id(b.user.id)
            .await?;
        Issue::factory()
            .in_team(&a.team, &a.states[2], &a.user)
            .create()
            .number(41_u64)
            .title("Alpha assigned to B's user")
            .cycle_id(mine.id)
            .assignee_user_id(b.user.id)
            .await?;
        Issue::factory()
            .in_team(&a.team, &a.states[2], &a.user)
            .create()
            .number(42_u64)
            .title("Alpha in B's state")
            .cycle_id(mine.id)
            .workflow_state_id(secret.id)
            .await?;
        let got = call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 2 })).await;
        let body = text(&got).to_owned();
        for private in ["Beta stray issue", "Beta secret state", b.user.name.as_str(), "BBB-"] {
            assert!(!body.contains(private), "{private} in {body}");
        }
        let got = payload(&got);
        assert_eq!(
            got["progress"],
            json!({ "total": 2, "started": 0, "completed": 0, "percent": 0 })
        );
        assert_eq!(
            got["assignees"],
            json!([{ "name": "Unassigned", "total": 2, "completed": 0 }])
        );
        let titles: Vec<&Value> = got["issues"]
            .as_array()
            .unwrap()
            .iter()
            .map(|issue| &issue["title"])
            .collect();
        assert_eq!(
            titles,
            [&json!("Alpha assigned to B's user"), &json!("Alpha in B's state")]
        );
        assert_eq!(got["issues"][1]["state"], Value::Null);
        assert_eq!(theirs.number, 1);
        Ok(())
    }

    #[laravel::test]
    async fn leak_mcp_cycles_create(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let theirs = create!(Cycle::factory() { team: &b.team, number: 1_u32, name: "Beta sprint", starts_at: now(), ends_at: now() + 3.days() })
            .await?;
        let dates = json!({ "starts_at": "2026-08-03", "ends_at": "2026-08-14" });
        for key in ["BBB", "ZZZ"] {
            let mut arguments = dates.clone();
            arguments["team_key"] = json!(key);
            let answer = call_tool(&app, &a.user, "cycles-create", arguments).await;
            assert_eq!(error_text(&answer), format!("Team '{key}' not found."));
        }
        // B's number 1 does not make A's number 1 taken, and A's create leaves B's rows alone.
        let mut arguments = dates.clone();
        arguments["team_key"] = json!("AAA");
        arguments["number"] = json!(1);
        let made = call_tool(&app, &a.user, "cycles-create", arguments).await;
        assert_eq!(made["isError"], false, "{made}");
        assert_eq!(Cycle::query().filter(Cycle::team_id.eq(b.team.id)).count().await?, 1);
        let again = Cycle::query().filter(Cycle::id.eq(theirs.id)).first().await?.unwrap();
        assert_eq!((again.name.as_str(), again.number), ("Beta sprint", 1));
        Ok(())
    }

    #[laravel::test]
    async fn leak_mcp_initiatives_list(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        create!(Initiative::factory() { workspace_id: b.workspace.id, name: "Beta secret plan", slug: "beta-secret" })
            .await?;
        let mine = create!(Initiative::factory() {
            workspace_id: a.workspace.id, name: "Mine", slug: "mine", owner_user_id: b.user.id,
        })
        .await?;
        // A live project of A, a trashed one of A and one of B, all linked to A's initiative.
        let live = create!(Project::factory() { workspace: &a.workspace, name: "Live" }).await?;
        let trashed = create!(Project::factory() { workspace: &a.workspace, name: "Trashed" }).await?;
        a.door().await?.trash(&trashed).await?;
        let foreign = create!(Project::factory() { workspace: &b.workspace, name: "Beta secret project" }).await?;
        for project in [&live, &trashed, &foreign] {
            create!(InitiativeProject::factory() { initiative_id: mine.id, project_id: project.id }).await?;
        }
        let listed = call_tool(&app, &a.user, "initiatives-list", json!({})).await;
        for private in ["Beta secret", b.user.name.as_str(), b.user.email.as_str()] {
            assert!(!text(&listed).contains(private), "{private} in {}", text(&listed));
        }
        let listed = payload(&listed);
        assert_eq!(listed["count"], 1);
        assert_eq!(
            listed["initiatives"][0]["project_count"], 1,
            "the live project of this workspace only"
        );
        assert_eq!(
            listed["initiatives"][0]["owner"],
            Value::Null,
            "an owner who is not a member is not named"
        );
        Ok(())
    }

    #[laravel::test]
    async fn leak_mcp_initiatives_create(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let before = Initiative::query().count().await?;
        for owner in [
            b.user.email.clone(),
            b.user.id.to_string(),
            "nobody@example.test".to_owned(),
            "999999".to_owned(),
        ] {
            let answer = call_tool(
                &app,
                &a.user,
                "initiatives-create",
                json!({ "name": "Stolen", "owner": owner }),
            )
            .await;
            assert_eq!(
                error_text(&answer),
                format!("Owner '{owner}' is not a member of workspace '{}'.", a.workspace.slug)
            );
        }
        assert_eq!(Initiative::query().count().await?, before, "nothing was written");
        // With a slug of B, a member of A only: refused, and B gets nothing.
        let answer = call_tool(
            &app,
            &a.user,
            "initiatives-create",
            json!({ "name": "Into B", "workspace_slug": b.workspace.slug }),
        )
        .await;
        assert!(error_text(&answer).contains("not found or you are not a member"));
        assert_eq!(Initiative::query().count().await?, before);
        Ok(())
    }

    #[laravel::test]
    async fn leak_mcp_views_list(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let other = create!(User::factory() {}).await?;
        support::join(&a.workspace, &other, "member").await?;
        let view = |workspace_id: u64, owner: u64, name: &'static str, scope: &'static str| create!(IssueView::factory() { workspace_id: workspace_id, owner_user_id: owner, name: name, scope: scope });
        view(a.workspace.id, a.user.id, "Mine", "personal").await?;
        view(a.workspace.id, other.id, "Someone else's private", "personal").await?;
        view(a.workspace.id, other.id, "Shared", "workspace").await?;
        view(b.workspace.id, b.user.id, "Beta personal", "personal").await?;
        view(b.workspace.id, b.user.id, "Beta everyone", "workspace").await?;
        // A corrupt personal view of A owned by B's user: not the caller's, not shown.
        view(a.workspace.id, b.user.id, "Owned by B's user", "personal").await?;

        let listed = call_tool(&app, &a.user, "views-list", json!({})).await;
        let names: Vec<String> = payload(&listed)["views"]
            .as_array()
            .unwrap()
            .iter()
            .map(|view| view["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["Mine", "Shared"]);
        assert!(!text(&listed).contains("Beta"));
        Ok(())
    }

    #[laravel::test]
    async fn leak_mcp_board_overview(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let project = create!(Project::factory() { workspace: &a.workspace, name: "Alpha project" }).await?;
        let ws_a = a.door().await?;
        ws_a.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[a.team.id])
            .await?;
        // Corrupt rows: B's team linked to A's project, B's issue and a trashed one in it.
        let (project_id, team_id) = (project.id, b.team.id);
        laravel::db::query!("INSERT INTO project_teams (project_id, team_id) VALUES ({project_id}, {team_id})")
            .update()
            .await?;
        Issue::factory()
            .in_team(&a.team, &a.states[4], &a.user)
            .create()
            .number(20_u64)
            .project_id(project.id)
            .await?;
        let gone = Issue::factory()
            .in_team(&a.team, &a.states[4], &a.user)
            .create()
            .number(21_u64)
            .project_id(project.id)
            .await?;
        ws_a.trash(&gone).await?;
        Issue::factory()
            .in_team(&b.team, &b.states[4], &b.user)
            .create()
            .number(40_u64)
            .project_id(project.id)
            .await?;
        // A trashed project with issues, and B's projects and cycles.
        let old = create!(Project::factory() { workspace: &a.workspace, name: "Trashed project" }).await?;
        Issue::factory()
            .in_team(&a.team, &a.states[4], &a.user)
            .create()
            .number(22_u64)
            .project_id(old.id)
            .await?;
        ws_a.trash(&old).await?;
        create!(Project::factory() { workspace: &b.workspace, name: "Beta secret project" }).await?;
        create!(Cycle::factory() { team: &b.team, number: 1_u32, name: "Beta secret sprint", starts_at: now() - 1.days(), ends_at: now() + 1.days() })
            .await?;

        let got = call_tool(&app, &a.user, "board-overview", json!({})).await;
        let body = text(&got).to_owned();
        for private in [
            "Beta",
            "BBB",
            b.workspace.slug.as_str(),
            b.user.email.as_str(),
            "Trashed project",
        ] {
            assert!(!body.contains(private), "{private} in {body}");
        }
        let got = payload(&got);
        assert_eq!(got["workspaces"].as_array().unwrap().len(), 1);
        assert_eq!(got["teams"].as_array().unwrap().len(), 1);
        assert_eq!(got["teams"][0]["active_cycle"], Value::Null);
        let projects = got["projects"].as_array().unwrap();
        assert_eq!(projects.len(), 1, "A's live project only");
        let alpha = projects
            .iter()
            .find(|project| project["name"] == "Alpha project")
            .unwrap();
        assert_eq!(alpha["team_keys"], json!(["AAA"]));
        assert_eq!(
            (&alpha["total_issues"], &alpha["completed_issues"]),
            (&json!(1), &json!(1))
        );
        Ok(())
    }
}
// ---- end Phase 3 task 10 ----

// ---- Phase 4 task 3 ----
/// `graphs-attach` with what only workspace B has: B's issue by identifier, project by slug,
/// milestone by id and by name with B's project slug answer exactly what a missing one answers; an
/// edge to a canonical key that only B has is "not an existing node key" like a key nobody has; and
/// nothing of B is written.
mod phase_4_task_3 {
    use super::*;
    use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference};
    use serde_json::Value;
    use support::mcp::{call_tool, error_text};

    fn payload(owner_type: &str, owner: &str, edges: Value) -> Value {
        json!({
            "owner_type": owner_type,
            "owner": owner,
            "title": "Leak probe",
            "summary": "Probe.",
            "stage": "planned",
            "repo": "acme",
            "ref": "main",
            "references": [{
                "id": "a", "file": "src/A.php", "context": "backend", "role": "model", "change": "read",
                "description": "d", "purpose": "p", "summary": "s", "functions": [],
            }],
            "edges": edges,
        })
    }

    async fn rows_of(workspace_id: u64) -> laravel::Result<[u64; 4]> {
        let graphs = Graph::query()
            .filter(Graph::workspace_id.eq(workspace_id))
            .pluck(Graph::id)
            .await?;
        Ok([
            graphs.len() as u64,
            GraphNode::query()
                .filter(GraphNode::workspace_id.eq(workspace_id))
                .count()
                .await?,
            GraphReference::query()
                .filter(GraphReference::graph_id.is_in(graphs.clone()))
                .count()
                .await?,
            GraphEdge::query()
                .filter(GraphEdge::graph_id.is_in(graphs))
                .count()
                .await?,
        ])
    }

    #[laravel::test]
    async fn leak_graphs_attach_answers_bs_owners_and_keys_like_missing_ones(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let b_project =
            create!(Project::factory() { workspace: &b.workspace, name: "Secret project", slug: "b-secret" }).await?;
        let b_milestone = create!(ProjectMilestone::factory() { project: &b_project, name: "Secret" }).await?;
        // B's own graph: its canonical key `acme:src/OnlyInB.php` exists in B only.
        let mut in_b = payload("issue", &format!("{}-1", b.team.key), json!([]));
        in_b["references"][0]["file"] = json!("src/OnlyInB.php");
        let made = call_tool(&app, &b.user, "graphs-attach", in_b).await;
        assert_eq!(made["isError"], false, "{made}");
        let before = rows_of(b.workspace.id).await?;
        let missing_id = b_milestone.id + 1_000_000;

        let answer = async |owner_type: &str, owner: &str, project_slug: Option<&str>, edges: Value| {
            let mut arguments = payload(owner_type, owner, edges);
            if let Some(slug) = project_slug {
                arguments["project_slug"] = json!(slug);
            }
            error_text(&call_tool(&app, &a.user, "graphs-attach", arguments).await).to_owned()
        };
        let a_issue = format!("{}-1", a.team.key);
        let cases = [
            (
                answer("issue", &format!("{}-1", b.team.key), None, json!([])).await,
                answer("issue", "ZZZ-1", None, json!([]))
                    .await
                    .replace("ZZZ", &b.team.key),
            ),
            (
                answer("project", "b-secret", None, json!([])).await,
                answer("project", "nope", None, json!([]))
                    .await
                    .replace("nope", "b-secret"),
            ),
            (
                answer("milestone", &b_milestone.id.to_string(), None, json!([])).await,
                answer("milestone", &missing_id.to_string(), None, json!([]))
                    .await
                    .replace(&missing_id.to_string(), &b_milestone.id.to_string()),
            ),
            (
                answer("milestone", "Secret", Some("b-secret"), json!([])).await,
                answer("milestone", "Secret", Some("nope"), json!([]))
                    .await
                    .replace("nope", "b-secret"),
            ),
            (
                answer(
                    "issue",
                    &a_issue,
                    None,
                    json!([{ "from": "a", "to": "acme:src/OnlyInB.php", "relation": "uses" }]),
                )
                .await,
                answer(
                    "issue",
                    &a_issue,
                    None,
                    json!([{ "from": "a", "to": "acme:src/Nowhere.php", "relation": "uses" }]),
                )
                .await
                .replace("Nowhere", "OnlyInB"),
            ),
        ];
        for (foreign, missing) in cases {
            assert_eq!(foreign, missing);
            assert!(!foreign.contains("Secret project"), "{foreign}");
        }
        assert_eq!(rows_of(b.workspace.id).await?, before, "nothing of B written");
        assert_eq!(rows_of(a.workspace.id).await?, [0, 0, 0, 0], "nothing of A written");
        Ok(())
    }
}
// ---- end Phase 4 task 3 ----

// ---- Phase 4 task 4 ----
/// `graphs-list`, `graphs-get` and `graphs-delete` with what only workspace B has: B's graph id
/// answers exactly what a missing id answers (and B's rows stay), B's owners answer what missing
/// owners answer, and corrupt rows of A's graph that point at B's node render that node as `null`
/// with no text of B anywhere in the answer.
mod phase_4_task_4 {
    use super::*;
    use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference};
    use serde_json::Value;
    use support::mcp::{call_tool, error_text, payload as answer_payload};

    fn graph_payload(owner_type: &str, owner: &str, file: &str, description: &str) -> Value {
        json!({
            "owner_type": owner_type,
            "owner": owner,
            "title": "Leak probe",
            "summary": format!("{description} summary"),
            "stage": "planned",
            "repo": "acme",
            "ref": "main",
            "references": [{
                "id": "a", "file": file, "context": "backend", "role": "model", "change": "read",
                "description": description, "purpose": format!("{description} purpose"),
                "summary": format!("{description} reference"), "functions": [],
            }],
        })
    }

    async fn rows_of(workspace_id: u64) -> laravel::Result<[u64; 4]> {
        let graphs = Graph::query()
            .filter(Graph::workspace_id.eq(workspace_id))
            .pluck(Graph::id)
            .await?;
        Ok([
            graphs.len() as u64,
            GraphNode::query()
                .filter(GraphNode::workspace_id.eq(workspace_id))
                .count()
                .await?,
            GraphReference::query()
                .filter(GraphReference::graph_id.is_in(graphs.clone()))
                .count()
                .await?,
            GraphEdge::query()
                .filter(GraphEdge::graph_id.is_in(graphs))
                .count()
                .await?,
        ])
    }

    #[laravel::test]
    async fn leak_graphs_read_and_delete_answer_bs_graphs_and_owners_like_missing_ones(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let b_project =
            create!(Project::factory() { workspace: &b.workspace, name: "Secret project", slug: "b-secret" }).await?;
        create!(ProjectMilestone::factory() { project: &b_project, name: "Secret" }).await?;
        let made = call_tool(
            &app,
            &b.user,
            "graphs-attach",
            graph_payload("issue", &format!("{}-1", b.team.key), "src/OnlyInB.php", "Secret of B"),
        )
        .await;
        let b_graph = answer_payload(&made)["id"].as_u64().unwrap();
        let before = rows_of(b.workspace.id).await?;
        let missing = b_graph + 1_000_000;
        let text = async |tool: &str, arguments: Value| {
            error_text(&call_tool(&app, &a.user, tool, arguments).await).to_owned()
        };

        // Graph ids.
        for tool in ["graphs-get", "graphs-delete"] {
            let foreign = text(tool, json!({ "id": b_graph, "confirm": true })).await;
            let absent = text(tool, json!({ "id": missing, "confirm": true }))
                .await
                .replace(&missing.to_string(), &b_graph.to_string());
            assert_eq!(foreign, absent, "{tool}");
            assert_eq!(foreign, format!("Graph {b_graph} not found."));
        }
        // Owners.
        let list = async |owner_type: &str, owner: &str, project_slug: Option<&str>| {
            let mut arguments = json!({ "owner_type": owner_type, "owner": owner });
            if let Some(slug) = project_slug {
                arguments["project_slug"] = json!(slug);
            }
            text("graphs-list", arguments).await
        };
        assert_eq!(
            list("issue", &format!("{}-1", b.team.key), None).await,
            list("issue", "ZZZ-1", None).await.replace("ZZZ", &b.team.key)
        );
        assert_eq!(
            list("project", "b-secret", None).await,
            list("project", "nope", None).await.replace("nope", "b-secret")
        );
        assert_eq!(
            list("milestone", "Secret", Some("b-secret")).await,
            list("milestone", "Secret", Some("nope"))
                .await
                .replace("nope", "b-secret")
        );
        assert_eq!(rows_of(b.workspace.id).await?, before, "nothing of B changed");

        // Corrupt rows: A's graph gets a reference and an edge pointing at B's node.
        let mine = call_tool(
            &app,
            &a.user,
            "graphs-attach",
            graph_payload("issue", &format!("{}-1", a.team.key), "src/A.php", "Mine"),
        )
        .await;
        let a_graph = answer_payload(&mine)["id"].as_u64().unwrap();
        let b_node = GraphNode::query()
            .filter(GraphNode::workspace_id.eq(b.workspace.id))
            .first()
            .await?
            .unwrap();
        let a_node = GraphNode::query()
            .filter(GraphNode::workspace_id.eq(a.workspace.id))
            .first()
            .await?
            .unwrap();
        laravel::db::query!(
            "INSERT INTO graph_references (graph_id, graph_node_id, `change`, created_at, updated_at) \
             VALUES ({a_graph}, {b_node.id}, 'read', NOW(), NOW())"
        )
        .update()
        .await?;
        laravel::db::query!(
            "INSERT INTO graph_edges (graph_id, source_node_id, target_node_id, relation, created_at, updated_at) \
             VALUES ({a_graph}, {a_node.id}, {b_node.id}, 'uses', NOW(), NOW())"
        )
        .update()
        .await?;
        let got = call_tool(&app, &a.user, "graphs-get", json!({ "id": a_graph })).await;
        let shown = answer_payload(&got);
        let raw = shown.to_string();
        for secret in [b_node.key.as_str(), "Secret of B", "OnlyInB"] {
            assert!(!raw.contains(secret), "{secret} leaked: {raw}");
        }
        let corrupt = &shown["references"][0];
        assert_eq!(corrupt["key"], Value::Null, "the invisible node sorts first: {shown}");
        for field in [
            "kind",
            "file",
            "namespace",
            "class",
            "function",
            "signature",
            "visibility",
            "resource_type",
            "resource_name",
        ] {
            assert_eq!(corrupt[field], Value::Null, "{field}");
        }
        assert_eq!(corrupt["change"], "read");
        assert_eq!(
            shown["edges"],
            json!([{ "from": a_node.key, "to": null, "relation": "uses", "label": null }])
        );
        Ok(())
    }
}
// ---- end Phase 4 task 4 ----

// ---- Phase 4 task 5 ----

/// `graphs-map` and `graphs-impact` with B's keys, files, slugs, milestone and graph id answer like
/// missing ones; collisions and signature changes never name B's graphs or owners although B has a
/// graph on the same key texts; a corrupt A graph owned by B's milestone is described `null` (D67).
mod phase_4_task_5 {
    use super::*;
    use app::modules::graphs::models::{Graph, GraphNode, GraphReference, OWNER_MILESTONE};
    use serde_json::Value;
    use support::mcp::{call_tool, error_text, payload as answer_payload};

    fn graph(
        owner_type: &str,
        owner: &str,
        title: &str,
        change: &str,
        signature: &str,
        extra_file: Option<&str>,
    ) -> Value {
        let mut references = vec![json!({
            "id": "svc", "file": "src/Shared.php", "context": "backend", "role": "service", "change": change,
            "namespace": "App", "class": "Shared", "class_type": "class",
            "description": format!("{title} description"), "purpose": format!("{title} purpose"), "summary": format!("{title} summary"),
            "functions": [{ "name": "run", "signature": signature, "visibility": "public", "summary": format!("{title} run") }],
        })];
        if let Some(file) = extra_file {
            references.push(json!({
                "id": "extra", "file": file, "context": "backend", "role": "service", "change": "read",
                "description": "d", "purpose": "p", "summary": "s", "functions": [],
            }));
        }
        let edges = match extra_file {
            Some(_) => json!([{ "from": "extra", "to": "svc#run", "relation": "calls" }]),
            None => json!([]),
        };
        json!({
            "owner_type": owner_type, "owner": owner, "title": title, "summary": "s", "stage": "planned",
            "repo": "acme", "ref": "main", "references": references, "edges": edges,
        })
    }

    #[laravel::test]
    async fn leak_graphs_map_and_impact_answer_bs_keys_slugs_and_graphs_like_missing_ones(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let b_project =
            create!(Project::factory() { workspace: &b.workspace, name: "Secret project", slug: "b-secret" }).await?;
        let b_milestone =
            create!(ProjectMilestone::factory() { project: &b_project, name: "Secret milestone" }).await?;
        // B: a graph on the same key texts as A's, with an older signature, a caller only B has, and an
        // open owner (BBB-1, Backlog).
        let made = call_tool(
            &app,
            &b.user,
            "graphs-attach",
            graph(
                "issue",
                &format!("{}-1", b.team.key),
                "Secret B work",
                "read",
                "run(SecretOfB $b): void",
                Some("src/OnlyInB.php"),
            ),
        )
        .await;
        let b_graph = answer_payload(&made)["id"].as_u64().unwrap();
        // A: a planned change of the same function, and nothing else.
        let planned = call_tool(
            &app,
            &a.user,
            "graphs-attach",
            graph(
                "issue",
                &format!("{}-1", a.team.key),
                "Planned",
                "modified",
                "run(): void",
                None,
            ),
        )
        .await;
        let planned = answer_payload(&planned)["id"].as_u64().unwrap();
        let rows_before = Graph::query()
            .filter(Graph::workspace_id.eq(b.workspace.id))
            .count()
            .await?;

        let map = async |arguments: Value| call_tool(&app, &a.user, "graphs-map", arguments).await;
        let same = async |b_arguments: Value, missing_arguments: Value, what: &str| {
            let of_b = map(b_arguments).await;
            let missing = map(missing_arguments).await;
            let (of_b, missing) = (error_text(&of_b).to_owned(), error_text(&missing).to_owned());
            (of_b, missing, what.to_owned())
        };
        for (of_b, missing, what) in [
            same(
                json!({ "mode": "node", "key": "acme:src/OnlyInB.php" }),
                json!({ "mode": "node", "key": "acme:src/Nowhere.php" }),
                "key",
            )
            .await,
            same(
                json!({ "mode": "node", "file": "src/OnlyInB.php" }),
                json!({ "mode": "node", "file": "src/Nowhere.php" }),
                "file",
            )
            .await,
            same(
                json!({ "mode": "path", "key": "acme:src/Shared.php#Shared::run", "to": "acme:src/OnlyInB.php" }),
                json!({ "mode": "path", "key": "acme:src/Shared.php#Shared::run", "to": "acme:src/Nowhere.php" }),
                "to",
            )
            .await,
            same(
                json!({ "mode": "subgraph", "project_slug": "b-secret" }),
                json!({ "mode": "subgraph", "project_slug": "a-nowhere" }),
                "project_slug",
            )
            .await,
            same(
                json!({ "mode": "subgraph", "milestone": b_milestone.id }),
                json!({ "mode": "subgraph", "milestone": 99_999_999 }),
                "milestone",
            )
            .await,
        ] {
            assert_eq!(
                of_b.replace("OnlyInB", "Nowhere")
                    .replace("b-secret", "a-nowhere")
                    .replace(&b_milestone.id.to_string(), "99999999"),
                missing,
                "{what}: B's answers like a missing one"
            );
        }
        let impact_of_b = call_tool(&app, &a.user, "graphs-impact", json!({ "graph_id": b_graph })).await;
        let impact_missing = call_tool(&app, &a.user, "graphs-impact", json!({ "graph_id": 99_999_999 })).await;
        assert_eq!(
            error_text(&impact_of_b).replace(&b_graph.to_string(), "N"),
            error_text(&impact_missing).replace("99999999", "N"),
            "graphs-impact: B's graph like a missing one"
        );

        // The planned change in A: its only collisions and signatures would be B's.
        let impact = call_tool(
            &app,
            &a.user,
            "graphs-impact",
            json!({ "graph_id": planned, "depth": 3 }),
        )
        .await;
        let text = support::mcp::text(&impact).to_owned();
        let body = answer_payload(&impact);
        assert_eq!(body["collisions"], json!([]), "{text}");
        assert_eq!(body["signature_changes"], json!([]), "{text}");
        assert_eq!(body["affected"], json!([]), "B's caller is not A's: {text}");
        for secret in ["Secret B work", "SecretOfB", "OnlyInB", &format!("{}-1", b.team.key)] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        let hotspots = call_tool(&app, &a.user, "graphs-map", json!({ "mode": "hotspots", "limit": 100 })).await;
        assert!(!support::mcp::text(&hotspots).contains("OnlyInB"), "{hotspots}");
        assert_eq!(
            Graph::query()
                .filter(Graph::workspace_id.eq(b.workspace.id))
                .count()
                .await?,
            rows_before,
            "B's graphs unchanged"
        );

        // D67: a corrupt A graph owned by B's milestone references A's node: described `null`.
        let node = GraphNode::query()
            .filter(GraphNode::workspace_id.eq(a.workspace.id) & GraphNode::key.eq("acme:src/Shared.php#Shared"))
            .first()
            .await?
            .unwrap();
        laravel::db::query!(
            "INSERT INTO graphs (workspace_id, owner_type, owner_id, title, summary, stage, repo, `ref`, version, created_at, updated_at) \
             VALUES ({a.workspace.id}, {OWNER_MILESTONE}, {b_milestone.id}, 'Corrupt', 's', 'planned', 'acme', 'main', 1, NOW(), NOW())"
        )
        .update()
        .await?;
        let corrupt = Graph::query()
            .filter(Graph::title.eq("Corrupt"))
            .first()
            .await?
            .unwrap();
        laravel::db::query!(
            "INSERT INTO graph_references (graph_id, graph_node_id, `change`, created_at, updated_at) \
             VALUES ({corrupt.id}, {node.id}, 'read', NOW(), NOW())"
        )
        .update()
        .await?;
        let described = map(json!({ "mode": "node", "key": "acme:src/Shared.php#Shared" })).await;
        let text = support::mcp::text(&described).to_owned();
        let referenced_by = answer_payload(&described)["referenced_by"].clone();
        let corrupt_entry = referenced_by
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["graph"] == "Corrupt")
            .unwrap_or_else(|| panic!("the corrupt graph is A's row (D81): {text}"))
            .clone();
        assert_eq!(corrupt_entry["owner"], Value::Null, "D67: {text}");
        assert!(
            !text.contains("Secret milestone") && !text.contains("b-secret"),
            "{text}"
        );
        assert_eq!(
            GraphReference::query()
                .filter(GraphReference::graph_id.eq(b_graph))
                .count()
                .await?,
            4,
            "B's references unchanged"
        );
        Ok(())
    }

    /// Fix round 1 (review m7): corrupt edges of an A graph through a node of B (A's X → B's Y → A's
    /// Z, in a graph other than the analysed one) are not walked: `path` X→Z is "No path" as without them, `neighbors` of X lists nothing, and
    /// an impact seeded on Z reaches nothing, so no reply shows that a hidden node exists.
    #[laravel::test]
    async fn leak_walks_never_pass_through_another_workspaces_node(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let made = call_tool(
            &app,
            &a.user,
            "graphs-attach",
            json!({
                "owner_type": "issue", "owner": format!("{}-1", a.team.key), "title": "Ends", "summary": "s",
                "stage": "planned", "repo": "acme", "ref": "main", "edges": [],
                "references": [
                    { "id": "x", "file": "src/X.php", "context": "backend", "role": "model", "change": "read", "description": "d", "purpose": "p", "summary": "s", "functions": [] },
                    { "id": "z", "file": "src/Z.php", "context": "backend", "role": "model", "change": "modified", "description": "d", "purpose": "p", "summary": "s", "functions": [] },
                ],
            }),
        )
        .await;
        let ends = answer_payload(&made)["id"].as_u64().unwrap();
        // The corrupt edges live in a second A graph: the impact walks only the edges of graphs other
        // than the one analysed (4.5 re-review n1: in `ends` itself they proved nothing).
        let made = call_tool(
            &app,
            &a.user,
            "graphs-attach",
            json!({
                "owner_type": "issue", "owner": format!("{}-2", a.team.key), "title": "Elsewhere", "summary": "s",
                "stage": "observed", "repo": "acme", "ref": "main", "edges": [],
                "references": [
                    { "id": "w", "file": "src/W.php", "context": "backend", "role": "model", "change": "read", "description": "d", "purpose": "p", "summary": "s", "functions": [] },
                ],
            }),
        )
        .await;
        let elsewhere = answer_payload(&made)["id"].as_u64().unwrap();
        call_tool(
            &app,
            &b.user,
            "graphs-attach",
            graph(
                "issue",
                &format!("{}-1", b.team.key),
                "Hidden",
                "read",
                "run(): void",
                None,
            ),
        )
        .await;
        let node_of = async |workspace: u64, key: &str| -> laravel::Result<u64> {
            Ok(GraphNode::query()
                .filter(GraphNode::workspace_id.eq(workspace) & GraphNode::key.eq(key))
                .value(GraphNode::id)
                .await?
                .unwrap())
        };
        let x = node_of(a.workspace.id, "acme:src/X.php").await?;
        let z = node_of(a.workspace.id, "acme:src/Z.php").await?;
        let y = node_of(b.workspace.id, "acme:src/Shared.php").await?;
        for (source, target) in [(x, y), (y, z)] {
            laravel::db::query!(
                "INSERT INTO graph_edges (graph_id, source_node_id, target_node_id, relation, created_at, updated_at) \
                 VALUES ({elsewhere}, {source}, {target}, 'calls', NOW(), NOW())"
            )
            .update()
            .await?;
        }
        let path = call_tool(
            &app,
            &a.user,
            "graphs-map",
            json!({ "mode": "path", "key": "acme:src/X.php", "to": "acme:src/Z.php" }),
        )
        .await;
        assert_eq!(
            error_text(&path),
            "No path between 'acme:src/X.php' and 'acme:src/Z.php' within 6 steps."
        );
        let around = call_tool(
            &app,
            &a.user,
            "graphs-map",
            json!({ "mode": "neighbors", "key": "acme:src/X.php", "depth": 3 }),
        )
        .await;
        let around = answer_payload(&around);
        assert_eq!(around["neighbors"], json!([]), "{around}");
        assert_eq!(around["edges"], json!([]), "{around}");
        let impact = call_tool(&app, &a.user, "graphs-impact", json!({ "graph_id": ends, "depth": 3 })).await;
        let impact = answer_payload(&impact);
        assert_eq!(impact["affected"], json!([]), "{impact}");
        Ok(())
    }
}
// ---- end Phase 4 task 5 ----

// ---- Phase 4 task 6 ----

/// The graph web routes (`/map`, `/graphs/map`, `/graphs/owners/{type}/{id}`, `/graphs/{graph}`,
/// `/graphs/{graph}/impact`) with B's ids, slugs, milestone ids and graph ids answer exactly as for
/// a missing one; B's graphs never reach A's map; a corrupt A graph that names B's node shows no
/// text of B anywhere.
mod phase_4_task_6 {
    use super::*;
    use app::modules::graphs::models::{Graph, GraphNode, GraphReference};
    use laravel::testing::TestResponse;
    use serde_json::Value;
    use support::mcp::{call_tool, payload as answer_payload};

    fn file_graph(owner_type: &str, owner: &str, title: &str, file: &str, secret: &str) -> Value {
        json!({
            "owner_type": owner_type, "owner": owner, "title": title, "summary": format!("{secret} summary"),
            "stage": "planned", "repo": "acme", "ref": "main", "edges": [],
            "references": [{
                "id": "svc", "file": file, "context": "backend", "role": "service", "change": "modified",
                "namespace": "App", "class": "Svc", "class_type": "class",
                "description": format!("{secret} description"), "purpose": format!("{secret} purpose"),
                "summary": format!("{secret} reference"),
                "functions": [{ "name": "run", "signature": "run(): void", "visibility": "public", "summary": format!("{secret} run") }],
            }],
        })
    }

    async fn get(app: &Application, user: &User, uri: &str) -> TestResponse {
        app.get(uri).acting_as(user).header("accept", "application/json").await
    }

    /// The same status and the same body for B's row and for a row that does not exist.
    async fn same_answer(app: &Application, user: &User, foreign: &str, missing: &str) {
        let (one, other) = (get(app, user, foreign).await, get(app, user, missing).await);
        assert_eq!(one.status(), other.status(), "{foreign} vs {missing}");
        assert_eq!(one.status().as_u16(), 404, "{foreign}: {}", one.text());
        assert_eq!(one.text(), other.text(), "{foreign} vs {missing}");
    }

    #[laravel::test]
    async fn leak_graph_web_routes_answer_bs_ids_slugs_and_milestones_like_missing_ones(
        app: Application,
    ) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let b_project =
            create!(Project::factory() { workspace: &b.workspace, name: "Secret project", slug: "b-secret" }).await?;
        let b_milestone =
            create!(ProjectMilestone::factory() { project: &b_project, name: "Secret milestone" }).await?;
        let made = call_tool(
            &app,
            &b.user,
            "graphs-attach",
            file_graph(
                "issue",
                &format!("{}-1", b.team.key),
                "Secret B work",
                "src/SecretB.php",
                "Hidden",
            ),
        )
        .await;
        let b_graph = answer_payload(&made)["id"].as_u64().unwrap();
        let rows_before = (
            Graph::query()
                .filter(Graph::workspace_id.eq(b.workspace.id))
                .count()
                .await?,
            GraphReference::query()
                .filter(GraphReference::graph_id.eq(b_graph))
                .count()
                .await?,
        );
        let missing = 99_999_999_u64;

        for kind in ["issue", "project", "milestone"] {
            let foreign = match kind {
                "issue" => b.issues[0].id,
                "project" => b_project.id,
                _ => b_milestone.id,
            };
            same_answer(
                &app,
                &a.user,
                &format!("/graphs/owners/{kind}/{foreign}"),
                &format!("/graphs/owners/{kind}/{missing}"),
            )
            .await;
        }
        same_answer(
            &app,
            &a.user,
            &format!("/graphs/{b_graph}"),
            &format!("/graphs/{missing}"),
        )
        .await;
        same_answer(
            &app,
            &a.user,
            &format!("/graphs/{b_graph}/impact?depth=3"),
            &format!("/graphs/{missing}/impact?depth=3"),
        )
        .await;
        // The scope's messages echo what was asked, for B's slug or id as for an unknown one.
        let by_slug = get(&app, &a.user, "/graphs/map?project=b-secret").await;
        assert_eq!(by_slug.status().as_u16(), 404);
        assert_eq!(by_slug.json(), json!({ "message": "Project 'b-secret' not found." }));
        let by_milestone = get(&app, &a.user, &format!("/graphs/map?milestone={}", b_milestone.id)).await;
        assert_eq!(by_milestone.status().as_u16(), 404);
        assert_eq!(
            by_milestone.json(),
            json!({ "message": format!("Milestone {} not found.", b_milestone.id) })
        );
        // The page does not look the filters up; its picker lists A's projects only.
        let page = app
            .get("/map?project=b-secret")
            .acting_as(&a.user)
            .header("x-inertia", "true")
            .await;
        page.assert_ok();
        assert!(!page.text().contains("Secret project"), "{}", page.text());
        assert!(!page.text().contains("Hidden"), "{}", page.text());

        let rows_after = (
            Graph::query()
                .filter(Graph::workspace_id.eq(b.workspace.id))
                .count()
                .await?,
            GraphReference::query()
                .filter(GraphReference::graph_id.eq(b_graph))
                .count()
                .await?,
        );
        assert_eq!(rows_after, rows_before, "B's graph rows unchanged");
        Ok(())
    }

    #[laravel::test]
    async fn leak_bs_graphs_never_reach_as_map(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        // The same key in both workspaces: each map counts its own node once.
        for (fixture, title, secret) in [(&a, "A work", "Open"), (&b, "B work", "Hidden")] {
            call_tool(
                &app,
                &fixture.user,
                "graphs-attach",
                file_graph(
                    "issue",
                    &format!("{}-1", fixture.team.key),
                    title,
                    "src/Shared.php",
                    secret,
                ),
            )
            .await;
        }
        call_tool(
            &app,
            &b.user,
            "graphs-attach",
            file_graph(
                "issue",
                &format!("{}-2", b.team.key),
                "B only",
                "src/OnlyB.php",
                "Hidden",
            ),
        )
        .await;
        let map = get(&app, &a.user, "/graphs/map").await;
        map.assert_ok();
        let body = map.json();
        // A file, a class and a function, with their two `contains` links.
        assert_eq!(body["nodes"].as_array().unwrap().len(), 3, "{body}");
        assert_eq!(body["links"].as_array().unwrap().len(), 2, "{body}");
        assert_eq!(body["stats"]["graphs"], 1, "{body}");
        assert!(
            body["nodes"].as_array().unwrap().iter().all(|node| node["graphs"] == 1),
            "{body}"
        );
        let text = map.text();
        assert!(!text.contains("OnlyB") && !text.contains("Hidden"), "{text}");
        Ok(())
    }

    #[laravel::test]
    async fn leak_a_corrupt_graph_naming_bs_node_shows_no_text_of_b(app: Application) -> laravel::Result<()> {
        let (a, b) = two_workspaces(&app).await?;
        let made = call_tool(
            &app,
            &a.user,
            "graphs-attach",
            file_graph("issue", &format!("{}-1", a.team.key), "A work", "src/Mine.php", "Open"),
        )
        .await;
        let a_graph = answer_payload(&made)["id"].as_u64().unwrap();
        call_tool(
            &app,
            &b.user,
            "graphs-attach",
            file_graph(
                "issue",
                &format!("{}-1", b.team.key),
                "B work",
                "src/SecretB.php",
                "Hidden",
            ),
        )
        .await;
        let node_of = async |workspace: u64, key: &str| -> laravel::Result<u64> {
            Ok(GraphNode::query()
                .filter(GraphNode::workspace_id.eq(workspace) & GraphNode::key.eq(key))
                .value(GraphNode::id)
                .await?
                .unwrap())
        };
        let mine = node_of(a.workspace.id, "acme:src/Mine.php#Svc::run").await?;
        let secret_file = node_of(b.workspace.id, "acme:src/SecretB.php").await?;
        let secret_run = node_of(b.workspace.id, "acme:src/SecretB.php#Svc::run").await?;
        // Corrupt rows of A's graph: a reference to B's function (modified: an impact seed) and two
        // edges between A's node and B's.
        laravel::db::query!(
            "INSERT INTO graph_references (graph_id, graph_node_id, context, role, `change`, description, created_at, updated_at) \
             VALUES ({a_graph}, {secret_run}, 'backend', 'service', 'modified', 'corrupt', NOW(), NOW())"
        )
        .update()
        .await?;
        for (source, target) in [(mine, secret_file), (secret_run, mine)] {
            laravel::db::query!(
                "INSERT INTO graph_edges (graph_id, source_node_id, target_node_id, relation, created_at, updated_at) \
                 VALUES ({a_graph}, {source}, {target}, 'calls', NOW(), NOW())"
            )
            .update()
            .await?;
        }
        for uri in [
            format!("/graphs/{a_graph}"),
            format!("/graphs/{a_graph}/impact?depth=3"),
            "/graphs/map".to_owned(),
            "/graphs/map?context=backend".to_owned(),
            format!("/graphs/owners/issue/{}", a.issues[0].id),
        ] {
            let response = get(&app, &a.user, &uri).await;
            response.assert_ok();
            let text = response.text();
            for secret in [
                "SecretB",
                "Hidden",
                &format!("\"id\":{secret_file},"),
                &format!("\"id\":{secret_run},"),
            ] {
                assert!(!text.contains(secret), "{uri} shows `{secret}`: {text}");
            }
        }
        // The drawn graph has no link to a node it does not draw.
        let drawn = get(&app, &a.user, &format!("/graphs/{a_graph}")).await.json();
        let drawn_ids: Vec<&Value> = drawn["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| &node["id"])
            .collect();
        for link in drawn["links"].as_array().unwrap() {
            assert!(
                drawn_ids.contains(&&link["source"]) && drawn_ids.contains(&&link["target"]),
                "{drawn}"
            );
        }
        Ok(())
    }
}
// ---- end Phase 4 task 6 ----
