//! The project tools (`projects-list`, `projects-get`, `projects-create`, `projects-update`,
//! `projects-add-milestone`) beyond what the PHP fixture pins (`mcp-calls-projects.json`, replayed
//! in `tests/mcp_tools.rs`): PHP's own tests of them (ProjectsGraphTest, ProjectsScrumGateTest, the
//! project case of PlanAttachmentTest, IssueMilestonesTest, the project part of WorkspaceScopingTest),
//! who may call them (decision D21), and where the tools and the web pages differ on purpose
//! (decisions D34 and D35).

mod support;

use app::models::User;
use app::modules::initiatives::models::{Initiative, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::plans::models::{PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectMember, ProjectMilestone, ProjectTeam};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};
use support::mcp::{call_tool, error_text, payload, text};
use support::{WsFixture, join, two_workspaces};

fn day(text: &str) -> Date {
    text.parse().unwrap()
}

/// `makePlannedProject`: a project created through the tool.
async fn planned_project(app: &Application, fix: &WsFixture, name: &str) -> laravel::Result<Project> {
    let answer = call_tool(
        app,
        &fix.user,
        "projects-create",
        json!({
            "name": name,
            "team_keys": [fix.team.key],
            "goal": "Deliver the graph.",
            "scope": "In: the graph. Out: everything else.",
            "plan_content": "plan body",
            "plan_format": "md",
        }),
    )
    .await;
    assert_eq!(answer["isError"], false, "{answer}");
    Ok(Project::query()
        .filter(Project::name.eq(name))
        .first()
        .await?
        .expect("the project was created"))
}

async fn get(app: &Application, fix: &WsFixture, slug: &str) -> Value {
    payload(&call_tool(app, &fix.user, "projects-get", json!({ "slug": slug })).await)
}

// ---- ported from PHP: ProjectsGraphTest ----

#[laravel::test]
async fn projects_get_returns_milestones_with_their_dates(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = planned_project(&app, &a, "Graph project").await?;
    let added = call_tool(
        &app,
        &a.user,
        "projects-add-milestone",
        json!({
            "project_slug": project.slug, "name": "Alpha cut",
            "description": "Feature complete", "target_date": "2026-09-30",
        }),
    )
    .await;
    assert_eq!(added["isError"], false, "{added}");

    let got = get(&app, &a, &project.slug).await;
    let milestone = &got["milestones"][0];
    assert_eq!(milestone["name"], "Alpha cut");
    assert_eq!(milestone["description"], "Feature complete");
    assert_eq!(milestone["target_date"], "2026-09-30");
    Ok(())
}

#[laravel::test]
async fn projects_get_returns_the_issue_breakdown_by_workflow_state(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = planned_project(&app, &a, "Graph project").await?;
    // Todo, Todo, Done, and an archived Done that the breakdown leaves out.
    for (number, state, archived) in [(10, 2, false), (11, 2, false), (12, 4, false), (13, 4, true)] {
        let mut draft = Issue::factory()
            .in_team(&a.team, &a.states[state], &a.user)
            .create()
            .number(number)
            .project_id(project.id);
        if archived {
            draft = draft.archived_at(laravel::now());
        }
        draft.await?;
    }

    let got = get(&app, &a, &project.slug).await;
    assert_eq!(
        got["issue_breakdown"],
        json!([
            { "state": "Todo", "type": "unstarted", "count": 2 },
            { "state": "Done", "type": "completed", "count": 1 },
        ])
    );
    assert_eq!(
        (got["total_issues"].clone(), got["completed_issues"].clone()),
        (json!(4), json!(2))
    );
    Ok(())
}

