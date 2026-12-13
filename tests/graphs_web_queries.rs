//! What the graph web routes send to the database, with the process-wide statement hooks (one
//! test, one binary): `/map`, `/graphs/map` (whole, by project, by milestone), the three owner
//! lists, a drawn graph and the impact send as many statements for a world of 3 issue graphs as
//! for one of 30 (each with its own file, class and function, and a call into a shared service).

mod support;

use std::sync::Mutex;

use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call_tool, payload};
use support::{WsFixture, two_workspaces};

static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn take() -> Vec<String> {
    std::mem::take(&mut *STATEMENTS.lock().unwrap())
}

fn reference(id: &str, file: &str, class: &str, function: &str, change: &str) -> Value {
    json!({
        "id": id, "file": file, "context": "backend", "role": "service", "change": change,
        "namespace": "App\\Count", "class": class, "class_type": "class",
        "description": "d", "purpose": "p", "summary": "s",
        "functions": [{ "name": function, "signature": format!("{function}(): void"), "visibility": "public", "summary": "s" }],
    })
}

async fn attach(
    app: &Application,
    fixture: &WsFixture,
    owner_type: &str,
    owner: &str,
    title: &str,
    references: Vec<Value>,
    edges: Value,
) -> u64 {
    let answer = call_tool(
        app,
        &fixture.user,
        "graphs-attach",
        json!({
            "owner_type": owner_type, "owner": owner, "title": title, "summary": "s", "stage": "planned",
            "repo": "acme", "ref": "main", "references": references, "edges": edges,
        }),
    )
    .await;
    assert_eq!(answer["isError"], false, "{answer}");
    payload(&answer)["id"].as_u64().unwrap()
}

struct World {
    project: Project,
    milestone: ProjectMilestone,
    issue: Issue,
    planned: u64,
}

/// Project `counted` with milestone `M`; `n` issues in it (milestone `M`), each with a graph that
/// calls the shared `Service::run`; a project graph and a milestone graph; the planned graph (on the
/// project) modifies `Service::run`, so the impact reaches every caller.
async fn world(app: &Application, fixture: &WsFixture, n: u64) -> laravel::Result<World> {
    let project =
        create!(Project::factory() { workspace: &fixture.workspace, name: "Counted", slug: "counted" }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project, name: "M", sort_order: 0_u32 }).await?;
    let service = || reference("svc", "app/Service.php", "Service", "run", "read");
    let mut first = None;
    for i in 0..n {
        let number = 10 + i;
        let issue = Issue::factory()
            .in_team(&fixture.team, &fixture.states[2], &fixture.user)
            .create()
            .number(number)
            .title(format!("Issue {number}"))
            .project_id(project.id)
            .project_milestone_id(milestone.id)
            .await?;
        first.get_or_insert(issue);
        attach(
            app,
            fixture,
            "issue",
            &format!("{}-{number}", fixture.team.key),
            &format!("Caller {i:02}"),
            vec![
                service(),
                reference(
                    "caller",
                    &format!("app/Caller{i:02}.php"),
                    &format!("Caller{i:02}"),
                    "go",
                    "read",
                ),
            ],
            json!([{ "from": "caller#go", "to": "svc#run", "relation": "calls" }]),
        )
        .await;
    }
    attach(
        app,
        fixture,
        "milestone",
        &milestone.id.to_string(),
        "Milestone graph",
        vec![service()],
        json!([]),
    )
    .await;
    let planned = attach(
        app,
        fixture,
        "project",
        "counted",
        "Planned",
        vec![reference("svc", "app/Service.php", "Service", "run", "modified")],
        json!([]),
    )
    .await;
    Ok(World {
        project,
        milestone,
        issue: first.expect("at least one issue"),
        planned,
    })
}

async fn count(app: &Application, fixture: &WsFixture, uri: &str, inertia: bool) -> usize {
    take();
    let request = app.get(uri).acting_as(&fixture.user);
    let response = if inertia {
        request.header("x-inertia", "true").await
    } else {
        request.header("accept", "application/json").await
    };
    assert_eq!(response.status().as_u16(), 200, "{uri}: {}", response.text());
    take().len()
}

#[laravel::test]
async fn the_web_routes_send_a_fixed_number_of_statements(app: Application) -> laravel::Result<()> {
    let (small, big) = two_workspaces(&app).await?;
    let small_world = world(&app, &small, 3).await?;
    let big_world = world(&app, &big, 30).await?;
    db::manager().before_executing(|query| {
        STATEMENTS.lock().unwrap().push(query.sql.to_lowercase());
        Ok(())
    });

    let uris = |world: &World| -> Vec<(&'static str, String, bool)> {
        vec![
            ("the map page", "/map?project=counted".to_owned(), true),
            ("the whole map", "/graphs/map".to_owned(), false),
            ("the map of a project", "/graphs/map?project=counted".to_owned(), false),
            (
                "the map of a milestone",
                format!("/graphs/map?milestone={}", world.milestone.id),
                false,
            ),
            (
                "a project's graphs",
                format!("/graphs/owners/project/{}", world.project.id),
                false,
            ),
            (
                "a milestone's graphs",
                format!("/graphs/owners/milestone/{}", world.milestone.id),
                false,
            ),
            (
                "an issue's graphs",
                format!("/graphs/owners/issue/{}", world.issue.id),
                false,
            ),
            ("a drawn graph", format!("/graphs/{}", world.planned), false),
            ("the impact", format!("/graphs/{}/impact?depth=3", world.planned), false),
        ]
    };
    let mut counts = Vec::new();
    for ((name, small_uri, inertia), (_, big_uri, _)) in uris(&small_world).into_iter().zip(uris(&big_world)) {
        let at_3 = count(&app, &small, &small_uri, inertia).await;
        let at_30 = count(&app, &big, &big_uri, inertia).await;
        assert_eq!(at_3, at_30, "{name}: {at_3} statements at 3 graphs, {at_30} at 30");
        counts.push((name, at_3));
    }
    assert_eq!(
        counts,
        [
            ("the map page", 10),
            ("the whole map", 7),
            ("the map of a project", 8),
            ("the map of a milestone", 8),
            ("a project's graphs", 11),
            ("a milestone's graphs", 11),
            ("an issue's graphs", 8),
            ("a drawn graph", 8),
            ("the impact", 22),
        ]
    );
    Ok(())
}
