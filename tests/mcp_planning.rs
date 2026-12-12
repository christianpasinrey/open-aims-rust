//! The planning tools (`cycles-list`, `cycles-get`, `cycles-create`, `initiatives-list`,
//! `initiatives-create`, `views-list`, `board-overview`) beyond what the PHP fixture pins
//! (`mcp-calls-planning.json`, replayed in `tests/mcp_tools.rs`): PHP's own tests of them
//! (CyclesSprintReviewTest, BoardOverviewTest, the planning part of WorkspaceScopingTest), who may
//! call them (decision D21), the bounds this port puts on lists PHP leaves open, and that the write
//! tools and the web pages are one implementation.

mod support;

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::initiatives::models::Initiative;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectTeam};
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::views::models::IssueView;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, ZonedDateTime};
use serde_json::{Value, json};
use support::mcp::{call_tool, error_text, keys, payload, text};
use support::{WsFixture, join, two_workspaces};

async fn cycle_of(a: &WsFixture, number: u32, from: ZonedDateTime, to: ZonedDateTime) -> laravel::Result<Cycle> {
    create!(Cycle::factory() {
        team: &a.team, number: number, name: format!("Sprint {number}"), starts_at: from, ends_at: to,
    })
    .await
}

fn now() -> ZonedDateTime {
    laravel::now()
}

// ---- ported from PHP: CyclesSprintReviewTest ----

#[laravel::test]
async fn cycles_get_returns_the_issues_in_the_cycle(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let created = call_tool(
        &app,
        &a.user,
        "cycles-create",
        json!({ "team_key": a.team.key, "starts_at": "2026-08-03", "ends_at": "2026-08-14", "name": "Sprint 1" }),
    )
    .await;
    assert_eq!(created["isError"], false, "{created}");
    let cycle = Cycle::query()
        .filter(Cycle::team_id.eq(a.team.id))
        .first()
        .await?
        .unwrap();

    Issue::factory()
        .in_team(&a.team, &a.states[3], &a.user)
        .create()
        .number(10_u64)
        .title("Wire the importer")
        .cycle_id(cycle.id)
        .estimate(3.0_f64)
        .assignee_user_id(a.user.id)
        .await?;
    Issue::factory()
        .in_team(&a.team, &a.states[4], &a.user)
        .create()
        .number(11_u64)
        .title("Backfill the index")
        .cycle_id(cycle.id)
        .estimate(5.0_f64)
        .await?;

    let got = call_tool(
        &app,
        &a.user,
        "cycles-get",
        json!({ "team_key": a.team.key, "number": cycle.number }),
    )
    .await;
    let body = text(&got);
    for wanted in [
        "AAA-10",
        "Wire the importer",
        "In Progress",
        a.user.name.as_str(),
        "AAA-11",
        "Backfill the index",
        "Done",
    ] {
        assert!(body.contains(wanted), "{wanted} in {body}");
    }
    Ok(())
}

#[laravel::test]
async fn cycles_get_keeps_the_progress_keys_alongside_the_issues(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let cycle = cycle_of(&a, 1, now() - 1.days(), now() + 1.days()).await?;
    Issue::factory()
        .in_team(&a.team, &a.states[4], &a.user)
        .create()
        .number(10_u64)
        .title("shipped")
        .cycle_id(cycle.id)
        .await?;

    let got = payload(&call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 1 })).await);
    assert_eq!(
        keys(&got),
        [
            "team_key",
            "number",
            "name",
            "description",
            "starts_at",
            "ends_at",
            "completed_at",
            "is_current",
            "progress",
            "assignees",
            "issues",
            "url"
        ]
    );
    assert_eq!(
        got["progress"],
        json!({ "total": 1, "started": 0, "completed": 1, "percent": 100 })
    );
    Ok(())
}

#[laravel::test]
async fn cycles_get_leaves_archived_issues_out(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let cycle = cycle_of(&a, 1, now() - 1.days(), now() + 1.days()).await?;
    Issue::factory()
        .in_team(&a.team, &a.states[2], &a.user)
        .create()
        .number(10_u64)
        .title("live issue")
        .cycle_id(cycle.id)
        .await?;
    Issue::factory()
        .in_team(&a.team, &a.states[2], &a.user)
        .create()
        .number(11_u64)
        .title("archived issue")
        .cycle_id(cycle.id)
        .archived_at(laravel::now())
        .await?;

    let got = text(&call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 1 })).await).to_owned();
    assert!(got.contains("live issue"));
    assert!(!got.contains("archived issue"));
    Ok(())
}

// ---- ported from PHP: BoardOverviewTest ----