#[laravel::test]
async fn projects_get_reports_the_initiative_the_project_rolls_up_to(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let project = planned_project(&app, &a, "Graph project").await?;
    assert_eq!(get(&app, &a, &project.slug).await["initiative"], Value::Null);

    // Another workspace's initiative that holds the project (a corrupt link) is not this
    // workspace's: it is never shown, though it has the lowest id.
    let foreign = Initiative::factory()
        .create()
        .workspace_id(b.workspace.id)
        .name("Foreign")
        .slug("foreign")
        .await?;
    create!(InitiativeProject::factory() { initiative_id: foreign.id, project_id: project.id }).await?;
    assert_eq!(get(&app, &a, &project.slug).await["initiative"], Value::Null);

    let second = Initiative::factory()
        .create()
        .workspace_id(a.workspace.id)
        .name("Second")
        .slug("second")
        .await?;
    let first = Initiative::factory()
        .create()
        .workspace_id(a.workspace.id)
        .name("Retention push")
        .slug("retention-push")
        .state("active")
        .target_date(day("2026-12-31"))
        .await?;
    // The higher id is linked first: the lowest id still wins.
    create!(InitiativeProject::factory() { initiative_id: first.id.max(second.id), project_id: project.id }).await?;
    create!(InitiativeProject::factory() { initiative_id: first.id.min(second.id), project_id: project.id }).await?;
    let lowest = if first.id < second.id {
        "retention-push"
    } else {
        "second"
    };
    assert_eq!(get(&app, &a, &project.slug).await["initiative"]["slug"], lowest);

    let shown = &get(&app, &a, &project.slug).await["initiative"];
    assert_eq!(shown["url"], format!("/initiatives/{lowest}"));
    Ok(())
}

// ---- ported from PHP: ProjectsScrumGateTest ----

async fn create_with(app: &Application, fix: &WsFixture, mut extra: Value) -> Value {
    let arguments = extra.as_object_mut().unwrap();
    arguments.insert("team_keys".into(), json!([fix.team.key]));
    arguments.insert("plan_content".into(), json!("plan body"));
    arguments.insert("plan_format".into(), json!("md"));
    call_tool(app, &fix.user, "projects-create", extra).await
}

async fn named(name: &str) -> laravel::Result<Option<Project>> {
    Project::query().filter(Project::name.eq(name)).first().await
}

#[laravel::test]
async fn the_scrum_gate_names_every_missing_field(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    let none = create_with(&app, &a, json!({ "name": "No scrum" })).await;
    let message = error_text(&none);
    assert!(message.contains("`goal`") && message.contains("`scope`"), "{message}");
    assert!(
        message.ends_with("or pass skip_scrum=true to bypass the gate."),
        "{message}"
    );

    let goal_only = create_with(&app, &a, json!({ "name": "Half scrum", "goal": "Ship onboarding" })).await;
    let message = error_text(&goal_only);
    assert!(message.contains("`scope`") && !message.contains("`goal`"), "{message}");

    let blank = create_with(
        &app,
        &a,
        json!({ "name": "Blank goal", "goal": "   ", "scope": "In: the API. Out: the mobile client." }),
    )
    .await;
    assert!(error_text(&blank).contains("`goal`"));

    for name in ["No scrum", "Half scrum", "Blank goal"] {
        assert!(named(name).await?.is_none(), "{name} was created");
    }
    Ok(())
}

#[laravel::test]
async fn skip_scrum_creates_a_project_without_a_description(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let made = create_with(&app, &a, json!({ "name": "Skipped scrum", "skip_scrum": true })).await;
    assert_eq!(made["isError"], false, "{made}");
    assert_eq!(named("Skipped scrum").await?.unwrap().description, None);
    Ok(())
}

#[laravel::test]
async fn goal_and_scope_are_rendered_under_their_headings(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let full = create_with(
        &app,
        &a,
        json!({
            "name": "Full scrum", "description": "Existing context paragraph.",
            "goal": "Cut checkout drop-off from 40% to 15%.",
            "scope": "In: checkout funnel. Out: payment provider migration.",
        }),
    )
    .await;
    assert_eq!(full["isError"], false, "{full}");
    assert_eq!(
        named("Full scrum").await?.unwrap().description.as_deref(),
        Some(
            "Existing context paragraph.\n\n## Goal\n\nCut checkout drop-off from 40% to 15%.\n\n\
             ## Scope\n\nIn: checkout funnel. Out: payment provider migration."
        )
    );

    let only = create_with(
        &app,
        &a,
        json!({ "name": "Scrum only", "goal": "A measurable outcome.", "scope": "In: one thing. Out: everything else." }),
    )
    .await;
    assert_eq!(only["isError"], false, "{only}");
    assert_eq!(
        named("Scrum only").await?.unwrap().description.as_deref(),
        Some("## Goal\n\nA measurable outcome.\n\n## Scope\n\nIn: one thing. Out: everything else.")
    );
    Ok(())
}

// ---- ported from PHP: PlanAttachmentTest (the project case) ----

