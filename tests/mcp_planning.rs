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
    assert_eq!((rows[0].name.as_str(), rows[1].name.as_str()), ("Sprint 1", "Sprint 2"));
    assert_eq!(rows[0].description, rows[1].description);
    assert_eq!(rows[0].starts_at.to_string(), "2026-08-03T00:00:00Z");
    Ok(())
}

/// Final security review M4: the tool refuses a day a MySQL `timestamp` cannot hold, with the web
/// route's rule and text (`cycles::write::in_range`, 1970-01-02 to 2038-01-19), instead of letting the
/// insert fail (`-32603`, as PHP) or, on a server without strict mode, store a zero date.
#[laravel::test]
async fn the_tool_refuses_the_days_the_web_route_refuses(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let create = |starts_at: &str, ends_at: &str| {
        call_tool(
            &app,
            &a.user,
            "cycles-create",
            json!({ "team_key": "AAA", "starts_at": starts_at, "ends_at": ends_at }),
        )
    };
    let refused = [
        ("1960-01-01", "2026-01-01", "The starts at field must be a valid date."),
        (
            "1970-01-01T23:59:59Z",
            "2026-01-01",
            "The starts at field must be a valid date.",
        ),
        ("2026-01-01", "2038-01-20", "The ends at field must be a valid date."),
        (
            "2026-01-01",
            "9999-12-31 10:00:00",
            "The ends at field must be a valid date.",
        ),
    ];
    for (starts_at, ends_at, message) in refused {
        let answer = create(starts_at, ends_at).await;
        assert_eq!(error_text(&answer), message, "{starts_at} {ends_at}");
    }
    assert_eq!(Cycle::query().count().await?, 0, "nothing written");

    // The last day by the web's rule; a time past 03:14:07 UTC on it is still MySQL's refusal
    // (`-32603`), as in PHP: the rule is by day, as the web route's.
    let answer = create("1970-01-02", "2038-01-19T03:00:00Z").await;
    assert_eq!(answer["isError"], false, "{answer}");
    assert_eq!(Cycle::query().count().await?, 1);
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
    assert_eq!(row.color, app::palette::ENTITY);
    Ok(())
}

// ---- bounds this port puts on lists PHP leaves open (recorded deviations) ----
//
// Every list stops at its bound, the totals are exact whatever the bound cuts, and a list that was cut
// says so with `truncated: true` (a key PHP's answers do not have, absent from every answer that was not cut).
// Each bound is tested at the bound (nothing cut) and one past it.

use app::modules::cycles::mcp::{MAX_CYCLES, MAX_ISSUES};
use app::modules::views::mcp::MAX_VIEWS;
use app::modules::workspaces::mcp::{MAX_PROJECTS, MAX_STATES, MAX_TEAMS, MAX_WORKSPACES};

#[laravel::test]
async fn cycles_list_stops_at_its_bound_and_counts_every_cycle(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    for number in 1..=MAX_CYCLES {
        create!(Cycle::factory() {
            team: &a.team, number: number as u32, name: format!("C{number}"),
            starts_at: now() + (number as i64).days(), ends_at: now() + (number as i64 + 1).days(),
        })
        .await?;
    }
    let at_the_bound = payload(&call_tool(&app, &a.user, "cycles-list", json!({ "team_key": "AAA" })).await);
    assert_eq!(at_the_bound["count"], MAX_CYCLES);
    assert_eq!(at_the_bound["cycles"].as_array().unwrap().len(), MAX_CYCLES as usize);
    assert!(at_the_bound.get("truncated").is_none(), "nothing was cut");

    let extra = MAX_CYCLES + 1;
    create!(Cycle::factory() {
        team: &a.team, number: extra as u32, name: "Last",
        starts_at: now() + (extra as i64).days(), ends_at: now() + (extra as i64 + 1).days(),
    })
    .await?;
    let past = payload(&call_tool(&app, &a.user, "cycles-list", json!({ "team_key": "AAA" })).await);
    assert_eq!(past["count"], extra, "the number of cycles, not the length of the list");
    assert_eq!(past["cycles"].as_array().unwrap().len(), MAX_CYCLES as usize);
    assert_eq!(past["cycles"][0]["number"], extra, "the newest starts first");
    assert_eq!(past["truncated"], true);
    assert_eq!(keys(&past), ["team_key", "count", "cycles", "truncated"]);
    // A view that matches few cycles is not cut: `upcoming` matches them all here, `current` none.
    let current = payload(
        &call_tool(
            &app,
            &a.user,
            "cycles-list",
            json!({ "team_key": "AAA", "view": "current" }),
        )
        .await,
    );
    assert_eq!(current["count"], 0);
    assert!(current.get("truncated").is_none());
    Ok(())
}