async fn overview(app: &Application, user: &User, arguments: Value) -> Value {
    let answer = call_tool(app, user, "board-overview", arguments).await;
    assert_eq!(answer["isError"], false, "{answer}");
    payload(&answer)
}

#[laravel::test]
async fn board_overview_returns_the_workspace_the_caller_teams_states_projects_and_the_active_cycle(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, name: "Apollo" }).await?;
    a.door()
        .await?
        .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    for (number, state) in [(10_u64, 4), (11, 2)] {
        Issue::factory()
            .in_team(&a.team, &a.states[state], &a.user)
            .create()
            .number(number)
            .project_id(project.id)
            .await?;
    }
    create!(Cycle::factory() {
        team: &a.team, number: 4_u32, name: "Sprint 4",
        starts_at: now() - 3.days(), ends_at: now() + 4.days(),
    })
    .await?;

    let body = overview(&app, &a.user, json!({})).await;
    assert_eq!(keys(&body), ["workspace", "me", "workspaces", "teams", "projects"]);
    assert_eq!(
        body["workspace"],
        json!({ "id": a.workspace.id, "name": a.workspace.name, "slug": a.workspace.slug })
    );
    assert_eq!(
        body["me"],
        json!({ "id": a.user.id, "name": a.user.name, "email": a.user.email })
    );
    let team = &body["teams"][0];
    assert_eq!(body["teams"].as_array().unwrap().len(), 1);
    assert_eq!(
        keys(team),
        ["id", "key", "name", "color", "icon", "states", "active_cycle"]
    );
    assert_eq!(team["key"], "AAA");
    let names: Vec<&str> = team["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|state| state["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Triage", "Backlog", "Todo", "In Progress", "Done", "Canceled"]);
    assert_eq!(keys(&team["states"][0]), ["id", "name", "type", "color", "position"]);
    assert_eq!(team["active_cycle"]["number"], 4);
    assert_eq!(team["active_cycle"]["name"], "Sprint 4");
    assert_eq!(keys(&team["active_cycle"]), ["number", "name", "starts_at", "ends_at"]);

    assert_eq!(body["projects"].as_array().unwrap().len(), 1);
    let project_row = &body["projects"][0];
    assert_eq!(
        keys(project_row),
        [
            "id",
            "slug",
            "name",
            "state",
            "color",
            "icon",
            "team_keys",
            "total_issues",
            "completed_issues",
            "progress_percent"
        ]
    );
    assert_eq!(project_row["slug"], json!(project.slug));
    assert_eq!(project_row["team_keys"], json!(["AAA"]));
    assert_eq!(
        (
            &project_row["total_issues"],
            &project_row["completed_issues"],
            &project_row["progress_percent"]
        ),
        (&json!(2), &json!(1), &json!(50))
    );
    Ok(())
}

#[laravel::test]
async fn board_overview_orders_states_by_position_not_by_creation(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let team = create!(Team::factory() { workspace: &a.workspace, name: "Aardvark", key: "ZZZ" }).await?;
    for (position, name) in [(2_u16, "Last"), (0, "First"), (1, "Middle")] {
        create!(WorkflowState::factory() { team: &team, name: name, kind: "unstarted", position: position }).await?;
    }
    let body = overview(&app, &a.user, json!({})).await;
    // Teams by name: Aardvark comes before Engineering.
    assert_eq!(body["teams"][0]["key"], "ZZZ");
    let names: Vec<&str> = body["teams"][0]["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|state| state["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["First", "Middle", "Last"]);
    Ok(())
}

#[laravel::test]
async fn board_overview_reports_a_null_active_cycle_when_none_spans_now(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    cycle_of(&a, 1, now() - 20.days(), now() - 6.days()).await?;
    cycle_of(&a, 2, now() + 2.days(), now() + 16.days()).await?;
    let closed = create!(Cycle::factory() {
        team: &a.team, number: 3_u32, name: "Closed",
        starts_at: now() - 2.days(), ends_at: now() + 5.days(), completed_at: now() - 1.days(),
    })
    .await?;
    assert!(closed.completed_at.is_some());

    assert_eq!(
        overview(&app, &a.user, json!({})).await["teams"][0]["active_cycle"],
        Value::Null
    );
    Ok(())
}

#[laravel::test]
async fn board_overview_the_latest_start_wins_between_two_active_cycles(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    cycle_of(&a, 1, now() - 5.days(), now() + 5.days()).await?;
    cycle_of(&a, 2, now() - 1.days(), now() + 9.days()).await?;
    cycle_of(&a, 3, now() - 3.days(), now() + 2.days()).await?;
    assert_eq!(
        overview(&app, &a.user, json!({})).await["teams"][0]["active_cycle"]["number"],
        2
    );
    Ok(())
}

