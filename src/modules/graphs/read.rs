//! Reading graphs (PHP: the queries of `GraphsList` and `GraphsGet`). Every read goes through the
//! door: a graph of another workspace is not found, and a node of another workspace that a corrupt
//! reference or edge names reads as no node, as PHP's scoped `belongsTo` does.

use std::collections::HashMap;

use super::models::{Graph, GraphEdge, GraphNode, GraphReference};
use crate::core::workspace::CurrentWorkspace;

/// At most this many graphs of one owner are listed (D69); the count stays exact.
pub const MAX_OWNER_GRAPHS: u64 = 500;

/// The graph `id` of this workspace (D81: by `workspace_id` alone, whatever became of its owner);
/// `None` for an id of another workspace as for one that names no graph.
pub async fn graph_by_id(ws: &CurrentWorkspace, id: u64) -> laravel::Result<Option<Graph>> {
    ws.query::<Graph>().filter(Graph::id.eq(id)).first().await
}

/// A listed graph with what `graphs-list` says about it.
#[derive(Debug, Clone)]
pub struct ListedGraph {
    pub graph: Graph,
    /// The distinct contexts of its references, in the column's collation order.
    pub contexts: Vec<String>,
    pub references: u64,
    pub edges: u64,
}

/// The graphs of one owner, at most [`MAX_OWNER_GRAPHS`] of them.
#[derive(Debug, Clone)]
pub struct OwnerGraphs {
    /// Every graph of the owner, listed or not.
    pub count: u64,
    pub graphs: Vec<ListedGraph>,
}

impl OwnerGraphs {
    /// Whether the list was cut at [`MAX_OWNER_GRAPHS`].
    pub fn truncated(&self) -> bool {
        self.count > self.graphs.len() as u64
    }
}

/// PHP's `GraphsList` queries for the owner `(owner_type, owner_id)`: its graphs ordered by `title`
/// in the column's collation (the id breaks the ties PHP leaves open), cut at [`MAX_OWNER_GRAPHS`],
/// with their reference and edge counts and contexts. Four statements whatever the owner holds: the
/// list, one grouped count per child table and one read of the contexts; a full list adds its count.
pub async fn owner_graphs(ws: &CurrentWorkspace, owner_type: &str, owner_id: u64) -> laravel::Result<OwnerGraphs> {
    let of_owner = || {
        ws.query::<Graph>()
            .filter(Graph::owner_type.eq(owner_type) & Graph::owner_id.eq(owner_id))
    };
    let graphs = of_owner()
        .order_by(Graph::title)
        .order_by(Graph::id)
        .limit(MAX_OWNER_GRAPHS)
        .get()
        .await?;
    // A list shorter than the cap is every graph (review 4.4 m2: the count and the list then come
    // from one snapshot, as PHP's `$graphs->count()`); only a full list needs its own count.
    let count = if (graphs.len() as u64) < MAX_OWNER_GRAPHS {
        graphs.len() as u64
    } else {
        of_owner().count().await?
    };
    if graphs.is_empty() {
        return Ok(OwnerGraphs {
            count,
            graphs: Vec::new(),
        });
    }
    // At most MAX_OWNER_GRAPHS ids: the list's own cap bounds every `IN` below.
    let ids: Vec<u64> = graphs.iter().map(|graph| graph.id).collect();
    let references: HashMap<u64, u64> = ws
        .count_by::<GraphReference, u64>(
            GraphReference::graph_id.is_in(ids.clone()),
            GraphReference::graph_id,
            None,
            None,
        )
        .await?
        .into_iter()
        .filter_map(|(graph, count)| graph.map(|graph| (graph, count)))
        .collect();
    let edges: HashMap<u64, u64> = ws
        .count_by::<GraphEdge, u64>(GraphEdge::graph_id.is_in(ids.clone()), GraphEdge::graph_id, None, None)
        .await?
        .into_iter()
        .filter_map(|(graph, count)| graph.map(|graph| (graph, count)))
        .collect();
    let pairs: Vec<(u64, String)> = ws
        .query::<GraphReference>()
        .filter(GraphReference::graph_id.is_in(ids) & GraphReference::context.is_not_null())
        .select_column(GraphReference::graph_id)
        .add_select([GraphReference::context.expr()])
        .distinct()
        .order_by(GraphReference::context.expr().asc())
        .get()
        .await?;
    let mut contexts: HashMap<u64, Vec<String>> = HashMap::new();
    for (graph, context) in pairs {
        contexts.entry(graph).or_default().push(context);
    }
    Ok(OwnerGraphs {
        count,
        graphs: graphs
            .into_iter()
            .map(|graph| ListedGraph {
                contexts: contexts.remove(&graph.id).unwrap_or_default(),
                references: references.get(&graph.id).copied().unwrap_or_default(),
                edges: edges.get(&graph.id).copied().unwrap_or_default(),
                graph,
            })
            .collect(),
    })
}

