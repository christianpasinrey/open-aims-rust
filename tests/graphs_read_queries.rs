//! What `graphs-list`, `graphs-get` and `graphs-delete` send to the database, with the process-wide
//! statement hooks (one test, one binary: a second test would see the first one's statements):
//!
//! * statements: `graphs-list` of an owner with 1 and with 21 graphs, and `graphs-get` of a graph
//!   with 1 and with 21 references and edges, send the same number of statements;
//! * `graphs-delete`: the graph lock is the first statement of its root transaction;
//! * atomicity: a failure forced on the graph's `DELETE` (after the walk of its edges and
//!   references; the references and edges go with it by the schema's cascades, so no statement
//!   writes before it) leaves the graph, its references and its edges in place. A pin: there is no
//!   earlier write a broken transaction could leave behind.

mod support;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call, call_tool, payload};
use support::two_workspaces;

static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FAIL_AFTER_EDGES: AtomicBool = AtomicBool::new(false);
static EDGES_SEEN: AtomicBool = AtomicBool::new(false);

fn take() -> Vec<String> {
    std::mem::take(&mut *STATEMENTS.lock().unwrap())
}

fn queries(statements: &[String]) -> usize {
    statements
        .iter()
        .filter(|statement| statement.starts_with("query: "))
        .count()
}

/// A graph of `size` file references, each with an edge to the next (the last to the first).
fn graph(title: &str, size: usize) -> Value {
    let references: Vec<Value> = (0..size)
        .map(|r| {
            json!({
                "id": format!("r{r}"), "file": format!("src/R{r}.php"), "context": if r % 2 == 0 { "backend" } else { "tests" },
                "role": "model", "change": "modified", "description": "d", "purpose": "p", "summary": "s",
                "functions": [],
            })
        })
        .collect();
    let edges: Vec<Value> = (0..size)
        .map(|r| json!({ "from": format!("r{r}"), "to": format!("r{}", (r + 1) % size), "relation": "uses" }))
        .collect();
    json!({
        "owner_type": "issue", "owner": "AAA-1", "title": title, "summary": "s", "stage": "planned",
        "repo": "acme", "ref": "main", "references": references, "edges": edges,
    })
}