#[laravel::test]
async fn board_overview_returns_zero_progress_for_a_project_without_issues(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    create!(Project::factory() { workspace: &a.workspace }).await?;
    let project = &overview(&app, &a.user, json!({})).await["projects"][0];
    assert_eq!(project["total_issues"], 0);
    assert_eq!(project["progress_percent"], 0);
    assert_eq!(project["team_keys"], json!([]));
    Ok(())
}

#[laravel::test]
async fn board_overview_lists_the_callers_other_workspaces_and_returns_only_the_requested_ones_data(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    // The caller also belongs to B, and may select either.
    let both = create!(User::factory() {}).await?;
    join(&a.workspace, &both, "member").await?;
    join(&b.workspace, &both, "member").await?;

    let body = overview(&app, &both, json!({ "workspace_slug": a.workspace.slug })).await;
    let teams: Vec<&str> = body["teams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["key"].as_str().unwrap())
        .collect();
    assert_eq!(teams, ["AAA"]);
    assert_eq!(body["workspaces"].as_array().unwrap().len(), 2);
    assert_eq!(keys(&body["workspaces"][0]), ["slug", "name", "is_active"]);
    let active: Vec<&Value> = body["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|workspace| workspace["is_active"] == true)
        .map(|workspace| &workspace["slug"])
        .collect();
    assert_eq!(active, [&json!(a.workspace.slug)]);

    let other = overview(&app, &both, json!({ "workspace_slug": b.workspace.slug })).await;
    assert_eq!(other["workspace"]["slug"], json!(b.workspace.slug));
    assert_eq!(other["teams"][0]["key"], "BBB");
    Ok(())
}

#[laravel::test]
async fn board_overview_errors_with_the_usable_slugs_for_a_workspace_the_caller_is_not_in(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let answer = call_tool(
        &app,
        &a.user,
        "board-overview",
        json!({ "workspace_slug": b.workspace.slug }),
    )
    .await;
    let message = error_text(&answer);
    assert!(message.contains(&a.workspace.slug), "{message}");
    assert!(!message.contains("BBB"));
    Ok(())
}

// ---- ported from PHP: WorkspaceScopingTest (the planning tools) ----

#[laravel::test]
async fn every_planning_tool_reports_the_same_workspace_error(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    for (tool, arguments) in [
        ("initiatives-list", json!({})),
        ("cycles-list", json!({ "team_key": "AAA" })),
        ("cycles-get", json!({ "team_key": "AAA", "number": 1 })),
        (
            "cycles-create",
            json!({ "team_key": "AAA", "starts_at": "2026-08-03", "ends_at": "2026-08-14" }),
        ),
        ("initiatives-create", json!({ "name": "Nope" })),
        ("views-list", json!({})),
        ("board-overview", json!({})),
    ] {
        let mut arguments = arguments;
        arguments["workspace_slug"] = json!(b.workspace.slug);
        let answer = call_tool(&app, &a.user, tool, arguments).await;
        let message = error_text(&answer);
        assert!(
            message.contains("not found or you are not a member"),
            "{tool}: {message}"
        );
        assert!(
            message.contains(&format!("Available: {}", a.workspace.slug)),
            "{tool}: {message}"
        );
    }
    assert_eq!(Cycle::query().count().await?, 0);
    assert_eq!(Initiative::query().count().await?, 0);
    Ok(())
}

// ---- a caller of two workspaces reaches only the one selected ----

#[laravel::test]
async fn a_caller_of_two_workspaces_reaches_only_the_selected_one(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let both = create!(User::factory() {}).await?;
    join(&a.workspace, &both, "member").await?;
    join(&b.workspace, &both, "member").await?;
    let in_a = cycle_of(&a, 1, now() - 1.days(), now() + 1.days()).await?;
    create!(Cycle::factory() { team: &b.team, number: 1_u32, name: "Beta", starts_at: now(), ends_at: now() + 2.days() })
        .await?;
    create!(Initiative::factory() { workspace_id: a.workspace.id, name: "Alpha plan", slug: "alpha-plan" }).await?;
    create!(Initiative::factory() { workspace_id: b.workspace.id, name: "Beta plan", slug: "beta-plan" }).await?;
    create!(IssueView::factory() { workspace_id: a.workspace.id, owner_user_id: both.id, name: "Mine in A", scope: "personal" }).await?;
    create!(IssueView::factory() { workspace_id: b.workspace.id, owner_user_id: both.id, name: "Mine in B", scope: "personal" }).await?;

    for (workspace, key, cycle_name, initiative, view) in [
        (&a.workspace, "AAA", "Sprint 1", "Alpha plan", "Mine in A"),
        (&b.workspace, "BBB", "Beta", "Beta plan", "Mine in B"),
    ] {
        let slug = json!(workspace.slug);
        let cycles = payload(
            &call_tool(
                &app,
                &both,
                "cycles-list",
                json!({ "team_key": key, "workspace_slug": slug }),
            )
            .await,
        );
        assert_eq!(cycles["cycles"][0]["name"], cycle_name);
        let other_key = if key == "AAA" { "BBB" } else { "AAA" };
        let answer = call_tool(
            &app,
            &both,
            "cycles-list",
            json!({ "team_key": other_key, "workspace_slug": slug }),
        )
        .await;
        assert_eq!(error_text(&answer), format!("Team '{other_key}' not found."));
        let initiatives = payload(&call_tool(&app, &both, "initiatives-list", json!({ "workspace_slug": slug })).await);
        assert_eq!(initiatives["count"], 1);
        assert_eq!(initiatives["initiatives"][0]["name"], initiative);
        let views = payload(&call_tool(&app, &both, "views-list", json!({ "workspace_slug": slug })).await);
        assert_eq!(views["views"][0]["name"], view);
        assert_eq!(views["count"], 1);
    }
    // Without a slug: the first membership by id (A).
    let first = payload(&call_tool(&app, &both, "initiatives-list", json!({})).await);
    assert_eq!(first["initiatives"][0]["name"], "Alpha plan");
    // A write reaches only the selected one.
    let made = call_tool(
        &app,
        &both,
        "cycles-create",
        json!({ "team_key": "BBB", "starts_at": "2026-09-01", "ends_at": "2026-09-14", "workspace_slug": b.workspace.slug }),
    )
    .await;
    assert_eq!(made["isError"], false, "{made}");
    assert_eq!(
        Cycle::query().filter(Cycle::team_id.eq(a.team.id)).count().await?,
        1,
        "A is untouched"
    );
    assert_eq!(Cycle::query().filter(Cycle::team_id.eq(b.team.id)).count().await?, 2);
    assert_eq!(in_a.number, 1);
    Ok(())
}

// ---- who may call them (D21): every role, a guest too ----

#[laravel::test]
async fn every_role_reads_and_writes_the_planning_tools(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mut number = 0;
    for role in ["guest", "member", "admin"] {
        let person = create!(User::factory() {}).await?;
        join(&a.workspace, &person, role).await?;
        number += 1;
        let made = call_tool(
            &app,
            &person,
            "cycles-create",
            json!({ "team_key": "AAA", "starts_at": "2026-08-03", "ends_at": "2026-08-14", "workspace_slug": a.workspace.slug }),
        )
        .await;
        assert_eq!(made["isError"], false, "{role}: {made}");
        assert_eq!(payload(&made)["number"], number, "{role}");
        let initiative = call_tool(
            &app,
            &person,
            "initiatives-create",
            json!({ "name": format!("By {role}"), "owner": "me", "workspace_slug": a.workspace.slug }),
        )
        .await;
        assert_eq!(initiative["isError"], false, "{role}: {initiative}");
        for tool in ["cycles-list", "initiatives-list", "views-list", "board-overview"] {
            let read = call_tool(
                &app,
                &person,
                tool,
                json!({ "team_key": "AAA", "workspace_slug": a.workspace.slug }),
            )
            .await;
            assert_eq!(read["isError"], false, "{role}: {tool}: {read}");
        }
    }
    let owners = Initiative::query()
        .order_by(Initiative::id)
        .pluck(Initiative::owner_user_id)
        .await?;
    assert_eq!(owners.iter().filter(|owner| owner.is_some()).count(), 3);
    Ok(())
}

// ---- the web page and the tool are one implementation ----

#[laravel::test]
async fn a_cycle_made_by_the_tool_and_one_made_by_the_page_are_the_same_row(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let made = call_tool(
        &app,
        &a.user,
        "cycles-create",
        json!({ "team_key": "AAA", "starts_at": "2026-08-03", "ends_at": "2026-08-14", "description": "Goal" }),
    )
    .await;
    assert_eq!(payload(&made)["number"], 1);
    let response = app
        .post("/cycles?team=AAA")
        .acting_as(&a.user)
        .json(json!({ "starts_at": "2026-08-17", "ends_at": "2026-08-28", "description": "Goal" }))
        .await;
    assert_eq!(response.status().as_u16(), 302);

    let rows = Cycle::query().order_by(Cycle::number).get().await?;
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].number, rows[1].number), (1, 2), "one numbering for both");
    assert_eq!((rows[0].name.as_str(), rows[1].name.as_str()), ("Cycle 1", "Cycle 2"));
    assert_eq!(rows[0].description, rows[1].description);
    assert_eq!(rows[0].starts_at.to_string(), "2026-08-03T00:00:00Z");
    Ok(())
}

