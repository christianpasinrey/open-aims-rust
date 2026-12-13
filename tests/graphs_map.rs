//! `graphs-map` and `graphs-impact` (Task 4.5): the ports of PHP's `GraphsMapTest` (7 cases) and
//! of the non-web cases of `GraphImpactTest` (6 of 8; the two web cases come with Task 4.6), the
//! caps of D69 at their edges, a corrupt cycle of parents, and the role matrix. The statement counts
//! are in `tests/graphs_map_queries.rs`; the fixture replay in `tests/mcp_tools.rs`.

mod support;

use app::modules::issues::models::Issue;
use app::modules::projects::models::Project;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call, call_tool, error_text, payload, text};
use support::{WsFixture, join, two_workspaces};

// ---- PHP's helpers -------------------------------------------------------------------------

/// PHP's `mapReference`.
fn map_reference(
    id: &str,
    file: &str,
    context: &str,
    class: Option<&str>,
    functions: &[&str],
    namespace: &str,
) -> Value {
    let mut reference = json!({
        "id": id,
        "file": file,
        "context": context,
        "role": match context { "frontend" => "page", "tests" => "test", _ => "service" },
        "change": "modified",
        "description": format!("About {id}"),
        "purpose": format!("Why {id}"),
        "summary": format!("Change to {id}"),
        "functions": functions.iter().map(|name| json!({
            "name": name, "signature": format!("{name}(): void"), "visibility": "public", "summary": format!("Runs {name}"),
        })).collect::<Vec<_>>(),
    });
    if let Some(class) = class {
        reference["namespace"] = json!(namespace);
        reference["class"] = json!(class);
        reference["class_type"] = json!("class");
    }
    reference
}

/// PHP's `mapGraph` / `impactGraph`.
fn graph(title: &str, stage: &str, references: Vec<Value>, edges: Value, resources: Value) -> Value {
    json!({
        "title": title, "summary": format!("Summary of {title}"), "stage": stage, "repo": "open-aims", "ref": "main",
        "references": references, "resources": resources, "edges": edges,
    })
}

async fn attach(app: &Application, fixture: &WsFixture, owner_type: &str, owner: &str, mut graph: Value) -> u64 {
    graph["owner_type"] = json!(owner_type);
    graph["owner"] = json!(owner);
    let answer = call_tool(app, &fixture.user, "graphs-attach", graph).await;
    assert_eq!(answer["isError"], false, "{answer}");
    payload(&answer)["id"].as_u64().unwrap()
}

async fn map(app: &Application, fixture: &WsFixture, arguments: Value) -> Value {
    call_tool(app, &fixture.user, "graphs-map", arguments).await
}

fn sees(result: &Value, needles: &[&str]) {
    let text = text(result);
    for needle in needles {
        assert!(text.contains(needle), "`{needle}` in {text}");
    }
}

fn does_not_see(result: &Value, needle: &str) {
    let text = text(result);
    assert!(!text.contains(needle), "`{needle}` not in {text}");
}

struct MapSeed {
    a: WsFixture,
    b: WsFixture,
    project: Project,
}

/// PHP's `seedMap`: issue A (AAA-1): page submit → Billing::charge, BillingTest tests Billing;
/// issue B (AAA-2): Invoices::create → Billing::charge; project P: Report::build reads
/// invoices.total.
async fn seed_map(app: &Application) -> laravel::Result<MapSeed> {
    let (a, b) = two_workspaces(app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, name: "Reporting", slug: "reporting" }).await?;
    attach(
        app,
        &a,
        "issue",
        "AAA-1",
        graph(
            "Checkout",
            "implemented",
            vec![
                map_reference(
                    "svc",
                    "app/Billing/Billing.php",
                    "backend",
                    Some("Billing"),
                    &["charge"],
                    "App\\Billing",
                ),
                map_reference(
                    "page",
                    "resources/js/pages/Checkout.vue",
                    "frontend",
                    None,
                    &["submit"],
                    "App\\Billing",
                ),
                map_reference(
                    "test",
                    "tests/Feature/BillingTest.php",
                    "tests",
                    Some("BillingTest"),
                    &[],
                    "Tests\\Feature",
                ),
            ],
            json!([
                { "from": "page#submit", "to": "svc#charge", "relation": "calls" },
                { "from": "test", "to": "svc", "relation": "tests" },
            ]),
            json!([]),
        ),
    )
    .await;
    attach(
        app,
        &a,
        "issue",
        "AAA-2",
        graph(
            "Invoices",
            "implemented",
            vec![
                map_reference(
                    "svc",
                    "app/Billing/Billing.php",
                    "backend",
                    Some("Billing"),
                    &["charge"],
                    "App\\Billing",
                ),
                map_reference(
                    "inv",
                    "app/Billing/Invoices.php",
                    "backend",
                    Some("Invoices"),
                    &["create"],
                    "App\\Billing",
                ),
            ],
            json!([{ "from": "inv#create", "to": "svc#charge", "relation": "calls" }]),
            json!([]),
        ),
    )
    .await;
    attach(app, &a, "project", "reporting", graph("Reporting", "implemented", vec![
        map_reference("report", "app/Reports/Report.php", "backend", Some("Report"), &["build"], "App\\Reports"),
    ], json!([{ "from": "report#build", "to": "total", "relation": "reads" }]), json!([{
        "id": "total", "type": "column", "name": "invoices.total", "description": "Invoice total.", "change": "read",
    }]))).await;
    Ok(MapSeed { a, b, project })
}

