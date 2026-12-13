//! PHP's `GraphView`: stored graphs as the `{nodes, links}` the viewer draws. Every read goes
//! through the door; a node of another workspace that a corrupt row names is not drawn.
//!
//! Orders (D83, PHP leaves them to the database): nodes by id; links by `(source, target,
//! relation)`, then the `contains` links by `(source, target)`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use laravel::db::Condition;
use serde_json::{Map, Value, json};

use super::models::{Graph, GraphEdge, GraphNode, GraphReference};
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;

/// Ids bound into one node read.
const CHUNK: usize = 500;
/// Parents above the nodes asked for are loaded at most this many levels up: a corrupt cycle of
/// parents cannot loop (PHP tries each id once, without a bound).
pub const ANCESTOR_LEVELS: usize = 3;
/// The map reads at most this many reference rows and as many edge rows (D69), newest graphs first.
pub const MAX_MAP_ROWS: u64 = 20_000;
/// The map draws at most this many nodes (D69), ancestors included.
pub const MAX_MAP_NODES: usize = 5_000;

/// PHP's `GraphView::labelOf`: the file's base name, the class, `Class::function` or the function,
/// `type:name` for a resource, the key otherwise.
pub fn label_of(node: &GraphNode) -> String {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    match node.kind.as_str() {
        "file" => basename(node.file_path.as_deref().unwrap_or_default()).to_owned(),
        "class" => text(&node.class_name),
        "function" => match &node.class_name {
            Some(class) => format!("{class}::{}", text(&node.function_name)),
            None => text(&node.function_name),
        },
        "resource" => format!("{}:{}", text(&node.resource_type), text(&node.resource_name)),
        _ => node.key.clone(),
    }
}

/// PHP's `basename` for a `/` path: the last segment, trailing slashes ignored.
fn basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// PHP's `GraphView::summaryOf`: a graph without its nodes.
pub fn summary_of(graph: &Graph) -> Value {
    json!({
        "id": graph.id,
        "title": graph.title,
        "summary": graph.summary,
        "stage": graph.stage,
        "version": graph.version,
        "repo": graph.repo,
        "ref": graph.ref_,
        "updated_at": graph.updated_at.as_ref().map(iso8601),
    })
}

/// The nodes `ids` of this workspace, one read per [`CHUNK`] ids.
pub(super) async fn nodes_by_id(ws: &CurrentWorkspace, ids: &[u64]) -> laravel::Result<Vec<GraphNode>> {
    let mut nodes = Vec::new();
    for chunk in ids.chunks(CHUNK) {
        nodes.extend(
            ws.query::<GraphNode>()
                .filter(GraphNode::id.is_in(chunk.to_vec()))
                .get()
                .await?,
        );
    }
    Ok(nodes)
}

/// Which of `ids` name a node of this workspace, one read of ids per [`CHUNK`]. The walks keep only
/// edges whose both ends the door shows, so a corrupt edge through another workspace's node is not
/// walked (fix round 1, review m7).
pub(super) async fn visible(ws: &CurrentWorkspace, ids: &[u64]) -> laravel::Result<HashSet<u64>> {
    let mut found = HashSet::new();
    for chunk in ids.chunks(CHUNK) {
        found.extend(
            ws.query::<GraphNode>()
                .filter(GraphNode::id.is_in(chunk.to_vec()))
                .pluck(GraphNode::id)
                .await?,
        );
    }
    Ok(found)
}