#[laravel::test]
async fn a_team_that_used_the_last_number_has_none_left(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let dates = json!({ "team_key": "AAA", "starts_at": "2026-08-03", "ends_at": "2026-08-14" });
    let mut last = dates.clone();
    last["number"] = json!(4_294_967_295_u64);
    assert_eq!(call_tool(&app, &a.user, "cycles-create", last).await["isError"], false);
    let answer = call_tool(&app, &a.user, "cycles-create", dates).await;
    assert_eq!(error_text(&answer), "No cycle number is left for this team.");
    assert_eq!(Cycle::query().filter(Cycle::team_id.eq(a.team.id)).count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn an_initiative_made_by_the_tool_has_its_own_slug_and_never_a_completion_stamp(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let made = payload(
        &call_tool(
            &app,
            &a.user,
            "initiatives-create",
            json!({ "name": "Ship It", "state": "completed" }),
        )
        .await,
    );
    let slug = made["slug"].as_str().unwrap();
    assert!(
        slug.starts_with("ship-it-") && slug.len() == "ship-it-".len() + 6,
        "{slug}"
    );
    let row = Initiative::query()
        .filter(Initiative::slug.eq(slug))
        .first()
        .await?
        .unwrap();
    assert_eq!((row.state.as_str(), row.completed_at.is_none()), ("completed", true));
    assert_eq!(row.color, "#6366f1");
    Ok(())
}

// ---- bounds this port puts on lists PHP leaves open (recorded deviations) ----

#[laravel::test]
async fn cycles_list_and_cycles_get_are_bounded(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let limit = app::modules::cycles::mcp::MAX_CYCLES;
    let issue_limit = app::modules::cycles::mcp::MAX_ISSUES;
    for number in 1..=(limit + 1) {
        create!(Cycle::factory() {
            team: &a.team, number: number as u32, name: format!("C{number}"),
            starts_at: now() + (number as i64).days(), ends_at: now() + (number as i64 + 1).days(),
        })
        .await?;
    }
    let listed = payload(&call_tool(&app, &a.user, "cycles-list", json!({ "team_key": "AAA" })).await);
    assert_eq!(listed["count"], limit);
    assert_eq!(listed["cycles"].as_array().unwrap().len(), limit as usize);
    // The newest starts come first: the oldest one is the one left out.
    assert_eq!(listed["cycles"][0]["number"], limit + 1);

    let cycle = Cycle::query().filter(Cycle::number.eq(1_u32)).first().await?.unwrap();
    for n in 0..=issue_limit {
        Issue::factory()
            .in_team(&a.team, &a.states[2], &a.user)
            .create()
            .number(100 + n)
            .cycle_id(cycle.id)
            .await?;
    }
    let got = payload(&call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 1 })).await);
    assert_eq!(got["issues"].as_array().unwrap().len(), issue_limit as usize);
    assert_eq!(got["progress"]["total"], issue_limit);
    Ok(())
}