#[laravel::test]
async fn graphs_read_tools_send_a_fixed_number_of_statements_and_delete_atomically(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    app.travel_to("2026-01-15T12:00:00Z".parse::<laravel::time::Timestamp>().unwrap());
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        if FAIL_AFTER_EDGES.load(Ordering::SeqCst) {
            if sql.contains("`graph_edges`") {
                EDGES_SEEN.store(true, Ordering::SeqCst);
            }
            // The graph's own DELETE, the last statement, after the walk of its edges and references.
            // (Task 4.7 fix round 2: the door's DELETE carries a primary-key hint after the verb.)
            if EDGES_SEEN.load(Ordering::SeqCst) && sql.starts_with("delete") && sql.contains("from `graphs`") {
                FAIL_AFTER_EDGES.store(false, Ordering::SeqCst);
                EDGES_SEEN.store(false, Ordering::SeqCst);
                return Err(laravel::Error::msg("injected failure after the edges"));
            }
        }
        STATEMENTS.lock().unwrap().push(format!("query: {sql}"));
        Ok(())
    });
    db::manager().before_starting_transaction(|_, level| {
        STATEMENTS.lock().unwrap().push(format!("begin {level}"));
        Ok(())
    });
    let issue = "AAA-1";
    let list = async || {
        take();
        let answer = call_tool(
            &app,
            &a.user,
            "graphs-list",
            json!({ "owner_type": "issue", "owner": issue }),
        )
        .await;
        (payload(&answer), take())
    };

    // ---- graphs-list at 1 and 21 graphs ----
    call_tool(&app, &a.user, "graphs-attach", graph("G00", 3)).await;
    let (one, at_one) = list().await;
    assert_eq!(one["count"], 1, "{one}");
    for n in 1..21 {
        call_tool(&app, &a.user, "graphs-attach", graph(&format!("G{n:02}"), 3)).await;
    }
    let (many, at_many) = list().await;
    assert_eq!(many["count"], 21);
    assert_eq!(many["graphs"][20]["contexts"], json!(["backend", "tests"]));
    assert_eq!(many["graphs"][20]["references"], 3);
    assert_eq!(many["graphs"][20]["edges"], 3);
    assert_eq!(queries(&at_one), queries(&at_many), "{at_one:#?} {at_many:#?}");
    // Review 4.4 m2: a list shorter than the cap is its own count (one snapshot); the `COUNT` runs
    // only for a full list (the cap case of `graphs_ingest.rs`).
    let counts = |statements: &[String]| {
        statements
            .iter()
            .filter(|statement| statement.starts_with("query: select count("))
            .count()
    };
    assert_eq!((counts(&at_one), counts(&at_many)), (0, 0), "{at_many:#?}");

    // ---- graphs-get at 1 and 21 references and edges ----
    let get = async |title: &str, size: usize| {
        let made = call_tool(&app, &a.user, "graphs-attach", graph(title, size)).await;
        let id = payload(&made)["id"].clone();
        take();
        let answer = call_tool(&app, &a.user, "graphs-get", json!({ "id": id })).await;
        (payload(&answer), take())
    };
    let (small, at_small) = get("Small", 1).await;
    assert_eq!(small["references"].as_array().unwrap().len(), 1);
    assert_eq!(small["edges"].as_array().unwrap().len(), 1);
    let (big, at_big) = get("Big", 21).await;
    assert_eq!(big["references"].as_array().unwrap().len(), 21);
    assert_eq!(big["edges"].as_array().unwrap().len(), 21);
    assert_eq!(queries(&at_small), queries(&at_big), "{at_small:#?} {at_big:#?}");

    // ---- graphs-delete: the graph lock opens the root; a failure after the edges leaves all ----
    let target = Graph::query().filter(Graph::title.eq("Big")).first().await?.unwrap();
    let rows = async || -> laravel::Result<[u64; 4]> {
        Ok([
            Graph::query().count().await?,
            GraphReference::query().count().await?,
            GraphEdge::query().count().await?,
            GraphNode::query().count().await?,
        ])
    };
    let before = rows().await?;
    take();
    FAIL_AFTER_EDGES.store(true, Ordering::SeqCst);
    let failed = call(
        &app,
        &a.user,
        "graphs-delete",
        json!({ "id": target.id, "confirm": true }),
    )
    .await;
    let failing = take();
    assert_eq!(failed["error"]["code"], -32603, "{failed} {failing:#?}");
    assert_eq!(
        rows().await?,
        before,
        "nothing of the failed delete is left: {failing:#?}"
    );

    take();
    let deleted = call_tool(
        &app,
        &a.user,
        "graphs-delete",
        json!({ "id": target.id, "confirm": true }),
    )
    .await;
    assert_eq!(payload(&deleted)["deleted"], true, "{deleted}");
    let statements = take();
    let level = |statement: &String| {
        statement
            .strip_prefix("begin ")
            .map(|level| level.parse::<usize>().unwrap())
    };
    let outermost = statements.iter().filter_map(level).min().expect("a transaction");
    let begin = statements
        .iter()
        .position(|statement| level(statement) == Some(outermost))
        .unwrap();
    let opening = statements[begin + 1..]
        .iter()
        .find(|statement| statement.starts_with("query: "))
        .unwrap();
    assert!(
        opening.contains("from `graphs`") && opening.ends_with("for update"),
        "the graph lock opens the transaction: {opening}"
    );
    let after = rows().await?;
    assert_eq!(
        [after[0], after[1], after[2], after[3]],
        [before[0] - 1, before[1] - 21, before[2] - 21, before[3]],
        "the graph, its references and its edges go; the nodes stay"
    );
    println!(
        "statements: graphs-list {} (1 graph) / {} (21 graphs); graphs-get {} (1) / {} (21); graphs-delete {}",
        queries(&at_one),
        queries(&at_many),
        queries(&at_small),
        queries(&at_big),
        queries(&statements),
    );
    Ok(())
}