/// PHP's `withAncestors`: `nodes` (already loaded) plus the nodes `wanted` and their parents, level
/// by level, each id tried once, at most [`ANCESTOR_LEVELS`] levels of parents, at most `cap` nodes
/// in all (the wanted ones first, in the order given). Whether the cap cut anything.
async fn with_ancestors(
    ws: &CurrentWorkspace,
    nodes: &mut BTreeMap<u64, GraphNode>,
    wanted: impl IntoIterator<Item = u64>,
    cap: usize,
) -> laravel::Result<bool> {
    let mut attempted: HashSet<u64> = nodes.keys().copied().collect();
    let mut missing: Vec<u64> = wanted.into_iter().filter(|id| attempted.insert(*id)).collect();
    let mut cut = false;
    // Level 0 reads the wanted nodes, levels 1..=ANCESTOR_LEVELS the parents of everything loaded
    // (the nodes given loaded included).
    for level in 0..=ANCESTOR_LEVELS {
        if !missing.is_empty() {
            let room = cap.saturating_sub(nodes.len());
            if missing.len() > room {
                missing.truncate(room);
                cut = true;
            }
            for node in nodes_by_id(ws, &missing).await? {
                nodes.insert(node.id, node);
            }
        }
        if level == ANCESTOR_LEVELS {
            break;
        }
        let parents: BTreeSet<u64> = nodes.values().filter_map(|node| node.parent_node_id).collect();
        missing = parents.into_iter().filter(|id| attempted.insert(*id)).collect();
        if missing.is_empty() {
            break;
        }
    }
    Ok(cut)
}

/// PHP's `graphCounts`: for each node, how many graphs of this workspace reference it (one grouped
/// count per [`CHUNK`] nodes, through `count_by`, D71).
async fn graph_counts(ws: &CurrentWorkspace, ids: &[u64]) -> laravel::Result<HashMap<u64, u64>> {
    let mut counts = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        for (node, count) in ws
            .count_by::<GraphReference, u64>(
                GraphReference::graph_node_id.is_in(chunk.to_vec()),
                GraphReference::graph_node_id,
                Some(GraphReference::graph_id),
                None,
            )
            .await?
        {
            if let Some(node) = node {
                counts.insert(node, count);
            }
        }
    }
    Ok(counts)
}

/// PHP's `containment`: a `contains` link from each node's parent when both are drawn, by
/// `(source, target)`.
fn containment(nodes: &BTreeMap<u64, GraphNode>) -> Vec<Value> {
    let mut pairs: Vec<(u64, u64)> = nodes
        .values()
        .filter_map(|node| {
            node.parent_node_id
                .filter(|parent| nodes.contains_key(parent))
                .map(|parent| (parent, node.id))
        })
        .collect();
    pairs.sort_unstable();
    pairs
        .into_iter()
        .map(|(source, target)| json!({ "source": source, "target": target, "relation": "contains", "label": null, "weight": 1 }))
        .collect()
}

/// PHP's `GraphView::node`: the node with this graph's reference texts over the node's own.
fn node_value(node: &GraphNode, reference: Option<&GraphReference>, graphs: u64) -> Value {
    let pick = |own: Option<&Option<String>>, node: &Option<String>| match own {
        Some(Some(value)) => Some(value.clone()),
        _ => node.clone(),
    };
    json!({
        "id": node.id,
        "key": node.key,
        "kind": node.kind,
        "label": label_of(node),
        "file": node.file_path,
        "language": node.language,
        "namespace": node.namespace,
        "class": node.class_name,
        "class_type": node.class_type,
        "function": node.function_name,
        "signature": node.signature,
        "visibility": node.visibility,
        "resource_type": node.resource_type,
        "resource_name": node.resource_name,
        "context": pick(reference.map(|r| &r.context), &node.context),
        "role": pick(reference.map(|r| &r.role), &node.role),
        "change": reference.map(|r| r.change.clone()),
        "description": pick(reference.map(|r| &r.description), &node.description),
        "purpose": pick(reference.map(|r| &r.purpose), &node.purpose),
        "summary": pick(reference.map(|r| &r.summary), &node.summary),
        "parent_id": node.parent_node_id,
        "graphs": graphs,
    })
}