#[laravel::test]
async fn views_list_and_board_overview_are_bounded(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let views = app::modules::views::mcp::MAX_VIEWS;
    for n in 0..=views {
        create!(IssueView::factory() {
            workspace_id: a.workspace.id, owner_user_id: a.user.id, name: format!("V{n:04}"), scope: "workspace",
        })
        .await?;
    }
    let listed = payload(&call_tool(&app, &a.user, "views-list", json!({})).await);
    assert_eq!(listed["count"], views);
    assert_eq!(listed["views"][0]["name"], "V0000");

    let projects = app::modules::workspaces::mcp::MAX_PROJECTS;
    for n in 0..=projects {
        create!(Project::factory() { workspace: &a.workspace, name: format!("P{n:04}"), slug: format!("p-{n:04}") })
            .await?;
    }
    let body = overview(&app, &a.user, json!({})).await;
    assert_eq!(body["projects"].as_array().unwrap().len(), projects as usize);
    assert_eq!(body["projects"][0]["name"], "P0000");

    let teams = app::modules::workspaces::mcp::MAX_TEAMS;
    for n in 0..=teams {
        create!(Team::factory() { workspace: &a.workspace, name: format!("T{n:04}"), key: format!("K{n}") }).await?;
    }
    let body = overview(&app, &a.user, json!({})).await;
    assert_eq!(body["teams"].as_array().unwrap().len(), teams as usize);
    Ok(())
}
