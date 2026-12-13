//! What `graphs-map` and `graphs-impact` send to the database, with the process-wide statement
//! hooks (one test, one binary): every mode and the impact send as many statements for a world of
//! 3 as for one of 30 rows per level (callers, readers, children, referencing graphs, collisions):
//! a constant number per BFS level, independent of the rows each level reads.

mod support;

use std::sync::Mutex;

use app::core::workspace::{CurrentWorkspace, NewRow};
use app::modules::graphs::keys;
use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference, OWNER_ISSUE, OWNER_PROJECT};
use app::modules::projects::models::Project;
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

fn queries(statements: &[String]) -> usize {
    statements.len()
}

async fn nodes(
    ws: &CurrentWorkspace,
    specs: &[(String, &str, Option<u64>, Option<&str>)],
) -> laravel::Result<Vec<u64>> {
    let rows: Vec<NewRow<GraphNode>> = specs
        .iter()
        .map(|(key, kind, parent, namespace)| {
            NewRow::new()
                .set(GraphNode::key_hash, keys::hash(key))
                .set(GraphNode::key, key.clone())
                .set(GraphNode::kind, (*kind).to_owned())
                .set(GraphNode::repo, "acme".to_owned())
                .set(GraphNode::parent_node_id, *parent)
                .set(GraphNode::namespace, namespace.map(str::to_owned))
                .set(GraphNode::class_name, Some(key.clone()))
                .set(GraphNode::function_name, Some(key.clone()))
        })
        .collect();
    ws.insert_all(rows).await?;
    let mut ids = Vec::new();
    for (key, ..) in specs {
        ids.push(
            ws.query::<GraphNode>()
                .filter(GraphNode::key_hash.eq(keys::hash(key)))
                .value(GraphNode::id)
                .await?
                .unwrap(),
        );
    }
    Ok(ids)
}

async fn graph(ws: &CurrentWorkspace, owner_type: &str, owner: u64, title: &str) -> laravel::Result<u64> {
    Ok(ws
        .create(
            Graph::create()
                .owner_type(owner_type)
                .owner_id(owner)
                .title(title)
                .summary("s")
                .stage("planned")
                .repo("acme")
                .ref_("main"),
        )
        .await?
        .id)
}

async fn reference(ws: &CurrentWorkspace, graph: u64, node: u64, change: &str, signature: &str) -> laravel::Result<()> {
    ws.insert_all(vec![
        NewRow::<GraphReference>::new()
            .set(GraphReference::graph_id, graph)
            .set(GraphReference::graph_node_id, node)
            .set(GraphReference::change, change.to_owned())
            .set(GraphReference::meta, Some(json!({ "signature": signature }))),
    ])
    .await
    .map(|_| ())
}

async fn edges(ws: &CurrentWorkspace, graph: u64, pairs: Vec<(u64, u64, &str)>) -> laravel::Result<()> {
    let rows: Vec<NewRow<GraphEdge>> = pairs
        .into_iter()
        .map(|(source, target, relation)| {
            NewRow::new()
                .set(GraphEdge::graph_id, graph)
                .set(GraphEdge::source_node_id, source)
                .set(GraphEdge::target_node_id, target)
                .set(GraphEdge::relation, relation.to_owned())
        })
        .collect();
    ws.insert_all(rows).await.map(|_| ())
}

/// A seed function `acme:S` (planned change in graph "Planned" of issue 1) with `n` classes inside
/// it (namespace `App\Count`), called by `n` callers and writing `acme:R`, which `n` readers read
/// (graph "Edges" of project `counted`); `n` graphs of issue 2 reference the seed (open work, an
/// older signature). Returns the planned graph's id.
async fn world(fixture: &WsFixture, n: usize) -> laravel::Result<u64> {
    let ws = fixture.door().await?;
    let seed = nodes(
        &ws,
        &[
            ("acme:S".to_owned(), "function", None, None),
            ("acme:R".to_owned(), "resource", None, None),
        ],
    )
    .await?;
    let (seed, resource) = (seed[0], seed[1]);
    let children: Vec<(String, &str, Option<u64>, Option<&str>)> = (0..n)
        .map(|i| (format!("acme:child{i:02}"), "class", Some(seed), Some("App\\Count")))
        .collect();
    nodes(&ws, &children).await?;
    let callers: Vec<(String, &str, Option<u64>, Option<&str>)> = (0..n)
        .map(|i| (format!("acme:caller{i:02}"), "function", None, None))
        .collect();
    let callers = nodes(&ws, &callers).await?;
    let readers: Vec<(String, &str, Option<u64>, Option<&str>)> = (0..n)
        .map(|i| (format!("acme:reader{i:02}"), "function", None, None))
        .collect();
    let readers = nodes(&ws, &readers).await?;

    let planned = graph(&ws, OWNER_ISSUE, fixture.issues[0].id, "Planned").await?;
    reference(&ws, planned, seed, "modified", "new()").await?;
    let project = create!(Project::factory() { workspace: &fixture.workspace, slug: "counted" }).await?;
    let drawn = graph(&ws, OWNER_PROJECT, project.id, "Edges").await?;
    let mut pairs: Vec<(u64, u64, &str)> = callers.iter().map(|caller| (*caller, seed, "calls")).collect();
    pairs.push((seed, resource, "writes"));
    pairs.extend(readers.iter().map(|reader| (*reader, resource, "reads")));
    edges(&ws, drawn, pairs).await?;
    reference(&ws, drawn, resource, "read", "-").await?;
    for i in 0..n {
        let other = graph(&ws, OWNER_ISSUE, fixture.issues[1].id, &format!("Other {i:02}")).await?;
        reference(&ws, other, seed, "read", "old()").await?;
    }
    Ok(planned)
}