/// PHP's `GraphView::forGraph`: one graph as its owner sees it, `{nodes, links}`. Nodes: those its
/// references and edges name, with their ancestors; texts, `context`, `role` and `change` from this
/// graph's reference when there is one; `graphs` how many graphs reference the node. Links: its
/// edges (`weight` 1) whose both ends the door shows, then the `contains` links.
///
/// D69, as the map (fix round 1, review m3: a graph written by PHP is not bound by the ingest's
/// caps, D62): at most [`MAX_MAP_ROWS`] references and as many edges are read (by id), at most
/// [`MAX_MAP_NODES`] nodes drawn; when anything was cut, `truncated: true` (absent otherwise).
pub async fn for_graph(ws: &CurrentWorkspace, graph: &Graph) -> laravel::Result<Value> {
    let mut graph_references = ws
        .query::<GraphReference>()
        .filter(GraphReference::graph_id.eq(graph.id))
        .order_by(GraphReference::id)
        .limit(MAX_MAP_ROWS + 1)
        .get()
        .await?;
    let mut graph_edges = ws
        .query::<GraphEdge>()
        .filter(GraphEdge::graph_id.eq(graph.id))
        .order_by(GraphEdge::id)
        .limit(MAX_MAP_ROWS + 1)
        .get()
        .await?;
    let mut truncated =
        graph_references.len() as u64 > MAX_MAP_ROWS || graph_edges.len() as u64 > MAX_MAP_ROWS;
    graph_references.truncate(MAX_MAP_ROWS as usize);
    graph_edges.truncate(MAX_MAP_ROWS as usize);
    let mut nodes: BTreeMap<u64, GraphNode> = BTreeMap::new();
    let wanted: Vec<u64> = graph_references
        .iter()
        .map(|reference| reference.graph_node_id)
        .chain(
            graph_edges
                .iter()
                .flat_map(|edge| [edge.source_node_id, edge.target_node_id]),
        )
        .collect();
    truncated |= with_ancestors(ws, &mut nodes, wanted, MAX_MAP_NODES).await?;
    let ids: Vec<u64> = nodes.keys().copied().collect();
    let counts = graph_counts(ws, &ids).await?;
    let references: HashMap<u64, &GraphReference> = graph_references
        .iter()
        .map(|reference| (reference.graph_node_id, reference))
        .collect();

    let mut edges: Vec<&GraphEdge> = graph_edges
        .iter()
        .filter(|edge| nodes.contains_key(&edge.source_node_id) && nodes.contains_key(&edge.target_node_id))
        .collect();
    edges.sort_by(|one, other| {
        (one.source_node_id, one.target_node_id, &one.relation).cmp(&(
            other.source_node_id,
            other.target_node_id,
            &other.relation,
        ))
    });
    let mut links: Vec<Value> = edges
        .into_iter()
        .map(|edge| {
            json!({
                "source": edge.source_node_id,
                "target": edge.target_node_id,
                "relation": edge.relation,
                "label": edge.label,
                "weight": 1,
            })
        })
        .collect();
    links.extend(containment(&nodes));
    let nodes: Vec<Value> = nodes
        .values()
        .map(|node| {
            node_value(
                node,
                references.get(&node.id).copied(),
                counts.get(&node.id).copied().unwrap_or(0),
            )
        })
        .collect();
    let mut drawn = json!({ "nodes": nodes, "links": links });
    if truncated {
        drawn["truncated"] = json!(true);
    }
    Ok(drawn)
}

/// A merged link of the map: the oldest edge's id and label, and the graphs that draw it.
type DrawnLink<'e> = ((u64, Option<&'e str>), HashSet<u64>);