#[laravel::test]
async fn a_project_plan_keeps_its_format_and_libs_and_each_update_is_a_new_version(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let made = call_tool(
        &app,
        &a.user,
        "projects-create",
        json!({
            "name": "Rich project", "team_keys": ["AAA"], "plan_content": "<canvas id=\"c\"></canvas>",
            "plan_format": "html", "plan_libs": ["chart"], "skip_scrum": true,
        }),
    )
    .await;
    assert_eq!(made["isError"], false, "{made}");
    let project = named("Rich project").await?.unwrap();
    let plan = Plan::query()
        .filter(Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::planable_id.eq(project.id) & Plan::is_current.eq(true))
        .first()
        .await?
        .expect("a current plan");
    assert_eq!(
        (plan.format.as_str(), plan.libs.clone()),
        ("html", Some(json!(["chart"])))
    );

    let updated = call_tool(
        &app,
        &a.user,
        "projects-update",
        json!({ "slug": project.slug, "plan_content": "v2", "plan_format": "md" }),
    )
    .await;
    assert_eq!(updated["isError"], false, "{updated}");
    let plans = Plan::query()
        .filter(Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::planable_id.eq(project.id))
        .order_by(Plan::id)
        .get()
        .await?;
    assert_eq!(
        plans
            .iter()
            .map(|plan| (plan.version, plan.is_current))
            .collect::<Vec<_>>(),
        vec![(1, false), (2, true)]
    );
    let shown = get(&app, &a, &project.slug).await;
    assert_eq!(shown["plan_full_content"], "v2");
    assert_eq!(shown["plan"]["version"], 2);
    Ok(())
}

// ---- ported from PHP: IssueMilestonesTest ("reports per-milestone progress from projects-get") ----