#[laravel::test]
async fn cycles_get_counts_every_issue_and_lists_the_first_ones(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let cycle = cycle_of(&a, 1, now() - 1.days(), now() + 1.days()).await?;
    let other = create!(User::factory() { name: "Other Person" }).await?;
    join(&a.workspace, &other, "member").await?;
    for n in 0..MAX_ISSUES {
        Issue::factory()
            .in_team(&a.team, &a.states[2], &a.user)
            .create()
            .number(100 + n)
            .cycle_id(cycle.id)
            .await?;
    }
    let at_the_bound =
        payload(&call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 1 })).await);
    assert_eq!(at_the_bound["issues"].as_array().unwrap().len(), MAX_ISSUES as usize);
    assert!(at_the_bound.get("issues_truncated").is_none(), "nothing was cut");

    // One more, the last in the list's order, done and assigned to someone else.
    Issue::factory()
        .in_team(&a.team, &a.states[4], &a.user)
        .create()
        .number(100 + MAX_ISSUES)
        .cycle_id(cycle.id)
        .assignee_user_id(other.id)
        .sort_order(1_u64)
        .await?;
    let past = payload(&call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 1 })).await);
    assert_eq!(past["issues"].as_array().unwrap().len(), MAX_ISSUES as usize);
    assert_eq!(past["issues_truncated"], true);
    let order = keys(&past);
    let at = order.iter().position(|key| key == "issues").unwrap();
    assert_eq!(order[at + 1], "issues_truncated", "next to the list: {order:?}");
    // The totals are those of every issue, not of the list.
    assert_eq!(
        past["progress"],
        json!({ "total": MAX_ISSUES + 1, "started": 0, "completed": 1, "percent": 0 })
    );
    assert_eq!(
        past["assignees"],
        json!([
            { "name": "Unassigned", "total": MAX_ISSUES, "completed": 0 },
            { "name": "Other Person", "total": 1, "completed": 1 },
        ])
    );
    assert!(
        !text(&call_tool(&app, &a.user, "cycles-get", json!({ "team_key": "AAA", "number": 1 })).await)
            .contains("Other Person\",\"estimate")
    );
    Ok(())
}

#[laravel::test]
async fn views_list_stops_at_its_bound_and_counts_every_view(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    for n in 0..MAX_VIEWS {
        create!(IssueView::factory() {
            workspace_id: a.workspace.id, owner_user_id: a.user.id, name: format!("V{n:04}"), scope: "workspace",
        })
        .await?;
    }
    let at_the_bound = payload(&call_tool(&app, &a.user, "views-list", json!({})).await);
    assert_eq!(at_the_bound["count"], MAX_VIEWS);
    assert!(at_the_bound.get("truncated").is_none());

    create!(IssueView::factory() {
        workspace_id: a.workspace.id, owner_user_id: a.user.id, name: "V9999", scope: "workspace",
    })
    .await?;
    let past = payload(&call_tool(&app, &a.user, "views-list", json!({})).await);
    assert_eq!(past["count"], MAX_VIEWS + 1);
    assert_eq!(past["views"].as_array().unwrap().len(), MAX_VIEWS as usize);
    assert_eq!(past["views"][0]["name"], "V0000");
    assert_eq!(past["truncated"], true);
    Ok(())
}

#[laravel::test]
async fn board_overview_cuts_its_lists_at_the_bounds_and_says_so(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    // Teams: the fixture has one.
    for n in 1..MAX_TEAMS {
        create!(Team::factory() { workspace: &a.workspace, name: format!("T{n:04}"), key: format!("K{n}") }).await?;
    }
    for n in 0..MAX_PROJECTS {
        create!(Project::factory() { workspace: &a.workspace, name: format!("P{n:04}"), slug: format!("p-{n:04}") })
            .await?;
    }
    let at_the_bound = overview(&app, &a.user, json!({})).await;
    assert_eq!(at_the_bound["teams"].as_array().unwrap().len(), MAX_TEAMS as usize);
    assert_eq!(
        at_the_bound["projects"].as_array().unwrap().len(),
        MAX_PROJECTS as usize
    );
    for key in ["teams_truncated", "projects_truncated", "workspaces_truncated"] {
        assert!(at_the_bound.get(key).is_none(), "{key}: nothing was cut");
    }

    create!(Team::factory() { workspace: &a.workspace, name: "T9999", key: "LAST" }).await?;
    create!(Project::factory() { workspace: &a.workspace, name: "P9999", slug: "p-9999" }).await?;
    let past = overview(&app, &a.user, json!({})).await;
    assert_eq!(past["teams"].as_array().unwrap().len(), MAX_TEAMS as usize);
    assert_eq!(past["projects"].as_array().unwrap().len(), MAX_PROJECTS as usize);
    assert_eq!(past["projects"][0]["name"], "P0000");
    assert_eq!(
        (past["teams_truncated"].clone(), past["projects_truncated"].clone()),
        (json!(true), json!(true))
    );
    assert!(past.get("workspaces_truncated").is_none());
    Ok(())
}