/// PHP's `GraphView::forMap`: the graphs `graphs` (a condition on `Graph`, read through the door)
/// merged, `{nodes, links, stats}`. Nodes: those their references and edges name, with their
/// ancestors, `graphs` how many of these graphs reference each; with `context`, only nodes of that
/// context. Links: edges grouped by `(source, target, relation)` with `weight` the number of graphs
/// that draw it and the label of the oldest edge, between drawn nodes, then the `contains` links.
///
/// D69: at most [`MAX_MAP_ROWS`] reference rows and as many edge rows are read (newest graphs
/// first, by `graphs.id` descending), and at most [`MAX_MAP_NODES`] nodes drawn; when anything was
/// cut, `stats.truncated: true` (absent otherwise). `stats.graphs` counts every graph matched.
pub async fn for_map(ws: &CurrentWorkspace, graphs: Condition, context: Option<&str>) -> laravel::Result<Value> {
    let graph_ids = || ws.query::<Graph>().filter(graphs.clone()).select_column(Graph::id);
    let graph_count = ws.query::<Graph>().filter(graphs.clone()).count().await?;
    let mut references: Vec<(u64, u64)> = ws
        .query::<GraphReference>()
        .filter(GraphReference::graph_id.is_in(graph_ids()))
        .order_by(GraphReference::graph_id.expr().desc())
        .order_by(GraphReference::id)
        .limit(MAX_MAP_ROWS + 1)
        .select_column(GraphReference::graph_id)
        .add_select([GraphReference::graph_node_id.expr()])
        .get()
        .await?;
    let mut edges: Vec<GraphEdge> = ws
        .query::<GraphEdge>()
        .filter(GraphEdge::graph_id.is_in(graph_ids()))
        .order_by(GraphEdge::graph_id.expr().desc())
        .order_by(GraphEdge::id)
        .limit(MAX_MAP_ROWS + 1)
        .get()
        .await?;
    let mut truncated = references.len() as u64 > MAX_MAP_ROWS || edges.len() as u64 > MAX_MAP_ROWS;
    references.truncate(MAX_MAP_ROWS as usize);
    edges.truncate(MAX_MAP_ROWS as usize);

    let mut referenced_by: HashMap<u64, HashSet<u64>> = HashMap::new();
    for (graph, node) in &references {
        referenced_by.entry(*node).or_default().insert(*graph);
    }
    let wanted: Vec<u64> = references
        .iter()
        .map(|(_, node)| *node)
        .chain(edges.iter().map(|edge| edge.source_node_id))
        .chain(edges.iter().map(|edge| edge.target_node_id))
        .collect();
    let mut nodes = BTreeMap::new();
    truncated |= with_ancestors(ws, &mut nodes, wanted, MAX_MAP_NODES).await?;
    if let Some(context) = context {
        nodes.retain(|_, node| node.context.as_deref() == Some(context));
    }

    // (source, target, relation) → (the oldest edge's id and label, the graphs drawing it).
    let mut grouped: BTreeMap<(u64, u64, &str), DrawnLink<'_>> = BTreeMap::new();
    for edge in &edges {
        if !nodes.contains_key(&edge.source_node_id) || !nodes.contains_key(&edge.target_node_id) {
            continue;
        }
        let entry = grouped
            .entry((edge.source_node_id, edge.target_node_id, edge.relation.as_str()))
            .or_insert(((edge.id, edge.label.as_deref()), HashSet::new()));
        if edge.id < entry.0.0 {
            entry.0 = (edge.id, edge.label.as_deref());
        }
        entry.1.insert(edge.graph_id);
    }
    let mut links: Vec<Value> = grouped
        .into_iter()
        .map(|((source, target, relation), ((_, label), graphs))| {
            json!({ "source": source, "target": target, "relation": relation, "label": label, "weight": graphs.len() })
        })
        .collect();
    links.extend(containment(&nodes));

    let mut stats = Map::new();
    stats.insert("graphs".to_owned(), json!(graph_count));
    stats.insert("nodes".to_owned(), json!(nodes.len()));
    stats.insert("links".to_owned(), json!(links.len()));
    if truncated {
        stats.insert("truncated".to_owned(), json!(true));
    }
    let nodes: Vec<Value> = nodes
        .values()
        .map(|node| {
            node_value(
                node,
                None,
                referenced_by.get(&node.id).map_or(0, |graphs| graphs.len() as u64),
            )
        })
        .collect();
    Ok(json!({ "nodes": nodes, "links": links, "stats": Value::Object(stats) }))
}

#[cfg(test)]
mod tests {
    use super::basename;

    #[test]
    fn the_base_name_is_phps() {
        assert_eq!(basename("app/Models/Issue.php"), "Issue.php");
        assert_eq!(basename("Makefile"), "Makefile");
        assert_eq!(basename("a/b/"), "b");
        assert_eq!(basename(""), "");
    }
}