#[laravel::test]
async fn every_mode_and_the_impact_send_a_fixed_number_of_statements(app: Application) -> laravel::Result<()> {
    let (small, big) = two_workspaces(&app).await?;
    let small_graph = world(&small, 3).await?;
    let big_graph = world(&big, 30).await?;
    db::manager().before_executing(|query| {
        STATEMENTS.lock().unwrap().push(query.sql.to_lowercase());
        Ok(())
    });

    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "node: describe",
            "graphs-map",
            json!({ "mode": "node", "key": "acme:S" }),
        ),
        (
            "node: listing",
            "graphs-map",
            json!({ "mode": "node", "namespace": "App\\Count" }),
        ),
        (
            "neighbors depth 2",
            "graphs-map",
            json!({ "mode": "neighbors", "key": "acme:S", "depth": 2 }),
        ),
        (
            "neighbors depth 3",
            "graphs-map",
            json!({ "mode": "neighbors", "key": "acme:caller00", "depth": 3 }),
        ),
        (
            "path of 3 steps",
            "graphs-map",
            json!({ "mode": "path", "key": "acme:caller00", "to": "acme:reader00" }),
        ),
        (
            "hotspots",
            "graphs-map",
            json!({ "mode": "hotspots", "kind": "function", "limit": 100 }),
        ),
        (
            "subgraph",
            "graphs-map",
            json!({ "mode": "subgraph", "project_slug": "counted" }),
        ),
        (
            "impact depth 1",
            "graphs-impact",
            json!({ "graph_id": "planned", "depth": 1 }),
        ),
        (
            "impact depth 3",
            "graphs-impact",
            json!({ "graph_id": "planned", "depth": 3 }),
        ),
    ];
    let mut report = Vec::new();
    for (what, tool, arguments) in cases {
        let mut counted = Vec::new();
        for (fixture, planned, n) in [(&small, small_graph, 3), (&big, big_graph, 30)] {
            let mut arguments = arguments.clone();
            if arguments["graph_id"] == "planned" {
                arguments["graph_id"] = json!(planned);
            }
            take();
            let answer = call_tool(&app, &fixture.user, tool, arguments).await;
            assert_eq!(answer["isError"], false, "{what} at {n}: {answer}");
            let body = payload(&answer);
            match what {
                "node: describe" => assert_eq!(body["referenced_by"].as_array().unwrap().len(), n + 1),
                "node: listing" => assert_eq!(body["count"], n),
                "neighbors depth 2" => assert_eq!(body["neighbors"].as_array().unwrap().len(), 2 * n + 1),
                "path of 3 steps" => assert_eq!(body["length"], 3),
                "subgraph" => assert_eq!(body["edges"].as_array().unwrap().len(), 2 * n + 1),
                "impact depth 3" => {
                    assert_eq!(body["summary"]["affected"], 2 * n + 1);
                    assert_eq!(body["collisions"].as_array().unwrap().len(), n);
                    assert_eq!(body["signature_changes"][0]["from"], "old()");
                }
                _ => {}
            }
            counted.push(queries(&take()));
        }
        assert_eq!(
            counted[0], counted[1],
            "{what}: statements at 3 and at 30 rows per level"
        );
        report.push(format!("{what} {}", counted[0]));
    }

    // Fix round 1 (review I1): past the `referenced_by` cap (250 more graphs reference the seed in
    // the big world: 281 in all), `describe` still sends its fixed statements, and its graph read
    // names the at most 200 graphs listed (an id list), never every graph that references the node.
    let ws = big.door().await?;
    let seed = ws
        .query::<GraphNode>()
        .filter(GraphNode::key.eq("acme:S"))
        .value(GraphNode::id)
        .await?
        .unwrap();
    for i in 0..250 {
        let more = graph(&ws, OWNER_ISSUE, big.issues[2].id, &format!("More {i:03}")).await?;
        reference(&ws, more, seed, "read", "old()").await?;
    }
    take();
    let described = call_tool(
        &app,
        &big.user,
        "graphs-map",
        json!({ "mode": "node", "key": "acme:S" }),
    )
    .await;
    let statements = take();
    let body = payload(&described);
    assert_eq!(body["referenced_by"].as_array().unwrap().len(), 200);
    assert_eq!(body["referenced_by_truncated"], true);
    let describe_small = report[0].rsplit(' ').next().unwrap().parse::<usize>().unwrap();
    assert_eq!(queries(&statements), describe_small, "{statements:#?}");
    let graph_reads: Vec<&String> = statements
        .iter()
        .filter(|statement| statement.starts_with("select `graphs`."))
        .collect();
    assert_eq!(graph_reads.len(), 1, "{statements:#?}");
    let predicate = graph_reads[0].split_once(" where ").unwrap().1;
    assert!(
        !predicate.contains("graph_references"),
        "the graphs listed, not every graph referencing the node: {}",
        graph_reads[0]
    );
    assert!(
        predicate.matches('?').count() <= 201,
        "at most the 200 graphs listed: {}",
        graph_reads[0]
    );
    println!("statements: {}", report.join("; "));
    Ok(())
}