#[laravel::test]
async fn projects_get_reports_per_milestone_progress_with_archived_issues_counted(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = planned_project(&app, &a, "Roadmap").await?;
    let alpha = create!(ProjectMilestone::factory() { project: &project, name: "Alpha", sort_order: 0_u32 }).await?;
    create!(ProjectMilestone::factory() { project: &project, name: "Beta", sort_order: 1_u32 }).await?;
    for (number, state) in [(10, 4), (11, 4), (12, 4), (13, 2)] {
        Issue::factory()
            .in_team(&a.team, &a.states[state], &a.user)
            .create()
            .number(number)
            .project_id(project.id)
            .project_milestone_id(alpha.id)
            .await?;
    }
    // Outside any milestone: counts for the project, not for Alpha.
    Issue::factory()
        .in_team(&a.team, &a.states[2], &a.user)
        .create()
        .number(14)
        .project_id(project.id)
        .await?;
    // PHP's `withCount` on the milestones does not leave archived issues out (the milestone page does).
    Issue::factory()
        .in_team(&a.team, &a.states[4], &a.user)
        .create()
        .number(15)
        .project_id(project.id)
        .project_milestone_id(alpha.id)
        .archived_at(laravel::now())
        .await?;

    let got = get(&app, &a, &project.slug).await;
    let rows: Vec<(String, u64, u64, u64)> = got["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap().to_owned(),
                row["total_issues"].as_u64().unwrap(),
                row["completed_issues"].as_u64().unwrap(),
                row["progress_percent"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(rows, vec![("Alpha".to_owned(), 5, 4, 80), ("Beta".to_owned(), 0, 0, 0)]);
    Ok(())
}

// ---- ported from PHP: WorkspaceScopingTest (the project tools) ----

#[laravel::test]
async fn an_unknown_or_foreign_workspace_slug_is_an_error_listing_the_slugs_the_caller_may_use(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let before = Project::query().count().await?;

    let unknown = call_tool(
        &app,
        &a.user,
        "projects-list",
        json!({ "workspace_slug": "does-not-exist" }),
    )
    .await;
    assert!(error_text(&unknown).contains("does-not-exist"));

    for (tool, arguments) in [
        ("projects-list", json!({})),
        ("projects-get", json!({ "slug": "x" })),
        ("projects-update", json!({ "slug": "x", "skip_plan": true })),
        ("projects-add-milestone", json!({ "project_slug": "x", "name": "m" })),
        (
            "projects-create",
            json!({ "name": "Cross workspace write", "team_keys": ["BBB"], "skip_scrum": true, "skip_plan": true }),
        ),
    ] {
        let mut arguments = arguments;
        arguments["workspace_slug"] = json!(b.workspace.slug);
        let answer = call_tool(&app, &a.user, tool, arguments).await;
        let message = error_text(&answer);
        assert!(message.contains("not a member"), "{tool}: {message}");
        assert!(
            message.contains(&format!("Available: {}", a.workspace.slug)),
            "{tool}: {message}"
        );
    }
    assert_eq!(Project::query().count().await?, before, "nothing was written");
    Ok(())
}

// ---- decision D21: every role writes ----

#[laravel::test]
async fn every_role_may_create_update_and_add_a_milestone(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    for role in ["owner", "admin", "member", "guest"] {
        let user = create!(User::factory() {}).await?;
        join(&a.workspace, &user, role).await?;
        let name = format!("By {role}");

        let made = call_tool(
            &app,
            &user,
            "projects-create",
            json!({ "name": name, "team_keys": ["AAA"], "skip_scrum": true, "skip_plan": true }),
        )
        .await;
        assert_eq!(made["isError"], false, "{role}: {made}");
        let slug = payload(&made)["slug"].as_str().unwrap().to_owned();

        let updated = call_tool(
            &app,
            &user,
            "projects-update",
            json!({ "slug": slug, "description": role, "skip_plan": true }),
        )
        .await;
        assert_eq!(updated["isError"], false, "{role}: {updated}");

        let added = call_tool(
            &app,
            &user,
            "projects-add-milestone",
            json!({ "project_slug": slug, "name": "Checkpoint" }),
        )
        .await;
        assert_eq!(added["isError"], false, "{role}: {added}");

        let stored = named(&name).await?.unwrap();
        assert_eq!(
            (stored.description.as_deref(), stored.creator_user_id),
            (Some(role), Some(user.id))
        );
    }
    Ok(())
}

// ---- where the tools and the web differ on purpose ----

#[laravel::test]
async fn the_tool_and_the_page_differ_where_php_does(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    // Creation: the page stamps `completed_at` for a project born completed, the tool never does.
    let page = app
        .post("/projects")
        .acting_as(&a.user)
        .json(json!({ "name": "Page done", "state": "completed" }))
        .await;
    assert_eq!(page.status().as_u16(), 302);
    let made = call_tool(
        &app,
        &a.user,
        "projects-create",
        json!({ "name": "Tool done", "team_keys": ["AAA"], "state": "completed", "skip_scrum": true, "skip_plan": true }),
    )
    .await;
    assert_eq!(made["isError"], false, "{made}");
    assert!(named("Page done").await?.unwrap().completed_at.is_some());
    assert!(named("Tool done").await?.unwrap().completed_at.is_none());

    // Update to canceled: the page keeps an existing stamp, the tool clears it.
    let stamp = "2026-01-10T08:00:00Z".parse().unwrap();
    for name in ["Kept", "Cleared"] {
        create!(Project::factory() {
            workspace: &a.workspace, name: name, slug: name.to_lowercase(), state: "completed", completed_at: stamp
        })
        .await?;
    }
    let patched = app
        .patch("/projects/kept")
        .acting_as(&a.user)
        .json(json!({ "state": "canceled" }))
        .await;
    assert_eq!(patched.status().as_u16(), 302);
    let cleared = call_tool(
        &app,
        &a.user,
        "projects-update",
        json!({ "slug": "cleared", "state": "canceled", "skip_plan": true }),
    )
    .await;
    assert_eq!(cleared["isError"], false, "{cleared}");
    assert_eq!(named("Kept").await?.unwrap().completed_at, Some(stamp));
    assert_eq!(named("Cleared").await?.unwrap().completed_at, None);

    // Slugs: the page's suffix is lower case, the tool's is mixed case and never probed.
    let mut mixed = false;
    for n in 0..30 {
        let answer = call_tool(
            &app,
            &a.user,
            "projects-create",
            json!({ "name": "Same name", "team_keys": ["AAA"], "skip_scrum": true, "skip_plan": true, "n": n }),
        )
        .await;
        let slug = payload(&answer)["slug"].as_str().unwrap().to_owned();
        let suffix = slug.strip_prefix("same-name-").unwrap_or_else(|| panic!("{slug}"));
        assert!(
            suffix.len() == 6 && suffix.chars().all(|c| c.is_ascii_alphanumeric()),
            "{slug}"
        );
        mixed |= suffix.chars().any(|c| c.is_ascii_uppercase());
    }
    assert!(mixed, "thirty mixed-case suffixes without one capital letter");
    let page_slug = Project::query()
        .filter(Project::name.eq("Page done"))
        .value(Project::slug)
        .await?
        .unwrap();
    let suffix = page_slug.strip_prefix("page-done-").unwrap();
    assert!(
        suffix.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
        "{page_slug}"
    );
    Ok(())
}

// ---- what the read tools show and cap ----

#[laravel::test]
async fn a_description_is_cut_at_4000_characters_and_a_big_plan_is_not_inlined(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let exact = create!(Project::factory() {
        workspace: &a.workspace, name: "Exact", slug: "exact", description: "é".repeat(4000)
    })
    .await?;
    let over = create!(Project::factory() {
        workspace: &a.workspace, name: "Over", slug: "over", description: "é".repeat(4001)
    })
    .await?;

    let got = get(&app, &a, &exact.slug).await;
    assert_eq!(
        (
            got["description_truncated"].clone(),
            got["description"].as_str().unwrap().chars().count()
        ),
        (json!(false), 4000)
    );
    let got = get(&app, &a, &over.slug).await;
    assert_eq!(got["description_truncated"], true);
    assert_eq!(got["description"], format!("{}\n\n…(truncated)", "é".repeat(4000)));

    for (project, size, inlined) in [(&exact, 200 * 1024, true), (&over, 200 * 1024 + 1, false)] {
        create!(Plan::factory() {
            planable_type: PROJECT_PLANABLE, planable_id: project.id, content: "p".repeat(size)
        })
        .await?;
        let got = get(&app, &a, &project.slug).await;
        assert_eq!(got["plan_full_content"].is_string(), inlined, "{size} bytes");
        assert_eq!(got["plan"]["content_preview"].as_str().unwrap().len(), 500);
    }
    Ok(())
}

#[laravel::test]
async fn people_who_left_the_workspace_are_not_shown_and_the_list_is_capped(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let leaver = create!(User::factory() { name: "Left Over" }).await?;
    let project = create!(Project::factory() {
        workspace: &a.workspace, name: "Led", slug: "led", lead_user_id: leaver.id
    })
    .await?;
    create!(ProjectMember::factory() { project_id: project.id, user_id: a.user.id, role: "lead" }).await?;
    let got = get(&app, &a, "led").await;
    assert_eq!(got["lead"], Value::Null);
    assert_eq!(got["members"].as_array().unwrap().len(), 1);
    let listed = payload(&call_tool(&app, &a.user, "projects-list", json!({})).await);
    assert_eq!(listed["projects"][0]["lead"], Value::Null);

    for n in 0..101 {
        create!(Project::factory() { workspace: &a.workspace, name: format!("P {n:03}"), slug: format!("p-{n:03}") })
            .await?;
    }
    let capped = payload(&call_tool(&app, &a.user, "projects-list", json!({ "limit": 100 })).await);
    assert_eq!(capped["count"], 100);
    let default = payload(&call_tool(&app, &a.user, "projects-list", json!({})).await);
    assert_eq!(default["count"], 50);
    assert!(
        text(&call_tool(&app, &a.user, "projects-list", json!({ "limit": 101 })).await)
            .contains("must not be greater than 100")
    );
    Ok(())
}

#[laravel::test]
async fn a_trashed_milestone_and_a_trashed_project_are_not_shown(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = planned_project(&app, &a, "Live").await?;
    let gone = create!(ProjectMilestone::factory() { project: &project, name: "Gone" }).await?;
    create!(ProjectMilestone::factory() { project: &project, name: "Kept" }).await?;
    ws.trash(&gone).await?;
    let names: Vec<String> = get(&app, &a, &project.slug).await["milestones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, vec!["Kept"]);

    let doomed = planned_project(&app, &a, "Doomed").await?;
    ws.trash(&doomed).await?;
    let listed = payload(&call_tool(&app, &a.user, "projects-list", json!({})).await);
    let slugs: Vec<&str> = listed["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["slug"].as_str().unwrap())
        .collect();
    assert_eq!(slugs, vec![project.slug.as_str()]);
    for (tool, arguments) in [
        ("projects-get", json!({ "slug": doomed.slug })),
        (
            "projects-update",
            json!({ "slug": doomed.slug, "name": "x", "skip_plan": true }),
        ),
        (
            "projects-add-milestone",
            json!({ "project_slug": doomed.slug, "name": "x" }),
        ),
    ] {
        let answer = call_tool(&app, &a.user, tool, arguments).await;
        assert_eq!(
            error_text(&answer),
            format!("Project '{}' not found.", doomed.slug),
            "{tool}"
        );
    }
    Ok(())
}

// ---- Fix round 1 ----

fn many_keys(real: &str, total: usize) -> Value {
    let mut keys: Vec<String> = (1..total).map(|n| format!("NOPE{n}")).collect();
    keys.push(real.to_owned());
    json!(keys)
}

/// Decision (deviation): PHP has no cap on `team_keys`; the tool takes at most 100, so the `IN` list
/// stays far below MySQL's placeholder limit and a caller cannot ask for work sized by the array.
#[laravel::test]
async fn team_keys_are_capped_at_100_and_deduplicated_in_linear_time(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let quiet =
        |name: &str, keys: Value| json!({ "name": name, "team_keys": keys, "skip_scrum": true, "skip_plan": true });

    let at_the_cap = call_tool(
        &app,
        &a.user,
        "projects-create",
        quiet("At the cap", many_keys("AAA", 100)),
    )
    .await;
    assert_eq!(at_the_cap["isError"], false, "{at_the_cap}");
    assert!(named("At the cap").await?.is_some());

    let before = Project::query().count().await?;
    let over = call_tool(
        &app,
        &a.user,
        "projects-create",
        quiet("Over the cap", many_keys("AAA", 101)),
    )
    .await;
    assert_eq!(
        error_text(&over),
        "The team keys field must not have more than 100 items."
    );
    assert_eq!(Project::query().count().await?, before, "nothing was written");

    // 100 copies of one key are one team.
    let repeated = call_tool(
        &app,
        &a.user,
        "projects-create",
        quiet("Repeated", json!(vec!["aaa"; 100])),
    )
    .await;
    assert_eq!(repeated["isError"], false, "{repeated}");
    let links = ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(named("Repeated").await?.unwrap().id))
        .count()
        .await?;
    assert_eq!(links, 1);

    // A JSON object counts by its entries, as an array does.
    let object: serde_json::Map<String, Value> = (0..101).map(|n| (format!("k{n}"), json!("AAA"))).collect();
    let refused = call_tool(&app, &a.user, "projects-create", quiet("Object", Value::Object(object))).await;
    assert_eq!(
        error_text(&refused),
        "The team keys field must not have more than 100 items."
    );
    Ok(())
}

/// Decision D31, where PHP's order cannot be matched (PHP accepts the null and fails at the save, after
/// the project lookup): the null is a validation error that joins the others in rule order.
#[laravel::test]
async fn a_null_state_or_color_is_reported_with_the_other_validation_errors_in_rule_order(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = planned_project(&app, &a, "Nulls").await?;
    let update = async |arguments: Value| {
        let mut arguments = arguments;
        arguments["slug"] = json!(project.slug);
        arguments["skip_plan"] = json!(true);
        call_tool(&app, &a.user, "projects-update", arguments).await
    };

    assert_eq!(
        error_text(&update(json!({ "state": null })).await),
        "The state field is required."
    );
    assert_eq!(
        error_text(&update(json!({ "color": null })).await),
        "The color field is required."
    );
    assert_eq!(
        error_text(&update(json!({ "color": null, "state": null })).await),
        "The state field is required. The color field is required."
    );
    // Together with other rules' messages, in the order of the rules (name, state, color, icon).
    assert_eq!(
        error_text(&update(json!({ "name": "", "icon": "i".repeat(65), "color": null, "state": null })).await),
        "The name field is required. The state field is required. The color field is required. \
         The icon field must not be greater than 64 characters."
    );
    // Before the lookup, as every validation error: an unknown slug does not hide it.
    let unknown = call_tool(
        &app,
        &a.user,
        "projects-update",
        json!({ "slug": "nope", "state": null, "skip_plan": true }),
    )
    .await;
    assert_eq!(error_text(&unknown), "The state field is required.");
    // A blank string is not null: the colour is kept blank as PHP keeps it.
    let blank = update(json!({ "color": "" })).await;
    assert_eq!(blank["isError"], false, "{blank}");
    Ok(())
}