#[laravel::test]
async fn board_overview_cuts_a_teams_states_at_the_bound(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    // The fixture team has 6 states: up to the bound, then one past it.
    for n in 6..MAX_STATES {
        create!(WorkflowState::factory() { team: &a.team, name: format!("S{n}"), kind: "unstarted", position: n as u16 }).await?;
    }
    let at_the_bound = overview(&app, &a.user, json!({})).await;
    assert_eq!(
        at_the_bound["teams"][0]["states"].as_array().unwrap().len(),
        MAX_STATES as usize
    );
    assert!(at_the_bound["teams"][0].get("states_truncated").is_none());

    create!(WorkflowState::factory() { team: &a.team, name: "Past", kind: "unstarted", position: 999_u16 }).await?;
    let past = overview(&app, &a.user, json!({})).await;
    assert_eq!(
        past["teams"][0]["states"].as_array().unwrap().len(),
        MAX_STATES as usize
    );
    assert_eq!(past["teams"][0]["states_truncated"], true);
    assert_eq!(
        keys(&past["teams"][0]),
        [
            "id",
            "key",
            "name",
            "color",
            "icon",
            "states",
            "active_cycle",
            "states_truncated"
        ]
    );
    Ok(())
}

#[laravel::test]
async fn board_overview_cuts_the_callers_workspaces_at_the_bound_and_keeps_the_active_one(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let caller = create!(User::factory() {}).await?;
    // Named so that the active workspace sorts last by name.
    let active =
        create!(app::modules::workspaces::models::Workspace::factory() { owner: &caller, name: "ZZZ active" }).await?;
    join(&active, &caller, "owner").await?;
    for n in 1..MAX_WORKSPACES {
        let other = create!(app::modules::workspaces::models::Workspace::factory() { owner: &caller, name: format!("W{n:04}") }).await?;
        join(&other, &caller, "owner").await?;
    }
    let at_the_bound = overview(&app, &caller, json!({ "workspace_slug": active.slug })).await;
    assert_eq!(at_the_bound["workspaces"].as_array().unwrap().len(), MAX_WORKSPACES);
    assert!(at_the_bound.get("workspaces_truncated").is_none());

    let one_more =
        create!(app::modules::workspaces::models::Workspace::factory() { owner: &caller, name: "A first" }).await?;
    join(&one_more, &caller, "owner").await?;
    let past = overview(&app, &caller, json!({ "workspace_slug": active.slug })).await;
    assert_eq!(past["workspaces"].as_array().unwrap().len(), MAX_WORKSPACES);
    assert_eq!(past["workspaces_truncated"], true);
    let active_rows: Vec<&Value> = past["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["is_active"] == true)
        .collect();
    assert_eq!(
        active_rows.len(),
        1,
        "the active workspace is listed even past the bound"
    );
    let _ = a;
    Ok(())
}

// ---- review I1: each team's active cycle does not depend on the other teams' cycles ----

#[laravel::test]
async fn board_overview_shows_every_teams_active_cycle_whatever_the_others_have(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let busy = create!(Team::factory() { workspace: &a.workspace, name: "Busy", key: "BUSY" }).await?;
    // More open cycles than any fixed read could hold, all newer than the other team's current one.
    for number in 1..=1005_u32 {
        create!(Cycle::factory() {
            team: &busy, number: number, name: format!("Open {number}"),
            starts_at: now() - 1.hours(), ends_at: now() + 5.days(),
        })
        .await?;
    }
    cycle_of(&a, 1, now() - 10.days(), now() + 10.days()).await?;
    cycle_of(&a, 2, now() - 20.days(), now() - 11.days()).await?;

    let body = overview(&app, &a.user, json!({})).await;
    let by_key = |key: &str| {
        body["teams"]
            .as_array()
            .unwrap()
            .iter()
            .find(|team| team["key"] == key)
            .unwrap()
            .clone()
    };
    assert_eq!(
        by_key("AAA")["active_cycle"]["number"],
        1,
        "the older team's only current cycle is shown"
    );
    // The latest start wins.
    assert_eq!(by_key("BUSY")["active_cycle"]["number"], 1005);
    Ok(())
}
