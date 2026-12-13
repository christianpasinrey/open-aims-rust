//! What `graphs-attach` sends to the database, with the process-wide statement hooks (one test, one
//! binary: a second test would see the first one's statements):
//!
//! * lock order (D63): the owner row `FOR UPDATE` is the first statement of the outermost
//!   transaction, before any read of `graphs` or `graph_nodes`;
//! * statements: an attach of 30 functions and one of 300 send the same statements (the nodes are
//!   read and inserted in chunks of 500, per level); a re-attach sends the same reads and inserts,
//!   and one point `UPDATE` per stale node and one point `DELETE` per old reference and edge (Task
//!   4.7 fix round 1, I3: an `IN` list over a large share of a small table is planned as a scan that
//!   locks every row it reads); an identical second attach under a frozen clock updates no node, one
//!   changed function updates exactly that node;
//! * atomicity: a failure forced right after the first node insert leaves nothing (no graph, node,
//!   reference or edge).

mod support;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference};
use app::modules::projects::models::{Project, ProjectMilestone};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call, call_tool};
use support::two_workspaces;

/// Every statement (lower case) since the last [`take`], and `begin {level}` when a transaction or
/// savepoint starts.
static STATEMENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FAIL_AFTER_NODE_INSERT: AtomicBool = AtomicBool::new(false);
static REFUSE_NEXT: AtomicBool = AtomicBool::new(false);

fn take() -> Vec<String> {
    std::mem::take(&mut *STATEMENTS.lock().unwrap())
}