/// One edge of a graph with its endpoints' keys (`None`: a node the door does not show).
#[derive(Debug, Clone)]
pub struct DrawnEdge {
    pub edge: GraphEdge,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// What `graphs-get` shows of a graph besides its own fields.
#[derive(Debug, Clone)]
pub struct GraphDetail {
    /// Every reference with its node (`None`: a node the door does not show), ordered by the node's
    /// key in byte order with the keyless first (PHP's `sortBy` of non-numeric strings; equal keys
    /// keep the id order).
    pub references: Vec<(GraphReference, Option<GraphNode>)>,
    /// Every edge, ordered by id (D83).
    pub edges: Vec<DrawnEdge>,
}

/// A graph's rows: its references and edges by id, and the nodes of this workspace they name.
#[derive(Debug, Clone)]
pub struct GraphParts {
    pub references: Vec<GraphReference>,
    pub edges: Vec<GraphEdge>,
    pub nodes: HashMap<u64, GraphNode>,
}

/// PHP's `Graph::with(['references.node', 'edges.source', 'edges.target'])` for `graph`: five
/// statements whatever the graph holds (the references, the edges, and the nodes they name in three
/// reads through the door, one per subquery). Uncapped, for parity with PHP (controller ruling): a
/// graph this port wrote is bounded by the ingest's caps (D62, 2,000 functions); one PHP wrote only
/// by PHP's `IngestGraph` limits (about 31,000 reference rows and 2,000 edges), which "Before
/// production" item 31 checks in the data before cutover.
pub async fn graph_parts(ws: &CurrentWorkspace, graph: &Graph) -> laravel::Result<GraphParts> {
    let references = ws
        .query::<GraphReference>()
        .filter(GraphReference::graph_id.eq(graph.id))
        .order_by(GraphReference::id)
        .get()
        .await?;
    let edges = ws
        .query::<GraphEdge>()
        .filter(GraphEdge::graph_id.eq(graph.id))
        .order_by(GraphEdge::id)
        .get()
        .await?;
    let named = |column| {
        ws.query::<GraphReference>()
            .filter(GraphReference::graph_id.eq(graph.id))
            .select_column(column)
    };
    let drawn = |column| {
        ws.query::<GraphEdge>()
            .filter(GraphEdge::graph_id.eq(graph.id))
            .select_column(column)
    };
    // One read per subquery (review 4.4 m1): MySQL turns only a top-level `IN` into a semijoin, so
    // each read reaches its nodes by primary key; three `IN`s joined by `OR` walked every node of
    // the workspace instead (pinned by `EXPLAIN` in the real-server suite).
    let mut nodes: HashMap<u64, GraphNode> = HashMap::new();
    if !references.is_empty() || !edges.is_empty() {
        for named_nodes in [
            GraphNode::id.is_in(named(GraphReference::graph_node_id)),
            GraphNode::id.is_in(drawn(GraphEdge::source_node_id)),
            GraphNode::id.is_in(drawn(GraphEdge::target_node_id)),
        ] {
            for node in ws.query::<GraphNode>().filter(named_nodes).get().await? {
                nodes.entry(node.id).or_insert(node);
            }
        }
    }
    Ok(GraphParts {
        references,
        edges,
        nodes,
    })
}

/// [`graph_parts`] as `graphs-get` shows them (see [`GraphDetail`]).
pub async fn graph_detail(ws: &CurrentWorkspace, graph: &Graph) -> laravel::Result<GraphDetail> {
    let GraphParts {
        references,
        edges,
        nodes,
    } = graph_parts(ws, graph).await?;
    let key = |id: u64, nodes: &HashMap<u64, GraphNode>| nodes.get(&id).map(|node| node.key.clone());
    let edges = edges
        .into_iter()
        .map(|edge| DrawnEdge {
            from: key(edge.source_node_id, &nodes),
            to: key(edge.target_node_id, &nodes),
            edge,
        })
        .collect();
    let mut references: Vec<(GraphReference, Option<GraphNode>)> = references
        .into_iter()
        .map(|reference| {
            let node = nodes.get(&reference.graph_node_id).cloned();
            (reference, node)
        })
        .collect();
    // `Option<&str>` orders `None` first and strings by bytes; the sort is stable.
    fn node_key(entry: &(GraphReference, Option<GraphNode>)) -> Option<&str> {
        entry.1.as_ref().map(|node| node.key.as_str())
    }
    references.sort_by(|one, other| node_key(one).cmp(&node_key(other)));
    Ok(GraphDetail { references, edges })
}