const SUBMIT: &str = "open-aims:resources/js/pages/Checkout.vue#submit";

// ---- GraphsMapTest ---------------------------------------------------------------------------

#[laravel::test]
async fn describes_a_file_with_its_classes_functions_and_the_work_that_referenced_it(
    app: Application,
) -> laravel::Result<()> {
    let seed = seed_map(&app).await?;
    let result = map(
        &app,
        &seed.a,
        json!({ "mode": "node", "file": "app/Billing/Billing.php" }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    sees(
        &result,
        &[
            "\"kind\":\"file\"",
            "Billing::charge",
            "\"purpose\":\"Why svc\"",
            "\"identifier\":\"AAA-1\"",
            "\"identifier\":\"AAA-2\"",
        ],
    );
    Ok(())
}

#[laravel::test]
async fn lists_the_classes_of_a_namespace(app: Application) -> laravel::Result<()> {
    let seed = seed_map(&app).await?;
    let result = map(&app, &seed.a, json!({ "mode": "node", "namespace": "App\\Billing" })).await;
    assert_eq!(result["isError"], false, "{result}");
    sees(&result, &["\"class\":\"Billing\"", "\"class\":\"Invoices\""]);
    does_not_see(&result, "\"class\":\"Report\"");
    Ok(())
}

#[laravel::test]
async fn finds_neighbours_up_to_the_requested_depth(app: Application) -> laravel::Result<()> {
    let seed = seed_map(&app).await?;
    let one = map(&app, &seed.a, json!({ "mode": "neighbors", "key": SUBMIT, "depth": 1 })).await;
    assert_eq!(one["isError"], false, "{one}");
    sees(&one, &["Billing::charge"]);
    does_not_see(&one, "Invoices::create");
    let two = map(&app, &seed.a, json!({ "mode": "neighbors", "key": SUBMIT, "depth": 2 })).await;
    sees(&two, &["Billing::charge", "Invoices::create", "\"relation\":\"calls\""]);
    Ok(())
}

#[laravel::test]
async fn finds_the_shortest_path_between_two_nodes(app: Application) -> laravel::Result<()> {
    let seed = seed_map(&app).await?;
    let result = map(
        &app,
        &seed.a,
        json!({
            "mode": "path", "key": SUBMIT, "to": "open-aims:app/Billing/Invoices.php#Invoices::create",
        }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    sees(&result, &["\"length\":2", "Billing::charge"]);
    Ok(())
}

#[laravel::test]
async fn ranks_hotspots_by_the_number_of_graphs_that_reference_them(app: Application) -> laravel::Result<()> {
    let seed = seed_map(&app).await?;
    let result = map(
        &app,
        &seed.a,
        json!({ "mode": "hotspots", "context": "backend", "limit": 3 }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    sees(&result, &["\"graphs\":2", "Billing::charge"]);
    does_not_see(&result, "Checkout.vue");
    Ok(())
}

#[laravel::test]
async fn returns_only_what_a_project_contributed_as_its_subgraph(app: Application) -> laravel::Result<()> {
    let seed = seed_map(&app).await?;
    let result = map(
        &app,
        &seed.a,
        json!({ "mode": "subgraph", "project_slug": seed.project.slug }),
    )
    .await;
    assert_eq!(result["isError"], false, "{result}");
    sees(
        &result,
        &["Report::build", "column:invoices.total", "\"relation\":\"reads\""],
    );
    does_not_see(&result, "Billing::charge");
    Ok(())
}

#[laravel::test]
async fn explains_when_a_node_or_a_path_does_not_exist(app: Application) -> laravel::Result<()> {
    let seed = seed_map(&app).await?;
    let missing = map(
        &app,
        &seed.a,
        json!({ "mode": "node", "key": "open-aims:app/Nope.php" }),
    )
    .await;
    assert!(error_text(&missing).contains("not found"), "{missing}");
    let no_path = map(
        &app,
        &seed.a,
        json!({
            "mode": "path", "key": SUBMIT, "to": "open-aims:app/Reports/Report.php#Report::build",
        }),
    )
    .await;
    assert!(error_text(&no_path).contains("No path"), "{no_path}");
    let mode = map(&app, &seed.a, json!({ "mode": "everything" })).await;
    assert!(error_text(&mode).contains("mode"), "{mode}");
    let _ = &seed.b;
    Ok(())
}

// ---- GraphImpactTest (the six non-web cases) -------------------------------------------------

/// PHP's `impactReference`.
fn impact_reference(id: &str, file: &str, class: &str, functions: Value, overrides: Value) -> Value {
    let functions: Vec<Value> = functions
        .as_array()
        .unwrap()
        .iter()
        .map(|function| {
            let mut out =
                json!({ "visibility": "public", "summary": format!("Runs {}", function["name"].as_str().unwrap()) });
            for (key, value) in function.as_object().unwrap() {
                out[key] = value.clone();
            }
            out
        })
        .collect();
    let mut reference = json!({
        "id": id, "file": file, "context": "backend", "role": "service", "change": "read", "namespace": "App",
        "class": class, "class_type": "class", "description": format!("About {class}"), "purpose": format!("Why {class}"),
        "summary": format!("Work on {class}"), "functions": functions,
    });
    for (key, value) in overrides.as_object().unwrap() {
        reference[key] = value.clone();
    }
    reference
}

fn billing(overrides: Value, signature: &str) -> Value {
    impact_reference(
        "svc",
        "app/Billing/Billing.php",
        "Billing",
        json!([{ "name": "charge", "signature": signature }]),
        overrides,
    )
}

const OLD_SIGNATURE: &str = "charge(int $amount): void";
const NEW_SIGNATURE: &str = "charge(Money $amount, bool $capture): Charge";

struct ImpactSeed {
    a: WsFixture,
    x: Issue,
    y: Issue,
    planned: u64,
}

async fn issue_in(fixture: &WsFixture, state: usize, number: u64, title: &str) -> laravel::Result<Issue> {
    Issue::factory()
        .in_team(&fixture.team, &fixture.states[state], &fixture.user)
        .create()
        .number(number)
        .title(title)
        .await
}

/// PHP's `seedImpact`: done issue X documents two controllers calling Billing::charge, BillingTest
/// testing it, charge writing invoices.total and Report::build reading it; open issue Y plans a
/// change to RefundController and reads Billing::charge; open issue Z plans a new signature for
/// Billing::charge (the graph analysed).
async fn seed_impact(app: &Application) -> laravel::Result<ImpactSeed> {
    let (a, _b) = two_workspaces(app).await?;
    let x = issue_in(&a, 4, 10, "Existing billing").await?;
    let y = issue_in(&a, 2, 11, "Refunds").await?;
    let z = issue_in(&a, 2, 12, "Capture charges").await?;
    let controller = |id: &str, file: &str, class: &str, overrides: Value| {
        let mut overrides = overrides;
        overrides["role"] = json!("controller");
        impact_reference(
            id,
            file,
            class,
            json!([{ "name": "store", "signature": "store(Request $request): Response" }]),
            overrides,
        )
    };
    attach(app, &a, "issue", "AAA-10", graph("Existing", "implemented", vec![
        billing(json!({}), OLD_SIGNATURE),
        controller("checkout", "app/Http/CheckoutController.php", "CheckoutController", json!({})),
        controller("refund", "app/Http/RefundController.php", "RefundController", json!({})),
        impact_reference("test", "tests/Feature/BillingTest.php", "BillingTest",
            json!([{ "name": "test_it_charges", "signature": "test_it_charges(): void" }]),
            json!({ "context": "tests", "role": "test", "namespace": "Tests\\Feature" })),
        impact_reference("report", "app/Reports/Report.php", "Report", json!([{ "name": "build", "signature": "build(): array" }]), json!({})),
    ], json!([
        { "from": "checkout#store", "to": "svc#charge", "relation": "calls" },
        { "from": "refund#store", "to": "svc#charge", "relation": "calls" },
        { "from": "test#test_it_charges", "to": "svc#charge", "relation": "tests" },
        { "from": "svc#charge", "to": "total", "relation": "writes" },
        { "from": "report#build", "to": "total", "relation": "reads" },
    ]), json!([{ "id": "total", "type": "column", "name": "invoices.total", "description": "Invoice total.", "change": "read" }]))).await;
    attach(
        app,
        &a,
        "issue",
        "AAA-11",
        graph(
            "Refunds",
            "planned",
            vec![
                billing(json!({}), OLD_SIGNATURE),
                controller(
                    "refund",
                    "app/Http/RefundController.php",
                    "RefundController",
                    json!({ "change": "modified" }),
                ),
            ],
            json!([]),
            json!([]),
        ),
    )
    .await;
    let planned = attach(
        app,
        &a,
        "issue",
        "AAA-12",
        graph(
            "Capture charges",
            "planned",
            vec![billing(json!({ "change": "modified" }), NEW_SIGNATURE)],
            json!([]),
            json!([]),
        ),
    )
    .await;
    let _ = z;
    Ok(ImpactSeed { a, x, y, planned })
}

async fn impact(app: &Application, fixture: &WsFixture, arguments: Value) -> Value {
    call_tool(app, &fixture.user, "graphs-impact", arguments).await
}

#[laravel::test]
async fn lists_what_depends_on_the_nodes_a_planned_graph_modifies(app: Application) -> laravel::Result<()> {
    let seed = seed_impact(&app).await?;
    let result = impact(&app, &seed.a, json!({ "graph_id": seed.planned, "depth": 1 })).await;
    assert_eq!(result["isError"], false, "{result}");
    sees(
        &result,
        &[
            "CheckoutController::store",
            "RefundController::store",
            "\"relation\":\"calls\"",
            "\"controller\":2",
            "column:invoices.total",
        ],
    );
    does_not_see(&result, "Report::build");
    Ok(())
}

#[laravel::test]
async fn follows_data_written_by_the_change_to_its_readers_at_depth_2(app: Application) -> laravel::Result<()> {
    let seed = seed_impact(&app).await?;
    let result = impact(&app, &seed.a, json!({ "graph_id": seed.planned, "depth": 2 })).await;
    sees(&result, &["Report::build", "\"relation\":\"reads\""]);
    Ok(())
}

#[laravel::test]
async fn lists_the_tests_that_cover_the_affected_code(app: Application) -> laravel::Result<()> {
    let seed = seed_impact(&app).await?;
    let result = impact(&app, &seed.a, json!({ "graph_id": seed.planned })).await;
    sees(
        &result,
        &[
            "\"tests_to_run\"",
            "BillingTest::test_it_charges",
            "tests/Feature/BillingTest.php",
        ],
    );
    Ok(())
}

#[laravel::test]
async fn reports_open_work_touching_the_same_nodes_as_collisions_but_not_finished_work(
    app: Application,
) -> laravel::Result<()> {
    let seed = seed_impact(&app).await?;
    let result = impact(&app, &seed.a, json!({ "graph_id": seed.planned })).await;
    sees(
        &result,
        &[
            "\"collisions\"",
            &format!("\"identifier\":\"AAA-{}\"", seed.y.number),
            "Billing::charge",
        ],
    );
    does_not_see(&result, &format!("\"identifier\":\"AAA-{}\"", seed.x.number));
    // Beyond PHP's assertions: the finished work is left out, not listed with a `null` owner.
    let collisions = payload(&result)["collisions"].clone();
    assert_eq!(collisions.as_array().unwrap().len(), 1, "{collisions}");
    assert_eq!(collisions[0]["graph"], "Refunds", "{collisions}");
    Ok(())
}

#[laravel::test]
async fn flags_signature_changes_against_what_other_graphs_recorded(app: Application) -> laravel::Result<()> {
    let seed = seed_impact(&app).await?;
    let result = impact(&app, &seed.a, json!({ "graph_id": seed.planned })).await;
    sees(&result, &["\"signature_changes\"", OLD_SIGNATURE, NEW_SIGNATURE]);
    Ok(())
}

#[laravel::test]
async fn produces_no_impact_for_references_that_are_only_read(app: Application) -> laravel::Result<()> {
    let seed = seed_impact(&app).await?;
    issue_in(&seed.a, 2, 13, "Reader").await?;
    let reading = attach(
        &app,
        &seed.a,
        "issue",
        "AAA-13",
        graph(
            "Just reading",
            "observed",
            vec![impact_reference(
                "svc",
                "app/Billing/Billing.php",
                "Billing",
                json!([{ "name": "charge", "signature": OLD_SIGNATURE }]),
                json!({}),
            )],
            json!([]),
            json!([]),
        ),
    )
    .await;
    let result = impact(&app, &seed.a, json!({ "graph_id": reading })).await;
    sees(&result, &["\"seeds\":[]", "\"affected\":[]"]);
    Ok(())
}

// ---- D69 at the edges, built through the door in bulk ----------------------------------------

mod bulk {
    use app::core::workspace::{CurrentWorkspace, NewRow};
    use app::modules::graphs::keys;
    use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference, OWNER_ISSUE};

    /// `n` file nodes keyed `acme:<prefix>/<i>.php` (optionally children of `parent`), their ids by `i`.
    pub async fn nodes(
        ws: &CurrentWorkspace,
        prefix: &str,
        n: usize,
        parent: Option<u64>,
    ) -> laravel::Result<Vec<u64>> {
        let rows: Vec<NewRow<GraphNode>> = (0..n)
            .map(|i| {
                let key = format!("acme:{prefix}/{i:05}.php");
                NewRow::new()
                    .set(GraphNode::key_hash, keys::hash(&key))
                    .set(GraphNode::key, key)
                    .set(GraphNode::kind, "file".to_owned())
                    .set(GraphNode::repo, "acme".to_owned())
                    .set(GraphNode::file_path, Some(format!("{prefix}/{i:05}.php")))
                    .set(GraphNode::parent_node_id, parent)
            })
            .collect();
        ws.insert_all(rows).await?;
        ws.query::<GraphNode>()
            .filter(GraphNode::key.starts_with(format!("acme:{prefix}/")))
            .order_by(GraphNode::key)
            .pluck(GraphNode::id)
            .await
    }

    pub async fn graph(ws: &CurrentWorkspace, issue: u64, title: &str) -> laravel::Result<Graph> {
        ws.create(
            Graph::create()
                .owner_type(OWNER_ISSUE)
                .owner_id(issue)
                .title(title)
                .summary("s")
                .stage("planned")
                .repo("acme")
                .ref_("main"),
        )
        .await
    }

    pub async fn edges(ws: &CurrentWorkspace, graph: u64, pairs: &[(u64, u64)], relation: &str) -> laravel::Result<()> {
        let rows: Vec<NewRow<GraphEdge>> = pairs
            .iter()
            .map(|(source, target)| {
                NewRow::new()
                    .set(GraphEdge::graph_id, graph)
                    .set(GraphEdge::source_node_id, *source)
                    .set(GraphEdge::target_node_id, *target)
                    .set(GraphEdge::relation, relation.to_owned())
            })
            .collect();
        ws.insert_all(rows).await.map(|_| ())
    }

    pub async fn references(ws: &CurrentWorkspace, graph: u64, nodes: &[u64], change: &str) -> laravel::Result<()> {
        let rows: Vec<NewRow<GraphReference>> = nodes
            .iter()
            .map(|node| {
                NewRow::new()
                    .set(GraphReference::graph_id, graph)
                    .set(GraphReference::graph_node_id, *node)
                    .set(GraphReference::change, change.to_owned())
            })
            .collect();
        ws.insert_all(rows).await.map(|_| ())
    }

    pub fn key(prefix: &str, i: usize) -> String {
        format!("acme:{prefix}/{i:05}.php")
    }
}

/// PHP keeps the walk's edges in the order it meets them: every level-1 edge before the level-2
/// edges (`GraphMapQuery.php:132-137`), whatever the node ids (final parity review m1). Here the
/// level-2 edge `b → a` has the lowest ids; the fixture cannot see this (it sorts both sides).
#[laravel::test]
async fn neighbors_list_the_edges_of_one_level_before_the_next(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let graph = bulk::graph(&ws, a.issues[0].id, "Levels").await?;
    // ids[0] = b, ids[1] = a, ids[2] = s: s → a at level 1, b → a reached at level 2.
    let ids = bulk::nodes(&ws, "lvl", 3, None).await?;
    bulk::edges(&ws, graph.id, &[(ids[2], ids[1]), (ids[0], ids[1])], "calls").await?;
    let walked = payload(
        &map(
            &app,
            &a,
            json!({ "mode": "neighbors", "key": bulk::key("lvl", 2), "depth": 2 }),
        )
        .await,
    );
    let edges: Vec<(String, String)> = walked["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            (
                edge["from"].as_str().unwrap().to_owned(),
                edge["to"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        edges,
        [
            (bulk::key("lvl", 2), bulk::key("lvl", 1)),
            (bulk::key("lvl", 0), bulk::key("lvl", 1)),
        ],
        "level 1, then level 2, not re-sorted by id"
    );
    Ok(())
}

#[laravel::test]
async fn neighbors_stop_at_500_nodes_and_say_so(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let graph = bulk::graph(&ws, a.issues[0].id, "Hubs").await?;
    for (prefix, leaves) in [("full", 500), ("over", 600)] {
        let ids = bulk::nodes(&ws, prefix, leaves + 1, None).await?;
        let pairs: Vec<(u64, u64)> = ids[1..].iter().map(|leaf| (ids[0], *leaf)).collect();
        bulk::edges(&ws, graph.id, &pairs, "uses").await?;
    }
    let full = payload(&map(&app, &a, json!({ "mode": "neighbors", "key": bulk::key("full", 0) })).await);
    assert_eq!(full["neighbors"].as_array().unwrap().len(), 500);
    assert!(full.get("truncated").is_none(), "500 neighbours are not cut");
    let over = payload(&map(&app, &a, json!({ "mode": "neighbors", "key": bulk::key("over", 0) })).await);
    assert_eq!(over["neighbors"].as_array().unwrap().len(), 500, "at most 500 of 600");
    assert_eq!(
        over["edges"].as_array().unwrap().len(),
        500,
        "edges between the nodes kept"
    );
    assert_eq!(over["truncated"], true);
    assert_eq!(
        over.as_object().unwrap().keys().next_back().unwrap(),
        "truncated",
        "appended last"
    );
    Ok(())
}

#[laravel::test]
async fn a_path_search_gives_up_past_its_step_and_visit_caps(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let graph = bulk::graph(&ws, a.issues[0].id, "Paths").await?;
    // A chain of 6,000 nodes: its ends are 5,999 steps apart.
    let chain = bulk::nodes(&ws, "chain", 6_000, None).await?;
    let links: Vec<(u64, u64)> = chain.windows(2).map(|pair| (pair[0], pair[1])).collect();
    bulk::edges(&ws, graph.id, &links, "calls").await?;
    let far = map(
        &app,
        &a,
        json!({ "mode": "path", "key": bulk::key("chain", 0), "to": bulk::key("chain", 5_999) }),
    )
    .await;
    assert_eq!(
        error_text(&far),
        format!(
            "No path between '{}' and '{}' within 6 steps.",
            bulk::key("chain", 0),
            bulk::key("chain", 5_999)
        )
    );
    let near = payload(
        &map(
            &app,
            &a,
            json!({ "mode": "path", "key": bulk::key("chain", 0), "to": bulk::key("chain", 6) }),
        )
        .await,
    );
    assert_eq!(near["length"], 6, "six steps are within reach");

    // A target two steps from a start, off the first spoke of a fan. With 4,000 spokes (4,002 nodes
    // visited) it is found; with 5,100 spokes the search stops at 5,000 visited nodes, before the
    // second step: no path within the cap (PHP would find it).
    for (prefix, spokes, found) in [("small", 4_000, true), ("wide", 5_100, false)] {
        let fan = bulk::nodes(&ws, &format!("{prefix}fan"), spokes + 1, None).await?;
        let pairs: Vec<(u64, u64)> = fan[1..].iter().map(|node| (fan[0], *node)).collect();
        bulk::edges(&ws, graph.id, &pairs, "calls").await?;
        let target = bulk::nodes(&ws, &format!("{prefix}target"), 1, None).await?[0];
        bulk::edges(&ws, graph.id, &[(fan[1], target)], "calls").await?;
        let answer = map(
            &app,
            &a,
            json!({ "mode": "path", "key": bulk::key(&format!("{prefix}fan"), 0), "to": bulk::key(&format!("{prefix}target"), 0) }),
        )
        .await;
        if found {
            assert_eq!(payload(&answer)["length"], 2, "{prefix}");
        } else {
            assert!(error_text(&answer).starts_with("No path between"), "{prefix}: {answer}");
        }
    }
    Ok(())
}

#[laravel::test]
async fn a_described_node_lists_at_most_500_contained_and_200_referencing_graphs(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let parent = bulk::nodes(&ws, "parent", 1, None).await?[0];
    bulk::nodes(&ws, "child", 600, Some(parent)).await?;
    let described = payload(&map(&app, &a, json!({ "mode": "node", "key": bulk::key("parent", 0) })).await);
    assert_eq!(described["contains"].as_array().unwrap().len(), 500);
    assert_eq!(described["contains"][0]["key"], bulk::key("child", 0), "by key");
    assert_eq!(described["contains_truncated"], true);
    assert!(described.get("referenced_by_truncated").is_none());

    let shared = bulk::nodes(&ws, "shared", 1, None).await?[0];
    for n in 0..250 {
        let graph = bulk::graph(&ws, a.issues[0].id, &format!("G{n:03}")).await?;
        bulk::references(&ws, graph.id, &[shared], "read").await?;
    }
    let described = payload(&map(&app, &a, json!({ "mode": "node", "key": bulk::key("shared", 0) })).await);
    assert_eq!(described["referenced_by"].as_array().unwrap().len(), 200);
    assert_eq!(described["referenced_by"][0]["graph"], "G000", "by reference id");
    assert_eq!(described["referenced_by_truncated"], true);
    assert!(described.get("contains_truncated").is_none());
    let keys: Vec<&String> = described.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["node", "contains", "referenced_by", "referenced_by_truncated"]);
    Ok(())
}

#[laravel::test]
async fn the_impact_stops_at_2000_affected_nodes(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let seed = bulk::nodes(&ws, "seed", 1, None).await?[0];
    let planned = bulk::graph(&ws, a.issues[0].id, "Planned").await?;
    bulk::references(&ws, planned.id, &[seed], "modified").await?;
    let callers = bulk::nodes(&ws, "caller", 2_100, None).await?;
    let other = bulk::graph(&ws, a.issues[1].id, "Callers").await?;
    let calls: Vec<(u64, u64)> = callers.iter().map(|caller| (*caller, seed)).collect();
    bulk::edges(&ws, other.id, &calls, "calls").await?;
    let result = payload(
        &call_tool(
            &app,
            &a.user,
            "graphs-impact",
            json!({ "graph_id": planned.id, "depth": 3 }),
        )
        .await,
    );
    assert_eq!(result["affected"].as_array().unwrap().len(), 2_000);
    assert_eq!(result["summary"]["affected"], 2_000);
    assert_eq!(result["truncated"], true);
    // Under the cap: no key.
    let small = bulk::graph(&ws, a.issues[2].id, "Small").await?;
    bulk::references(&ws, small.id, &[callers[0]], "removed").await?;
    let result = payload(&call_tool(&app, &a.user, "graphs-impact", json!({ "graph_id": small.id })).await);
    assert!(result.get("truncated").is_none(), "{result}");
    Ok(())
}

/// Fix round 1 (review I2): the collision rows are cut newest graph first, so the cap keeps recent
/// (likely open) work. 401 graphs of a finished issue reference 50 seeds (20,050 rows, past the
/// 20,000 cap); one newer graph of open work references one seed: it is reported, the answer says
/// it was cut, and the finished work is left out.
#[laravel::test]
async fn the_collision_cap_keeps_the_newest_graphs(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let done = issue_in(&a, 4, 10, "Finished").await?;
    let seeds = bulk::nodes(&ws, "hot", 50, None).await?;
    let planned = bulk::graph(&ws, a.issues[0].id, "Planned").await?;
    bulk::references(&ws, planned.id, &seeds, "modified").await?;
    for n in 0..401 {
        let old = bulk::graph(&ws, done.id, &format!("Old {n:03}")).await?;
        bulk::references(&ws, old.id, &seeds, "read").await?;
    }
    let open = bulk::graph(&ws, a.issues[1].id, "Open work").await?;
    bulk::references(&ws, open.id, &seeds[..1], "modified").await?;
    let result = payload(
        &call_tool(
            &app,
            &a.user,
            "graphs-impact",
            json!({ "graph_id": planned.id, "depth": 1 }),
        )
        .await,
    );
    let collisions = result["collisions"].as_array().unwrap();
    assert_eq!(collisions.len(), 1, "{}", result["collisions"]);
    assert_eq!(collisions[0]["graph"], "Open work");
    assert_eq!(collisions[0]["owner"]["identifier"], format!("{}-2", a.team.key));
    assert_eq!(result["truncated"], true);
    Ok(())
}

/// Fix round 1 (review m1): a path found after the walk's edge budget ran out may not be the
/// shortest, so the answer says it was cut. The start's only real neighbour is the target, and
/// 20,001 more edges (one graph, distinct relations) to a decoy exhaust the 20,000 rows.
#[laravel::test]
async fn a_path_found_after_the_edge_budget_ran_out_says_so(app: Application) -> laravel::Result<()> {
    use app::core::workspace::NewRow;
    use app::modules::graphs::models::GraphEdge;
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let graph = bulk::graph(&ws, a.issues[0].id, "Budget").await?;
    let ends = bulk::nodes(&ws, "budget", 3, None).await?;
    let (start, target, decoy) = (ends[0], ends[1], ends[2]);
    bulk::edges(&ws, graph.id, &[(start, target)], "calls").await?;
    let rows: Vec<NewRow<GraphEdge>> = (0..20_001)
        .map(|n| {
            NewRow::new()
                .set(GraphEdge::graph_id, graph.id)
                .set(GraphEdge::source_node_id, start)
                .set(GraphEdge::target_node_id, decoy)
                .set(GraphEdge::relation, format!("r{n:05}"))
        })
        .collect();
    ws.insert_all(rows).await?;
    let found = payload(
        &map(
            &app,
            &a,
            json!({ "mode": "path", "key": bulk::key("budget", 0), "to": bulk::key("budget", 1) }),
        )
        .await,
    );
    assert_eq!(found["length"], 1, "{found}");
    assert_eq!(found["truncated"], true, "{found}");
    // Within the budget: no key (a real one-step path in a fresh graph; 4.5 re-review n2).
    let small = bulk::graph(&ws, a.issues[0].id, "Near").await?;
    let near = bulk::nodes(&ws, "near", 2, None).await?;
    bulk::edges(&ws, small.id, &[(near[0], near[1])], "calls").await?;
    let near = payload(
        &map(
            &app,
            &a,
            json!({ "mode": "path", "key": bulk::key("near", 0), "to": bulk::key("near", 1) }),
        )
        .await,
    );
    assert_eq!(near["length"], 1, "{near}");
    assert!(near.get("truncated").is_none(), "{near}");
    Ok(())
}

/// Fix round 1 (review m3): `for_graph` reads at most 20,000 references and 20,000 edges of the graph
/// and draws at most 5,000 nodes (graphs written by PHP are not bound by the ingest's caps, D62);
/// `truncated: true` only when cut.
#[laravel::test]
async fn a_drawn_graph_is_capped_like_the_map(app: Application) -> laravel::Result<()> {
    use app::modules::graphs::view::for_graph;
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let wide = bulk::graph(&ws, a.issues[0].id, "Wide").await?;
    let nodes = bulk::nodes(&ws, "drawn", 5_001, None).await?;
    bulk::references(&ws, wide.id, &nodes, "read").await?;
    let drawn = for_graph(&ws, &wide).await?;
    assert_eq!(drawn["nodes"].as_array().unwrap().len(), 5_000);
    assert_eq!(drawn["truncated"], true);
    let small = bulk::graph(&ws, a.issues[1].id, "Small").await?;
    bulk::references(&ws, small.id, &nodes[..2], "read").await?;
    let drawn = for_graph(&ws, &small).await?;
    assert_eq!(drawn["nodes"].as_array().unwrap().len(), 2);
    assert!(drawn.get("truncated").is_none(), "{drawn}");
    Ok(())
}

#[laravel::test]
async fn the_map_draws_at_most_5000_nodes_and_reads_at_most_20000_rows(app: Application) -> laravel::Result<()> {
    use app::modules::graphs::view::for_map;
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let wide = bulk::graph(&ws, a.issues[0].id, "Wide").await?;
    let nodes = bulk::nodes(&ws, "wide", 5_001, None).await?;
    bulk::references(&ws, wide.id, &nodes, "read").await?;
    let of = |graph: u64| app::modules::graphs::models::Graph::id.eq(graph);
    let map = for_map(&ws, of(wide.id), None).await?;
    assert_eq!(map["nodes"].as_array().unwrap().len(), 5_000);
    assert_eq!(map["stats"]["truncated"], true);
    assert_eq!(map["stats"]["graphs"], 1);

    let dense = bulk::graph(&ws, a.issues[1].id, "Dense").await?;
    let ends = bulk::nodes(&ws, "dense", 150, None).await?;
    let mut pairs = Vec::new();
    for source in &ends {
        for target in &ends {
            if source != target && pairs.len() < 20_001 {
                pairs.push((*source, *target));
            }
        }
    }
    bulk::edges(&ws, dense.id, &pairs, "calls").await?;
    let map = for_map(&ws, of(dense.id), None).await?;
    assert_eq!(map["stats"]["truncated"], true, "20,001 edge rows");
    assert_eq!(
        map["links"].as_array().unwrap().len(),
        20_000,
        "the edges read, each between drawn nodes"
    );
    bulk::references(&ws, dense.id, &ends[..1], "read").await?;
    let small = bulk::graph(&ws, a.issues[2].id, "Small").await?;
    bulk::references(&ws, small.id, &ends[..2], "read").await?;
    let map = for_map(&ws, of(small.id), None).await?;
    assert!(map["stats"].get("truncated").is_none(), "{}", map["stats"]);
    Ok(())
}

#[laravel::test]
async fn a_corrupt_cycle_of_parents_ends(app: Application) -> laravel::Result<()> {
    use app::modules::graphs::models::Graph;
    use app::modules::graphs::view::{for_graph, for_map};
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let pair = bulk::nodes(&ws, "cycle", 2, None).await?;
    let (first, second) = (pair[0], pair[1]);
    laravel::db::query!("UPDATE graph_nodes SET parent_node_id = {second} WHERE id = {first}")
        .update()
        .await?;
    laravel::db::query!("UPDATE graph_nodes SET parent_node_id = {first} WHERE id = {second}")
        .update()
        .await?;
    let graph = bulk::graph(&ws, a.issues[0].id, "Cycle").await?;
    bulk::references(&ws, graph.id, &pair[..1], "read").await?;
    let drawn = for_graph(&ws, &graph).await?;
    assert_eq!(drawn["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(
        drawn["links"].as_array().unwrap().len(),
        2,
        "two contains links: {drawn}"
    );
    let merged = for_map(&ws, Graph::id.eq(graph.id), None).await?;
    assert_eq!(merged["stats"]["nodes"], 2);
    let described = payload(&map(&app, &a, json!({ "mode": "node", "key": bulk::key("cycle", 0) })).await);
    assert_eq!(
        described["contains"].as_array().unwrap().len(),
        2,
        "two levels: {described}"
    );
    let around = payload(
        &map(
            &app,
            &a,
            json!({ "mode": "neighbors", "key": bulk::key("cycle", 0), "depth": 3 }),
        )
        .await,
    );
    assert_eq!(around["neighbors"], json!([]));
    Ok(())
}

/// PHP's `GraphView::forGraph` and `forMap` on the Task's view (the web routes of Task 4.6 serve
/// them): this graph's reference texts, `change` and `graphs` per node, ancestors drawn, edges with
/// weight 1 then `contains` links; on the map, weights by graphs and the oldest edge's label. Port
/// orders (D83): nodes by id, links by source, target, relation, then `contains` by source, target.
#[laravel::test]
async fn the_view_draws_a_graph_and_merges_the_map(app: Application) -> laravel::Result<()> {
    use app::modules::graphs::models::{Graph, GraphNode};
    use app::modules::graphs::view::{for_graph, for_map, summary_of};
    let seed = seed_map(&app).await?;
    let ws = seed.a.door().await?;
    let checkout = ws
        .query::<Graph>()
        .filter(Graph::title.eq("Checkout"))
        .first()
        .await?
        .unwrap();
    let drawn = for_graph(&ws, &checkout).await?;
    let nodes = drawn["nodes"].as_array().unwrap();
    let ids: Vec<u64> = nodes.iter().map(|node| node["id"].as_u64().unwrap()).collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]), "nodes by id: {ids:?}");
    let charge = nodes
        .iter()
        .find(|node| node["key"] == "open-aims:app/Billing/Billing.php#Billing::charge")
        .unwrap();
    assert_eq!(charge["change"], "modified");
    assert_eq!(charge["summary"], "Runs charge", "this graph's reference text");
    assert_eq!(charge["graphs"], 2, "Checkout and Invoices reference it");
    assert_eq!(charge["label"], "Billing::charge");
    let keys: Vec<&String> = charge.as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        [
            "id",
            "key",
            "kind",
            "label",
            "file",
            "language",
            "namespace",
            "class",
            "class_type",
            "function",
            "signature",
            "visibility",
            "resource_type",
            "resource_name",
            "context",
            "role",
            "change",
            "description",
            "purpose",
            "summary",
            "parent_id",
            "graphs",
        ]
    );
    let links = drawn["links"].as_array().unwrap();
    let edges: Vec<&Value> = links.iter().filter(|link| link["relation"] != "contains").collect();
    assert_eq!(edges.len(), 2);
    assert!(edges.iter().all(|link| link["weight"] == 1));
    let contains: Vec<(u64, u64)> = links
        .iter()
        .filter(|link| link["relation"] == "contains")
        .map(|link| (link["source"].as_u64().unwrap(), link["target"].as_u64().unwrap()))
        .collect();
    assert!(contains.windows(2).all(|pair| pair[0] < pair[1]), "{contains:?}");
    assert_eq!(
        links.last().unwrap()["relation"],
        "contains",
        "edges first, then contains"
    );
    assert_eq!(summary_of(&checkout)["title"], "Checkout");

    // The merged map of the workspace: `charge` is drawn by two graphs and called by two callers.
    let everything = Graph::id.gt(0_u64);
    let merged = for_map(&ws, everything, None).await?;
    assert_eq!(merged["stats"]["graphs"], 3);
    let charge_id = GraphNode::query()
        .filter(GraphNode::key.eq("open-aims:app/Billing/Billing.php#Billing::charge"))
        .value(GraphNode::id)
        .await?
        .unwrap();
    let into_charge: Vec<&Value> = merged["links"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|link| link["target"] == charge_id && link["relation"] == "calls")
        .collect();
    assert_eq!(into_charge.len(), 2, "two callers, each drawn once");
    let node = merged["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == charge_id)
        .unwrap();
    assert_eq!(node["graphs"], 2);
    assert_eq!(node["change"], Value::Null, "no reference on the map");
    let frontend = for_map(&ws, Graph::id.gt(0_u64), Some("frontend")).await?;
    assert!(
        frontend["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|node| node["context"] == "frontend"),
        "{frontend}"
    );
    Ok(())
}

// ---- roles (D75: read tools answer every role) ----------------------------------------------

#[laravel::test]
async fn every_role_reads_the_map_and_the_impact(app: Application) -> laravel::Result<()> {
    let seed = seed_impact(&app).await?;
    for role in ["admin", "member", "guest"] {
        let user = create!(app::models::User::factory() {}).await?;
        join(&seed.a.workspace, &user, role).await?;
        let mapped = call_tool(&app, &user, "graphs-map", json!({ "mode": "hotspots" })).await;
        assert_eq!(mapped["isError"], false, "{role}: {mapped}");
        let impacted = call_tool(&app, &user, "graphs-impact", json!({ "graph_id": seed.planned })).await;
        assert_eq!(impacted["isError"], false, "{role}: {impacted}");
        assert_eq!(payload(&impacted)["graph"]["id"], seed.planned, "{role}");
    }
    let _ = call;
    Ok(())
}