/// A graph of `functions` functions, at most 100 per reference (PHP's per-reference limit), each
/// reference a class with an edge from its first function to the class.
fn graph(title: &str, functions: usize, summary: &str) -> Value {
    let references: Vec<Value> = (0..functions.div_ceil(100))
        .map(|r| {
            let count = (functions - r * 100).min(100);
            json!({
                "id": format!("r{r}"), "file": format!("src/R{r}.php"), "context": "backend", "role": "model",
                "change": "modified", "namespace": "App", "class": format!("R{r}"), "class_type": "class",
                "description": "d", "purpose": "p", "summary": "s",
                "functions": (0..count).map(|f| json!({
                    "name": format!("f{f}"), "signature": format!("f{f}()"), "visibility": "public",
                    "summary": if r == 0 && f == 0 { summary.to_owned() } else { "s".to_owned() },
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let edges: Vec<Value> = (0..functions.div_ceil(100))
        .map(|r| json!({ "from": format!("r{r}#f0"), "to": format!("r{r}"), "relation": "uses" }))
        .collect();
    json!({
        "owner_type": "issue", "owner": "AAA-1", "title": title, "summary": "s", "stage": "planned",
        "repo": "acme", "ref": "main", "references": references, "edges": edges,
    })
}

fn kind(statement: &str) -> Option<&'static str> {
    // A statement of point locks is a `UNION ALL` of parenthesised selects (Task 4.7 fix round 1).
    let statement = statement.strip_prefix("query: ")?.trim_start_matches('(');
    Some(if statement.starts_with("select") {
        "read"
    } else if statement.starts_with("insert") {
        "insert"
    } else if statement.starts_with("update") {
        "update"
    } else if statement.starts_with("delete") {
        "delete"
    } else {
        "other"
    })
}

fn count(statements: &[String], what: &str) -> usize {
    statements
        .iter()
        .filter(|statement| kind(statement) == Some(what))
        .count()
}

fn touching(statements: &[String], what: &str, table: &str) -> usize {
    statements
        .iter()
        .filter(|statement| kind(statement) == Some(what) && statement.contains(&format!("`{table}`")))
        .count()
}

#[laravel::test]
async fn graphs_attach_locks_the_owner_first_sends_a_fixed_number_of_statements_and_writes_atomically(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    app.travel_to("2026-01-15T12:00:00Z".parse::<laravel::time::Timestamp>().unwrap());
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        if REFUSE_NEXT.swap(false, Ordering::SeqCst) {
            return Err(laravel::Error::msg("injected failure after the first node insert"));
        }
        if FAIL_AFTER_NODE_INSERT.load(Ordering::SeqCst) && sql.starts_with("insert into `graph_nodes`") {
            FAIL_AFTER_NODE_INSERT.store(false, Ordering::SeqCst);
            REFUSE_NEXT.store(true, Ordering::SeqCst);
        }
        STATEMENTS.lock().unwrap().push(format!("query: {sql}"));
        Ok(())
    });
    db::manager().before_starting_transaction(|_, level| {
        STATEMENTS.lock().unwrap().push(format!("begin {level}"));
        Ok(())
    });

    // ---- atomicity: the first node insert goes through, the statement after it fails ----
    take();
    FAIL_AFTER_NODE_INSERT.store(true, Ordering::SeqCst);
    let failed = call(&app, &a.user, "graphs-attach", graph("Atomic", 30, "s")).await;
    assert_eq!(failed["error"]["code"], -32603, "{failed}");
    let statements = take();
    assert!(
        statements
            .iter()
            .any(|statement| statement.starts_with("query: insert into `graph_nodes`")),
        "the node insert ran: {statements:#?}"
    );
    assert_eq!(
        (
            Graph::query().count().await?,
            GraphNode::query().count().await?,
            GraphReference::query().count().await?,
            GraphEdge::query().count().await?,
        ),
        (0, 0, 0, 0),
        "nothing of the failed attach is left"
    );

    // ---- lock order: the owner first ----
    take();
    let first = call_tool(&app, &a.user, "graphs-attach", graph("Thirty", 30, "s")).await;
    assert_eq!(first["isError"], false, "{first}");
    let thirty = take();
    let level = |statement: &String| {
        statement
            .strip_prefix("begin ")
            .map(|level| level.parse::<usize>().unwrap())
    };
    let outermost = thirty.iter().filter_map(level).min().expect("a transaction");
    let begin = thirty
        .iter()
        .position(|statement| level(statement) == Some(outermost))
        .unwrap();
    let opening = thirty[begin + 1..]
        .iter()
        .find(|statement| statement.starts_with("query: "))
        .unwrap();
    assert!(
        opening.starts_with("query: select") && opening.contains("from `issues`") && opening.ends_with("for update"),
        "the owner lock opens the transaction: {opening}"
    );
    let before_begin = &thirty[..begin];
    assert!(
        before_begin
            .iter()
            .all(|statement| !statement.contains("`graphs`") || !statement.contains("insert")),
        "nothing written before the transaction"
    );

    // ---- lock order of the other owners (review 4.3 m3): a project's row first; for a milestone,
    //      its project's row by key first (no subquery, so no read view opens before the wait ends,
    //      I3), then the milestone (the order of every project write, I2) ----
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "locked" }).await?;
    let milestone = create!(ProjectMilestone::factory() { project_id: project.id, name: "M" }).await?;
    let locks_of = |statements: &[String]| -> Vec<String> {
        let outermost = statements.iter().filter_map(level).min().expect("a transaction");
        let begin = statements
            .iter()
            .position(|statement| level(statement) == Some(outermost))
            .unwrap();
        statements[begin + 1..]
            .iter()
            .filter(|statement| statement.starts_with("query: "))
            .take(2)
            .cloned()
            .collect()
    };
    for (owner_type, owner, tables) in [
        ("project", "locked".to_owned(), ["projects", "graphs"]),
        (
            "milestone",
            milestone.id.to_string(),
            ["projects", "project_milestones"],
        ),
    ] {
        let mut arguments = graph("Owner", 1, "s");
        arguments["owner_type"] = json!(owner_type);
        arguments["owner"] = json!(owner);
        take();
        let answer = call_tool(&app, &a.user, "graphs-attach", arguments).await;
        assert_eq!(answer["isError"], false, "{owner_type}: {answer}");
        let first_two = locks_of(&take());
        assert!(
            first_two[0].contains(&format!("from `{}`", tables[0]))
                && first_two[0].contains(&format!("`{}`.`id` = ?", tables[0]))
                && first_two[0].ends_with("for update"),
            "{owner_type}: the project lock by key opens the transaction: {first_two:#?}"
        );
        assert!(
            first_two[1].contains(&format!("from `{}`", tables[1])),
            "{owner_type}: then {}: {first_two:#?}",
            tables[1]
        );
        if owner_type == "milestone" {
            assert!(first_two[1].ends_with("for update"), "the milestone is locked second");
        }
    }
    take();

    // ---- statements: 30 and 300 functions alike (both under one chunk of 500 per level) ----
    let second = call_tool(&app, &a.user, "graphs-attach", graph("Three hundred", 300, "s")).await;
    assert_eq!(second["isError"], false, "{second}");
    let three_hundred = take();
    // `R0` (its file, class and 30 functions) already exists from "Thirty": the second create locks
    // those 32 nodes in its one `lock_all` sweep (Task 4.5); the first had nothing to lock.
    let sweeps = |statements: &[String]| {
        statements
            .iter()
            .filter(|statement| statement.contains("from `graph_nodes`") && statement.contains("for update"))
            .count()
    };
    assert_eq!((sweeps(&thirty), sweeps(&three_hundred)), (0, 1), "{three_hundred:#?}");
    for what in ["read", "insert", "update", "delete"] {
        let sweep = usize::from(what == "read");
        assert_eq!(
            count(&thirty, what),
            count(&three_hundred, what) - sweep,
            "{what}s of a create: 30 functions {thirty:#?} 300 functions {three_hundred:#?}"
        );
    }
    // Nodes: one read of the payload's 500-key chunk, then per level one insert and one read back.
    assert_eq!(
        touching(&three_hundred, "insert", "graph_nodes"),
        3,
        "{three_hundred:#?}"
    );
    assert_eq!(touching(&three_hundred, "insert", "graph_references"), 1);
    assert_eq!(touching(&three_hundred, "insert", "graph_edges"), 1);
    assert_eq!(touching(&three_hundred, "update", "graph_nodes"), 0);

    // ---- replacing: an identical attach at the same instant changes no node; one changed summary
    //      updates that node only. The old references and edges go one DELETE per 500 rows
    //      (`force_delete_owned_by`, review 4.3 I4) ----
    let same = call_tool(&app, &a.user, "graphs-attach", graph("Thirty", 30, "s")).await;
    assert_eq!(same["isError"], false, "{same}");
    let identical = take();
    assert_eq!(touching(&identical, "update", "graph_nodes"), 0, "{identical:#?}");
    assert_eq!(touching(&identical, "insert", "graph_nodes"), 0);
    assert_eq!(touching(&identical, "update", "graphs"), 1, "version + 1");
    // 32 references (file, class, 30 functions) and 1 edge: one point delete per row (Task 4.7 fix
    // round 1, I3).
    assert_eq!(touching(&identical, "delete", "graph_references"), 32);
    assert_eq!(touching(&identical, "delete", "graph_edges"), 1);

    // ---- a moving clock (review 4.3 I4: the frozen clock hid one write per existing node). The
    //      reads and inserts of a re-attach do not grow with the graph (a fixed handful plus one per
    //      500 rows); since Task 4.7 fix round 1 (I3) every stale node is stamped and every old
    //      reference and edge deleted by a point statement of its own; a node is written by itself
    //      only when one of its values changed ----
    let mut moving = Vec::new();
    // (nodes = references, edges) of each graph: a file and a class per 100 functions.
    for (minute, title, functions, nodes, edges) in [(1, "Thirty", 30, 32, 1), (2, "Three hundred", 300, 306, 3)] {
        app.travel_to(
            format!("2026-01-15T12:{minute:02}:00Z")
                .parse::<laravel::time::Timestamp>()
                .unwrap(),
        );
        let again = call_tool(&app, &a.user, "graphs-attach", graph(title, functions, "s")).await;
        assert_eq!(again["isError"], false, "{again}");
        let statements = take();
        assert_eq!(
            touching(&statements, "update", "graph_nodes"),
            nodes,
            "{title}: one point touch per node: {statements:#?}"
        );
        assert_eq!(touching(&statements, "delete", "graph_references"), nodes);
        assert_eq!(touching(&statements, "delete", "graph_edges"), edges);
        moving.push(statements);
    }
    for what in ["read", "insert"] {
        assert_eq!(
            count(&moving[0], what),
            count(&moving[1], what),
            "{what}s of a re-attach under a moving clock: 30 and 300 functions"
        );
    }
    assert_eq!(count(&moving[1], "update") - count(&moving[0], "update"), 306 - 32);
    assert_eq!(
        count(&moving[1], "delete") - count(&moving[0], "delete"),
        (306 + 3) - (32 + 1)
    );
    let node = GraphNode::query()
        .filter(GraphNode::key.eq("acme:src/R2.php#R2::f99"))
        .first()
        .await?
        .unwrap();
    assert_eq!(node.last_referenced_at.unwrap().to_string(), "2026-01-15T12:02:00Z");

    // ---- the worst case of functions at the D62 cap: 2,000 functions (20 references of 100) ----
    app.travel_to("2026-01-15T12:03:00Z".parse::<laravel::time::Timestamp>().unwrap());
    let big = call_tool(&app, &a.user, "graphs-attach", graph("Cap", 2000, "s")).await;
    assert_eq!(big["isError"], false, "{big}");
    let big_create = take();
    app.travel_to("2026-01-15T12:04:00Z".parse::<laravel::time::Timestamp>().unwrap());
    let big = call_tool(&app, &a.user, "graphs-attach", graph("Cap", 2000, "s")).await;
    assert_eq!(big["isError"], false, "{big}");
    let big_replace = take();
    // 2,040 nodes: 5 chunks of reads and of point locks; one point touch per node and one point
    // delete per reference and edge (Task 4.7 fix round 1, I3).
    assert_eq!(
        touching(&big_replace, "update", "graph_nodes"),
        2040,
        "{big_replace:#?}"
    );
    assert_eq!(touching(&big_replace, "delete", "graph_references"), 2040);
    assert_eq!(touching(&big_replace, "delete", "graph_edges"), 20);
    println!(
        "moving clock: re-attach of 30 functions {} statements, of 300 {}; 2,000 functions: create {}, re-attach {}",
        moving[0].len(),
        moving[1].len(),
        big_create.len(),
        big_replace.len()
    );
    app.travel_to("2026-01-15T12:04:00Z".parse::<laravel::time::Timestamp>().unwrap());

    println!(
        "statements: create of 30 functions {} ({} reads), of 300 functions {} ({} reads); identical replace of 30 {}",
        thirty.len(),
        count(&thirty, "read"),
        three_hundred.len(),
        count(&three_hundred, "read"),
        identical.len()
    );

    let changed = call_tool(&app, &a.user, "graphs-attach", graph("Thirty", 30, "changed")).await;
    assert_eq!(changed["isError"], false, "{changed}");
    let one_change = take();
    // The changed node is locked and stamped in the one sweep (review 4.3 fix 1 N3), then written:
    // two `UPDATE`s of `graph_nodes`, the sweep's naming that node alone; no other node is written.
    let updates: Vec<&String> = one_change
        .iter()
        .filter(|statement| statement.starts_with("query: update `graph_nodes`"))
        .collect();
    assert_eq!(updates.len(), 2, "{one_change:#?}");
    assert!(
        updates.iter().all(|statement| !statement.contains("in (?, ?")),
        "one node only: {updates:#?}"
    );
    // The sweep (a lock by key ascending) comes before any node insert or per-node write.
    let sweep = one_change
        .iter()
        .position(|statement| statement.contains("from `graph_nodes`") && statement.contains("for update"))
        .expect("the sweep's lock");
    let first_update = one_change
        .iter()
        .position(|statement| statement.starts_with("query: update `graph_nodes`"))
        .unwrap();
    assert!(sweep < first_update);
    let node = GraphNode::query()
        .filter(GraphNode::key.eq("acme:src/R0.php#R0::f0"))
        .first()
        .await?
        .unwrap();
    assert_eq!(node.summary.as_deref(), Some("changed"));

    // ---- Task 4.5 (review 4.4, carried m1): every existing node the attach names is locked in ONE
    //      ascending sweep before the references are written, the nodes it does not write included:
    //      here, at the same instant, the 32 planned nodes (none changed, none re-stamped) and an
    //      edge endpoint of another graph (`acme:src/R1.php`) ----
    let mut extra = graph("Thirty", 30, "changed");
    extra["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "from": "r0", "to": "acme:src/R1.php", "relation": "uses" }));
    let answer = call_tool(&app, &a.user, "graphs-attach", extra).await;
    assert_eq!(answer["isError"], false, "{answer}");
    let unwritten = take();
    assert_eq!(touching(&unwritten, "update", "graph_nodes"), 0, "{unwritten:#?}");
    let locks: Vec<usize> = unwritten
        .iter()
        .enumerate()
        .filter(|(_, statement)| statement.contains("from `graph_nodes`") && statement.contains("for update"))
        .map(|(at, _)| at)
        .collect();
    assert_eq!(locks.len(), 1, "one sweep: {unwritten:#?}");
    let sweep = &unwritten[locks[0]];
    // One point lock per node, by key alone (Task 4.7 fix round 1, I3).
    assert!(!sweep.contains("`workspace_id` ="), "by key alone: {sweep}");
    assert_eq!(
        sweep.matches("where `graph_nodes`.`id` = ? for update").count(),
        33,
        "32 planned nodes and the endpoint: {sweep}"
    );
    let references = unwritten
        .iter()
        .position(|statement| statement.starts_with("query: insert into `graph_references`"))
        .unwrap();
    assert!(
        locks[0] < references,
        "the sweep comes before the references are written"
    );
    Ok(())
}
