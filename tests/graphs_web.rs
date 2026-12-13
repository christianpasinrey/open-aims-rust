//! Task 4.6: the graph web routes (`GET /map`, `/graphs/map`, `/graphs/owners/{type}/{id}`,
//! `/graphs/{graph}`, `/graphs/{graph}/impact`): the replay of `graphs-web.json` and
//! `inertia-graphs-map.json` (section `tools/reference/sections/p4-6-web.php`), the ports of PHP's
//! `GraphApiTest` (9), `MapPageTest` (2) and the two web cases of `GraphImpactTest`, the owner
//! list's cap (D69) and the role matrix (D75). Statement counts: `tests/graphs_web_queries.rs`;
//! leaks: `tests/leaks.rs`, block `phase_4_task_6`.

mod support;

use app::modules::projects::models::{Project, ProjectMilestone};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::graphs_web::{
    GRAPHS_MAP_PAGES_FILE, GRAPHS_WEB_FILE, WebWorld, keyed, web_setup, web_swap_text, web_uri, web_world,
};
use support::mcp::{call_tool, fixture, keys, normalize, payload};
use support::normalize::{differences_between, normalize as normalize_ids};
use support::{WsFixture, join, two_workspaces};

/// The Inertia `name` prop is the app name; the PHP fixtures were captured with `APP_NAME=Dermolinear`.
fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

// ---- requests -----------------------------------------------------------------------------

async fn get(app: &Application, user: &app::models::User, mode: &str, uri: &str) -> TestResponse {
    let request = app.get(uri).acting_as(user).from("/map");
    match mode {
        "json" => request.header("accept", "application/json").await,
        "inertia" => {
            request
                .header("x-inertia", "true")
                .header("accept", "text/html, application/xhtml+xml")
                .await
        }
        "plain" => request.header("accept", "text/html, application/xhtml+xml").await,
        other => panic!("no mode {other}"),
    }
}

fn path_of(location: &str) -> String {
    match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/".to_owned(), |at| rest[at..].to_owned()),
        None => location.to_owned(),
    }
}

/// Where the port answers otherwise on purpose: the status and the message it gives instead.
fn deviation(name: &str) -> Option<(u16, &'static str)> {
    match name {
        // D66: a milestone of a trashed project is not found (PHP's `GraphScope` finds it).
        "map_milestone_of_a_trashed_project" => Some((404, "Milestone <milestone:old/Ancient> not found.")),
        // D81: an id past `u64` names no row, the route's own not found (PHP: a `TypeError`, `500`).
        "owner_id_21_digits" => Some((404, "Owner not found.")),
        "show_id_21_digits" | "impact_id_21_digits" => Some((404, "Graph not found.")),
        _ => None,
    }
}

/// The router's own `404` (PHP: `whereIn`/`whereNumber` constraints; the port checks them in the
/// handler): the status is compared, the message is the framework's.
fn router_not_found(name: &str) -> bool {
    matches!(
        name,
        "owner_unknown_type"
            | "owner_id_with_a_plus"
            | "owner_id_letters"
            | "show_id_with_a_plus"
            | "show_id_letters"
            | "impact_id_letters"
    )
}

// ---- the replay ---------------------------------------------------------------------------

#[laravel::test(app = app_named_like_php)]
async fn the_routes_answer_like_php(app: Application) -> laravel::Result<()> {
    let recorded = fixture(GRAPHS_WEB_FILE);
    let world = Box::pin(web_world(&app)).await?;
    let graphs = Box::pin(web_setup(&app, &world, recorded["setup"].as_array().unwrap())).await?;
    app.travel_to("2026-01-15T13:00:00Z".parse::<laravel::time::Timestamp>().unwrap());
    let mut failures = Vec::new();
    for case in recorded["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let uri = web_uri(&world, &graphs, case["uri"].as_str().unwrap()).await?;
        let user = world.user(case["as"].as_str().unwrap());
        let response = get(&app, user, case["mode"].as_str().unwrap(), &uri).await;
        let status = response.status().as_u16();
        if let Some((expected_status, message)) = deviation(name) {
            let said = web_swap_text(&world, &graphs, response.json()["message"].as_str().unwrap_or_default());
            if status != expected_status || said != message {
                failures.push(format!(
                    "{name}: the documented deviation, got {status} {}",
                    response.text()
                ));
            }
            continue;
        }
        if u64::from(status) != case["status"].as_u64().unwrap() {
            failures.push(format!(
                "{name}: status {status}, PHP {}: {}",
                case["status"],
                response.text()
            ));
            continue;
        }
        if router_not_found(name) {
            continue;
        }
        if let Some(location) = case.get("location") {
            let actual = web_swap_text(
                &world,
                &graphs,
                &path_of(response.header("location").unwrap_or_default()),
            );
            if actual != path_of(location.as_str().unwrap()) {
                failures.push(format!("{name}: redirects to {actual}, PHP {location}"));
            }
            let errors = response
                .session("errors")
                .map_or(Value::Null, |bags| bags["default"].clone());
            let expected = case.get("errors").cloned().unwrap_or(Value::Null);
            if serde_json::to_string(&errors).unwrap() != serde_json::to_string(&expected).unwrap() {
                failures.push(format!("{name}: flashed errors {errors}, PHP {expected}"));
            }
            continue;
        }
        let mut body = response.json();
        if status == 200 {
            body = keyed(body).await?;
        } else {
            body = json!({ "message": body["message"], "errors": body.get("errors") });
            if body["errors"].is_null() {
                body.as_object_mut().unwrap().remove("errors");
            }
        }
        let text = web_swap_text(&world, &graphs, &serde_json::to_string(&body).unwrap());
        let body = normalize(&serde_json::from_str(&text).unwrap(), "graph");
        let expected = &case["body"];
        if &body != expected || serde_json::to_string(&body).unwrap() != serde_json::to_string(expected).unwrap() {
            let mut differences = Vec::new();
            differences_between(name, &body, expected, &mut differences);
            if differences.is_empty() {
                differences.push(format!("{name}: key order {:?} vs {:?}", keys(&body), keys(expected)));
            }
            failures.push(differences.into_iter().take(5).collect::<Vec<_>>().join("\n"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    Ok(())
}

/// The page as `{component, props, url}` without `head`, with `filters.milestone` and the URL's
/// `milestone=` named by the milestone, normalised as the dump does; query parameters sorted
/// (Symfony sorts them).
async fn page(app: &Application, world: &WebWorld, graphs: &[(String, u64)], who: &str, uri: &str) -> Value {
    let response = get(app, world.user(who), "inertia", uri).await;
    response.assert_ok();
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    let mut document = json!({ "component": page.component, "props": props, "url": page.url });
    if let Some(id) = document["props"]["filters"]["milestone"].as_u64() {
        let label = &world.world.milestones.iter().find(|(_, known)| *known == id).unwrap().0;
        document["props"]["filters"]["milestone"] = json!(format!("<milestone:{label}>"));
    }
    let text = web_swap_text(world, graphs, &serde_json::to_string(&document).unwrap());
    let mut document = normalize_ids(&serde_json::from_str(&text).unwrap());
    document["url"] = json!(sorted_query(document["url"].as_str().unwrap()));
    document
}

fn sorted_query(url: &str) -> String {
    let url = url.replace("%2B", "+").replace("%20", " ");
    match url.split_once('?') {
        Some((path, query)) => {
            let mut pairs: Vec<&str> = query.split('&').collect();
            pairs.sort_unstable();
            format!("{path}?{}", pairs.join("&"))
        }
        None => url,
    }
}

#[laravel::test(app = app_named_like_php)]
async fn the_map_page_renders_like_php(app: Application) -> laravel::Result<()> {
    let recorded = fixture(GRAPHS_WEB_FILE);
    let world = Box::pin(web_world(&app)).await?;
    let graphs = Box::pin(web_setup(&app, &world, recorded["setup"].as_array().unwrap())).await?;
    app.travel_to("2026-01-15T13:00:00Z".parse::<laravel::time::Timestamp>().unwrap());
    for case in fixture(GRAPHS_MAP_PAGES_FILE).as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let uri = web_uri(&world, &graphs, case["uri"].as_str().unwrap()).await?;
        let actual = page(&app, &world, &graphs, case["as"].as_str().unwrap(), &uri).await;
        let mut expected = case["page"].clone();
        expected["url"] = json!(sorted_query(expected["url"].as_str().unwrap()));
        let mut differences = Vec::new();
        differences_between(name, &actual, &expected, &mut differences);
        assert!(differences.is_empty(), "{}", differences.join("\n"));
        assert_eq!(actual, expected, "{name}");
    }
    Ok(())
}

// ---- PHP's helpers (`GraphApiTest`) ------------------------------------------------------

/// PHP's `apiReference`.
fn api_reference(id: &str, file: &str, context: &str, class: Option<&str>, functions: &[&str]) -> Value {
    let mut reference = json!({
        "id": id,
        "file": file,
        "context": context,
        "role": if context == "frontend" { "component" } else { "service" },
        "change": "modified",
        "description": format!("About {id}"),
        "purpose": format!("Why {id}"),
        "summary": format!("Change to {id}"),
        "functions": functions.iter().map(|name| json!({
            "name": name, "signature": format!("{name}(): void"), "visibility": "public", "summary": format!("Runs {name}"),
        })).collect::<Vec<_>>(),
    });
    if let Some(class) = class {
        reference["namespace"] = json!("App\\Services");
        reference["class"] = json!(class);
        reference["class_type"] = json!("class");
    }
    reference
}

/// PHP's `apiGraph`.
fn api_graph(title: &str, references: Vec<Value>, edges: Value) -> Value {
    json!({
        "title": title, "summary": format!("Summary of {title}"), "stage": "implemented", "repo": "open-aims",
        "ref": "main", "references": references, "resources": [], "edges": edges,
    })
}

/// PHP's `billingGraph`: a billing service called from a frontend page.
fn billing_graph(title: &str) -> Value {
    api_graph(
        title,
        vec![
            api_reference(
                "svc",
                "app/Services/Billing.php",
                "backend",
                Some("Billing"),
                &["charge"],
            ),
            api_reference("page", "resources/js/pages/Billing.vue", "frontend", None, &["submit"]),
        ],
        json!([{ "from": "page#submit", "to": "svc#charge", "relation": "calls" }]),
    )
}

/// PHP's `fileGraph`.
fn file_graph(title: &str, file: &str) -> Value {
    api_graph(
        title,
        vec![api_reference("file", file, "backend", None, &[])],
        json!([]),
    )
}

async fn attach(app: &Application, fixture: &WsFixture, owner_type: &str, owner: &str, mut graph: Value) -> u64 {
    graph["owner_type"] = json!(owner_type);
    graph["owner"] = json!(owner);
    let answer = call_tool(app, &fixture.user, "graphs-attach", graph).await;
    assert_eq!(answer["isError"], false, "{answer}");
    payload(&answer)["id"].as_u64().unwrap()
}

async fn get_json(app: &Application, fixture: &WsFixture, uri: &str) -> TestResponse {
    get(app, &fixture.user, "json", uri).await
}

async fn project(fixture: &WsFixture, slug: &str) -> laravel::Result<Project> {
    create!(Project::factory() { workspace: &fixture.workspace, name: slug.to_uppercase(), slug: slug }).await
}

async fn issue_in(
    fixture: &WsFixture,
    number: u64,
    project: Option<&Project>,
    milestone: Option<&ProjectMilestone>,
) -> laravel::Result<app::modules::issues::models::Issue> {
    let issue = app::modules::issues::models::Issue::factory()
        .in_team(&fixture.team, &fixture.states[2], &fixture.user)
        .create()
        .number(number)
        .title(format!("Issue {number}"));
    let issue = match project {
        Some(project) => issue.project_id(project.id),
        None => issue,
    };
    match milestone {
        Some(milestone) => issue.project_milestone_id(milestone.id).await,
        None => issue.await,
    }
}

fn titles(listing: &Value) -> Vec<String> {
    listing["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|graph| graph["title"].as_str().unwrap().to_owned())
        .collect()
}

// ---- GraphApiTest ------------------------------------------------------------------------

#[laravel::test]
async fn lists_the_graphs_of_an_issue_without_their_nodes(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let issue = issue_in(&a, 10, None, None).await?;
    attach(&app, &a, "issue", "AAA-10", billing_graph("Billing")).await;
    let response = get_json(&app, &a, &format!("/graphs/owners/issue/{}", issue.id)).await;
    response.assert_ok();
    let body = response.json();
    let graph = &body["graphs"][0];
    assert_eq!(body["owner"]["type"], "issue");
    assert_eq!(body["graphs"].as_array().unwrap().len(), 1);
    assert!(graph.get("nodes").is_none() && graph.get("links").is_none(), "{graph}");
    assert_eq!(graph["title"], "Billing");
    assert_eq!(graph["stage"], "implemented");
    assert_eq!(graph["own"], true);
    assert_eq!(graph["owner"]["type"], "issue");
    assert_eq!(graph["owner"]["url"], "/issues/AAA-10");
    Ok(())
}

#[laravel::test]
async fn returns_one_graph_ready_for_the_viewer(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    issue_in(&a, 10, None, None).await?;
    let stored = attach(&app, &a, "issue", "AAA-10", billing_graph("Billing")).await;
    let response = get_json(&app, &a, &format!("/graphs/{stored}")).await;
    response.assert_ok();
    let body = response.json();
    let sorted = |list: &str, field: &str| {
        let mut values: Vec<String> = body[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item[field].as_str().unwrap().to_owned())
            .collect();
        values.sort();
        values
    };
    let charge = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["function"] == "charge")
        .unwrap();
    assert_eq!(body["id"], stored);
    assert_eq!(body["title"], "Billing");
    assert_eq!(body["version"], 1);
    assert_eq!(
        sorted("nodes", "kind"),
        ["class", "file", "file", "function", "function"]
    );
    assert_eq!(
        sorted("links", "relation"),
        ["calls", "contains", "contains", "contains"]
    );
    assert_eq!(charge["label"], "Billing::charge");
    assert_eq!(charge["change"], "modified");
    assert_eq!(charge["summary"], "Runs charge");
    assert_eq!(charge["context"], "backend");
    Ok(())
}

#[laravel::test]
async fn lists_the_graphs_of_a_project_with_those_of_its_milestones_and_issues_its_own_first(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mine = project(&a, "mine").await?;
    let other = project(&a, "other").await?;
    let milestone = create!(ProjectMilestone::factory() { project: &mine, name: "M1", sort_order: 0_u32 }).await?;
    issue_in(&a, 10, Some(&mine), None).await?;
    issue_in(&a, 11, Some(&other), None).await?;
    attach(
        &app,
        &a,
        "issue",
        "AAA-10",
        file_graph("Issue graph", "app/IssueLevel.php"),
    )
    .await;
    attach(
        &app,
        &a,
        "milestone",
        &milestone.id.to_string(),
        file_graph("Milestone graph", "app/MilestoneLevel.php"),
    )
    .await;
    attach(
        &app,
        &a,
        "project",
        "mine",
        file_graph("Project graph", "app/ProjectLevel.php"),
    )
    .await;
    attach(
        &app,
        &a,
        "project",
        "other",
        file_graph("Other project graph", "app/OtherProject.php"),
    )
    .await;
    attach(
        &app,
        &a,
        "issue",
        "AAA-11",
        file_graph("Other issue graph", "app/OtherIssue.php"),
    )
    .await;
    let body = get_json(&app, &a, &format!("/graphs/owners/project/{}", mine.id))
        .await
        .json();
    let graphs = body["graphs"].as_array().unwrap();
    assert_eq!(titles(&body), ["Project graph", "Milestone graph", "Issue graph"]);
    assert_eq!(
        graphs.iter().map(|g| g["own"].clone()).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert_eq!(
        graphs.iter().map(|g| g["owner"]["type"].clone()).collect::<Vec<_>>(),
        ["project", "milestone", "issue"]
    );
    assert_eq!(graphs[2]["owner"]["identifier"], "AAA-10");
    Ok(())
}

#[laravel::test]
async fn lists_the_graphs_of_a_project_that_only_has_graphs_on_its_issues(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mine = project(&a, "mine").await?;
    issue_in(&a, 10, Some(&mine), None).await?;
    issue_in(&a, 11, Some(&mine), None).await?;
    attach(&app, &a, "issue", "AAA-11", file_graph("Second", "app/Second.php")).await;
    attach(&app, &a, "issue", "AAA-10", file_graph("First", "app/First.php")).await;
    let body = get_json(&app, &a, &format!("/graphs/owners/project/{}", mine.id))
        .await
        .json();
    assert_eq!(titles(&body), ["First", "Second"]);
    assert!(body["graphs"].as_array().unwrap().iter().all(|g| g["own"] == false));
    Ok(())
}

#[laravel::test]
async fn lists_the_graphs_of_a_milestone_with_those_of_its_issues_only(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mine = project(&a, "mine").await?;
    let milestone = create!(ProjectMilestone::factory() { project: &mine, name: "M1", sort_order: 0_u32 }).await?;
    let other = create!(ProjectMilestone::factory() { project: &mine, name: "M2", sort_order: 1_u32 }).await?;
    issue_in(&a, 10, Some(&mine), Some(&milestone)).await?;
    issue_in(&a, 11, Some(&mine), Some(&other)).await?;
    attach(
        &app,
        &a,
        "project",
        "mine",
        file_graph("Project graph", "app/ProjectLevel.php"),
    )
    .await;
    attach(
        &app,
        &a,
        "milestone",
        &milestone.id.to_string(),
        file_graph("Milestone graph", "app/MilestoneLevel.php"),
    )
    .await;
    attach(
        &app,
        &a,
        "issue",
        "AAA-10",
        file_graph("Issue graph", "app/IssueLevel.php"),
    )
    .await;
    attach(
        &app,
        &a,
        "issue",
        "AAA-11",
        file_graph("Elsewhere graph", "app/Elsewhere.php"),
    )
    .await;
    let body = get_json(&app, &a, &format!("/graphs/owners/milestone/{}", milestone.id))
        .await
        .json();
    assert_eq!(titles(&body), ["Milestone graph", "Issue graph"]);
    let own: Vec<Value> = body["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["own"].clone())
        .collect();
    assert_eq!(own, [true, false]);
    Ok(())
}

#[laravel::test]
async fn merges_every_graph_of_the_workspace_into_the_map_with_edge_weights(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    issue_in(&a, 10, None, None).await?;
    project(&a, "roadmap").await?;
    attach(&app, &a, "issue", "AAA-10", billing_graph("Billing")).await;
    attach(&app, &a, "project", "roadmap", billing_graph("Billing roadmap")).await;
    let response = get_json(&app, &a, "/graphs/map").await;
    response.assert_ok();
    let body = response.json();
    let calls = body["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|link| link["relation"] == "calls")
        .unwrap();
    let charge = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["function"] == "charge")
        .unwrap();
    assert_eq!(body["nodes"].as_array().unwrap().len(), 5);
    assert_eq!(calls["weight"], 2);
    assert_eq!(charge["graphs"], 2);
    assert_eq!(body["stats"]["graphs"], 2);
    Ok(())
}

#[laravel::test]
async fn filters_the_map_by_context(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    issue_in(&a, 10, None, None).await?;
    attach(&app, &a, "issue", "AAA-10", billing_graph("Billing")).await;
    let response = get_json(&app, &a, "/graphs/map?context=frontend").await;
    response.assert_ok();
    let body = response.json();
    let nodes = body["nodes"].as_array().unwrap();
    assert!(nodes.iter().all(|node| node["context"] == "frontend"), "{body}");
    assert_eq!(nodes.len(), 2);
    let relations: Vec<&Value> = body["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| &l["relation"])
        .collect();
    assert_eq!(relations, [&json!("contains")]);
    Ok(())
}

#[laravel::test]
async fn filters_the_map_by_project_including_its_milestones_and_issues(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mine = project(&a, "mine").await?;
    project(&a, "other").await?;
    let milestone = create!(ProjectMilestone::factory() { project: &mine, name: "M1", sort_order: 0_u32 }).await?;
    issue_in(&a, 10, Some(&mine), None).await?;
    let one = |id: &str, title: &str, file: &str| {
        api_graph(title, vec![api_reference(id, file, "backend", None, &[])], json!([]))
    };
    attach(&app, &a, "project", "mine", one("a", "Project", "app/ProjectLevel.php")).await;
    attach(
        &app,
        &a,
        "milestone",
        &milestone.id.to_string(),
        one("b", "Milestone", "app/MilestoneLevel.php"),
    )
    .await;
    attach(&app, &a, "issue", "AAA-10", one("c", "Issue", "app/IssueLevel.php")).await;
    attach(&app, &a, "project", "other", one("d", "Other", "app/OtherProject.php")).await;
    let body = get_json(&app, &a, "/graphs/map?project=mine").await.json();
    let mut files: Vec<&str> = body["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["file"].as_str().unwrap())
        .collect();
    files.sort_unstable();
    assert_eq!(
        files,
        ["app/IssueLevel.php", "app/MilestoneLevel.php", "app/ProjectLevel.php"]
    );
    Ok(())
}

#[laravel::test]
async fn does_not_expose_owners_or_graphs_from_another_workspace_or_unknown_owner_types(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let foreign_graph = attach(&app, &b, "issue", "BBB-1", billing_graph("Billing")).await;
    get_json(&app, &a, &format!("/graphs/owners/issue/{}", b.issues[0].id))
        .await
        .assert_not_found();
    get_json(&app, &a, &format!("/graphs/{foreign_graph}"))
        .await
        .assert_not_found();
    get_json(&app, &a, "/graphs/owners/cycle/1").await.assert_not_found();
    Ok(())
}

// ---- MapPageTest -------------------------------------------------------------------------

#[laravel::test]
async fn renders_the_map_page_with_its_filters_and_project_options_only(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let roadmap = create!(Project::factory() { workspace: &a.workspace, name: "Roadmap", slug: "roadmap" }).await?;
    create!(Project::factory() { workspace: &b.workspace, name: "Foreign", slug: "foreign" }).await?;
    let response = get(&app, &a.user, "inertia", "/map?project=roadmap&context=backend").await;
    response.assert_ok();
    let page = response.assert_inertia();
    let page = page.page();
    assert_eq!(page.component, "graphs/Map");
    assert_eq!(page.props["filters"]["project"], json!(roadmap.slug));
    assert_eq!(page.props["filters"]["context"], "backend");
    assert_eq!(page.props["filters"]["milestone"], Value::Null);
    assert_eq!(page.props["projects"].as_array().unwrap().len(), 1);
    assert_eq!(page.props["projects"][0]["name"], "Roadmap");
    assert_eq!(page.props["contexts"].as_array().unwrap().len(), 8);
    Ok(())
}

/// Task 4.7 (review 4.6 m2): PHP's `parse_str` turns a name with an unclosed `[` into `_`
/// (`milestone[` becomes `milestone_`), which no rule reads: the filter is absent and the request
/// answers `200`. A closed bracket still makes an array, refused by the integer rule.
#[laravel::test]
async fn an_unclosed_bracket_is_not_an_array_filter(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let map = get_json(&app, &a, "/graphs/map?milestone[=5").await;
    map.assert_ok();
    let page = get(&app, &a.user, "inertia", "/map?milestone[=5&context[=backend").await;
    page.assert_ok();
    let props = page.assert_inertia().page().props.clone();
    assert_eq!(props["filters"]["milestone"], Value::Null);
    assert_eq!(props["filters"]["context"], Value::Null);
    get_json(&app, &a, "/graphs/map?milestone[]=5").await.assert_status(422);
    get_json(&app, &a, "/graphs/map?milestone[x]y=5")
        .await
        .assert_status(422);
    Ok(())
}

/// Task 4.7 (review 4.6 m5): the picker lists at most 500 projects; when `?project=` names a live
/// project of the workspace past the cap, that one project is appended so the picker can show it.
/// Another workspace's slug, a trashed project and a project already listed add nothing.
#[laravel::test]
async fn the_picker_appends_the_selected_project_past_its_cap(app: Application) -> laravel::Result<()> {
    use app::modules::graphs::handlers::MAX_MAP_PROJECTS;
    let (a, b) = two_workspaces(&app).await?;
    for n in 0..=MAX_MAP_PROJECTS {
        create!(Project::factory() { workspace: &a.workspace, name: format!("P{n:04}"), slug: format!("p{n:04}") })
            .await?;
    }
    create!(Project::factory() { workspace: &b.workspace, name: "Foreign", slug: "zz-foreign" }).await?;
    let gone = create!(Project::factory() { workspace: &a.workspace, name: "ZZ gone", slug: "zz-gone" }).await?;
    app::modules::projects::lifecycle::trash_project(&a.door().await?, &gone).await?;
    let picker = async |uri: &str| -> Vec<String> {
        let response = get(&app, &a.user, "inertia", uri).await;
        response.assert_ok();
        response.assert_inertia().page().props["projects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|project| project["slug"].as_str().unwrap().to_owned())
            .collect()
    };
    let last = format!("p{MAX_MAP_PROJECTS:04}");
    let selected = picker(&format!("/map?project={last}")).await;
    assert_eq!(selected.len() as u64, MAX_MAP_PROJECTS + 1);
    assert_eq!(
        selected.last(),
        Some(&last),
        "the selected project past the cap is appended"
    );
    for uri in [
        "/map",
        "/map?project=p0001",
        "/map?project=zz-foreign",
        "/map?project=zz-gone",
    ] {
        let listed = picker(uri).await;
        assert_eq!(listed.len() as u64, MAX_MAP_PROJECTS, "{uri}");
        assert!(!listed.contains(&last), "{uri}");
    }
    Ok(())
}

#[laravel::test]
async fn opens_the_graphs_tab_of_a_project(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mine = project(&a, "mine").await?;
    let response = get(&app, &a.user, "inertia", &format!("/projects/{}?tab=graphs", mine.slug)).await;
    response.assert_ok();
    assert_eq!(response.assert_inertia().page().props["tab"], "graphs");
    Ok(())
}

// ---- GraphImpactTest (the two web cases) -------------------------------------------------

/// PHP's `seedImpact`, shortened to what the web cases read: a done issue whose graph calls
/// `Billing::charge` from a controller, and a planned graph that modifies `charge`.
async fn seed_impact(app: &Application) -> laravel::Result<(WsFixture, WsFixture, u64)> {
    let (a, b) = two_workspaces(app).await?;
    issue_in(&a, 10, None, None).await?;
    issue_in(&a, 12, None, None).await?;
    let billing = |change: &str, signature: &str| {
        json!({
            "id": "svc", "file": "app/Billing/Billing.php", "context": "backend", "role": "service", "change": change,
            "namespace": "App", "class": "Billing", "class_type": "class", "description": "About Billing",
            "purpose": "Why Billing", "summary": "Work on Billing",
            "functions": [{ "name": "charge", "signature": signature, "visibility": "public", "summary": "Runs charge" }],
        })
    };
    let mut existing = api_graph(
        "Existing",
        vec![
            billing("read", "charge(int $amount): void"),
            json!({
                "id": "checkout", "file": "app/Http/CheckoutController.php", "context": "backend", "role": "controller",
                "change": "read", "namespace": "App", "class": "CheckoutController", "class_type": "class",
                "description": "d", "purpose": "p", "summary": "s",
                "functions": [{ "name": "store", "signature": "store(Request $request): Response", "visibility": "public", "summary": "s" }],
            }),
        ],
        json!([{ "from": "checkout#store", "to": "svc#charge", "relation": "calls" }]),
    );
    existing["stage"] = json!("implemented");
    attach(app, &a, "issue", "AAA-10", existing).await;
    let mut planned = api_graph(
        "Capture charges",
        vec![billing("modified", "charge(Money $amount, bool $capture): Charge")],
        json!([]),
    );
    planned["stage"] = json!("planned");
    let planned = attach(app, &a, "issue", "AAA-12", planned).await;
    Ok((a, b, planned))
}

#[laravel::test]
async fn serves_the_impact_to_the_web_with_node_ids_for_highlighting(app: Application) -> laravel::Result<()> {
    let (a, _b, planned) = seed_impact(&app).await?;
    let response = get_json(&app, &a, &format!("/graphs/{planned}/impact")).await;
    response.assert_ok();
    let body = response.json();
    for field in ["id", "title", "stage"] {
        assert!(body["graph"].get(field).is_some(), "graph.{field}: {body}");
    }
    for field in ["id", "key", "label"] {
        assert!(body["seeds"][0].get(field).is_some(), "seeds.0.{field}: {body}");
    }
    for field in ["id", "key", "label", "kind", "context", "role", "distance"] {
        assert!(body["affected"][0].get(field).is_some(), "affected.0.{field}: {body}");
    }
    assert!(body["affected"][0]["via"].get("relation").is_some() && body["affected"][0]["via"].get("from").is_some());
    for field in ["tests_to_run", "collisions", "signature_changes"] {
        assert!(body.get(field).is_some(), "{field}: {body}");
    }
    for field in ["affected", "by_context", "by_role"] {
        assert!(body["summary"].get(field).is_some(), "summary.{field}: {body}");
    }
    Ok(())
}

#[laravel::test]
async fn keeps_impact_inside_the_workspace(app: Application) -> laravel::Result<()> {
    let (_a, b, planned) = seed_impact(&app).await?;
    let tool = call_tool(&app, &b.user, "graphs-impact", json!({ "graph_id": planned })).await;
    assert_eq!(tool["isError"], true, "{tool}");
    assert!(support::mcp::error_text(&tool).contains("not found"), "{tool}");
    get_json(&app, &b, &format!("/graphs/{planned}/impact"))
        .await
        .assert_not_found();
    assert_eq!(app::modules::graphs::models::Graph::query().count().await?, 2);
    Ok(())
}

// ---- D69: the owner list's cap -----------------------------------------------------------

/// At most 500 graphs and `truncated: true`, only when cut. The cut keeps a prefix of PHP's order
/// as far as SQL can tell it (Task 4.7, review 4.6 m1): the owner's own graphs first, then by owner
/// type (milestones before issues), the oldest by id inside a group. An owner with 500 graphs on its
/// issues and one own graph created last lists its own graph first; the newest issue graph is cut.
#[laravel::test]
async fn an_owners_own_graph_survives_the_cut_and_is_listed_first(app: Application) -> laravel::Result<()> {
    use app::modules::graphs::models::{Graph, OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT};
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mine = project(&a, "mine").await?;
    let milestone = create!(ProjectMilestone::factory() { project_id: mine.id, name: "M1" }).await?;
    let issue = issue_in(&a, 10, Some(&mine), None).await?;
    let make = async |owner_type: &str, owner: u64, range: std::ops::Range<usize>| -> laravel::Result<()> {
        for i in range {
            ws.create(
                Graph::create()
                    .owner_type(owner_type)
                    .owner_id(owner)
                    .title(format!("G{i:04}"))
                    .summary("s")
                    .stage("observed")
                    .repo("acme")
                    .ref_("main"),
            )
            .await?;
        }
        Ok(())
    };
    make(OWNER_ISSUE, issue.id, 0..499).await?;
    make(OWNER_MILESTONE, milestone.id, 499..500).await?;
    let full = get_json(&app, &a, &format!("/graphs/owners/project/{}", mine.id))
        .await
        .json();
    assert_eq!(full["graphs"].as_array().unwrap().len(), 500);
    assert!(full.get("truncated").is_none(), "500 graphs: no key");
    make(OWNER_PROJECT, mine.id, 500..501).await?;
    let cut = get_json(&app, &a, &format!("/graphs/owners/project/{}", mine.id))
        .await
        .json();
    let listed = titles(&cut);
    assert_eq!(listed.len(), 500);
    assert_eq!(cut["truncated"], true);
    assert_eq!(listed[0], "G0500", "the own graph, created last, is listed first");
    assert_eq!(listed[1], "G0499", "then the milestone's graph");
    assert!(
        listed.iter().all(|title| title != "G0498"),
        "the newest issue graph is the one cut: {:?}",
        &listed[listed.len() - 3..]
    );
    Ok(())
}

/// At most 500 graphs (own first, then the oldest by id, then in PHP's order) and `truncated: true`,
/// only when cut.
#[laravel::test]
async fn an_owner_lists_at_most_500_graphs_and_says_so(app: Application) -> laravel::Result<()> {
    use app::modules::graphs::models::{Graph, OWNER_ISSUE, OWNER_PROJECT};
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mine = project(&a, "mine").await?;
    let issue = issue_in(&a, 10, Some(&mine), None).await?;
    let make = async |owner_type: &str, owner: u64, range: std::ops::Range<usize>| -> laravel::Result<()> {
        for i in range {
            ws.create(
                Graph::create()
                    .owner_type(owner_type)
                    .owner_id(owner)
                    .title(format!("G{i:04}"))
                    .summary("s")
                    .stage("observed")
                    .repo("acme")
                    .ref_("main"),
            )
            .await?;
        }
        Ok(())
    };
    make(OWNER_ISSUE, issue.id, 0..499).await?;
    make(OWNER_PROJECT, mine.id, 499..500).await?;
    let full = get_json(&app, &a, &format!("/graphs/owners/project/{}", mine.id))
        .await
        .json();
    assert_eq!(full["graphs"].as_array().unwrap().len(), 500);
    assert!(full.get("truncated").is_none(), "500 graphs: no key");
    assert_eq!(full["graphs"][0]["title"], "G0499", "own first");
    make(OWNER_PROJECT, mine.id, 500..501).await?;
    let cut = get_json(&app, &a, &format!("/graphs/owners/project/{}", mine.id))
        .await
        .json();
    assert_eq!(cut["graphs"].as_array().unwrap().len(), 500);
    assert_eq!(cut["truncated"], true);
    assert!(
        titles(&cut).iter().all(|title| title != "G0498"),
        "the newest issue graph is the one cut; both own graphs stay"
    );
    Ok(())
}

// ---- D75: every role reads ---------------------------------------------------------------

#[laravel::test]
async fn every_role_reads_the_map_the_lists_the_graphs_and_the_impact(app: Application) -> laravel::Result<()> {
    let (a, _b, planned) = seed_impact(&app).await?;
    let mine = project(&a, "mine").await?;
    for role in ["owner", "admin", "member", "guest"] {
        let user = if role == "owner" {
            a.user.clone()
        } else {
            let user = app::models::User::factory().create().await?;
            join(&a.workspace, &user, role).await?;
            user
        };
        for uri in [
            "/map".to_owned(),
            "/graphs/map".to_owned(),
            format!("/graphs/owners/issue/{}", a.issues[0].id),
            format!("/graphs/owners/project/{}", mine.id),
            format!("/graphs/{planned}"),
            format!("/graphs/{planned}/impact?depth=1"),
        ] {
            let mode = if uri == "/map" { "inertia" } else { "json" };
            let response = get(&app, &user, mode, &uri).await;
            assert_eq!(response.status().as_u16(), 200, "{role} {uri}: {}", response.text());
        }
    }
    Ok(())
}
