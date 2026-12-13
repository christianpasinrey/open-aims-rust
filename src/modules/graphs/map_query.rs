//! PHP's `GraphMapQuery`: questions asked to the merged map of the workspace. Edges are aggregated
//! across graphs (`weight` = the graphs that draw an edge) and walked in both directions. Every read
//! goes through the door.
//!
//! D69 caps (each signalled only when it cut something): `neighbors` at most [`MAX_NEIGHBORS`]
//! nodes (`truncated: true`); `path` gives up after [`MAX_PATH_VISITED`] visited nodes (the same
//! "No path" text); `contains` at most [`MAX_CONTAINS`] nodes (`contains_truncated: true`);
//! `referenced_by` at most [`MAX_REFERENCED_BY`] (`referenced_by_truncated: true`); each walk reads
//! at most [`MAX_EDGE_ROWS`] edge rows (a walk cut there is `truncated`, or finds no path).
//!
//! Orders PHP leaves to the database (D83): edges by `(source, target, relation)` ids, neighbours by
//! distance then id, `referenced_by` by reference id.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::db::Condition;
use serde_json::{Map, Value, json};

use super::keys;
use super::models::{Graph, GraphEdge, GraphNode, GraphReference};
use super::owner::describe_owners;
use super::view::{for_map, label_of, nodes_by_id, visible};
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;

pub const MAX_DEPTH: u8 = 3;
pub const MAX_PATH: usize = 6;
/// `find` answers at most this many nodes (PHP's `limit(50)`).
pub const FIND_LIMIT: u64 = 50;
pub const MAX_NEIGHBORS: usize = 500;
pub const MAX_PATH_VISITED: usize = 5_000;
pub const MAX_CONTAINS: usize = 500;
pub const MAX_REFERENCED_BY: u64 = 200;
/// Edge rows one walk reads at most.
pub const MAX_EDGE_ROWS: u64 = 20_000;
/// Frontier ids bound into one edge read.
const CHUNK: usize = 500;

/// What a node is looked up by (PHP's `$criteria`, the validated arguments as sent).
#[derive(Debug, Clone, Copy, Default)]
pub struct Criteria<'c> {
    pub key: Option<&'c str>,
    pub file: Option<&'c str>,
    pub class: Option<&'c str>,
    pub function: Option<&'c str>,
    pub namespace: Option<&'c str>,
}

/// An edge of the merged map: `weight` graphs draw `source -relation-> target`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aggregate {
    pub source: u64,
    pub target: u64,
    pub relation: String,
    pub weight: u64,
}

/// The edge rows one walk may still read (D69).
struct Budget {
    left: u64,
    exhausted: bool,
}

impl Budget {
    fn new() -> Self {
        Self {
            left: MAX_EDGE_ROWS,
            exhausted: false,
        }
    }
}

/// PHP's `GraphMapQuery` for the door's workspace.
pub struct MapQuery<'a> {
    ws: &'a CurrentWorkspace,
}

/// PHP's `compact`: the node's short fields, nulls left out.
pub fn compact(node: &GraphNode) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("key".to_owned(), json!(node.key));
    out.insert("kind".to_owned(), json!(node.kind));
    out.insert("label".to_owned(), json!(label_of(node)));
    for (name, value) in [
        ("context", &node.context),
        ("role", &node.role),
        ("signature", &node.signature),
        ("visibility", &node.visibility),
    ] {
        if let Some(value) = value {
            out.insert(name.to_owned(), json!(value));
        }
    }
    out
}

/// PHP's `full`.
fn full(node: &GraphNode) -> Value {
    json!({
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
        "context": node.context,
        "role": node.role,
        "description": node.description,
        "purpose": node.purpose,
        "summary": node.summary,
        "meta": node.meta,
        "last_referenced_at": node.last_referenced_at.as_ref().map(iso8601),
    })
}

/// PHP's `edgePayload`: the edges whose both ends are in `nodes`, in the order given.
fn edge_payload<'e>(edges: impl IntoIterator<Item = &'e Aggregate>, nodes: &HashMap<u64, GraphNode>) -> Vec<Value> {
    edges
        .into_iter()
        .filter_map(|edge| {
            let (from, to) = (nodes.get(&edge.source)?, nodes.get(&edge.target)?);
            Some(json!({
                "from": from.key,
                "from_label": label_of(from),
                "relation": edge.relation,
                "to": to.key,
                "to_label": label_of(to),
                "weight": edge.weight,
            }))
        })
        .collect()
}

impl<'a> MapQuery<'a> {
    pub fn new(ws: &'a CurrentWorkspace) -> Self {
        Self { ws }
    }

    /// PHP's `find`: by `key_hash` when `key` is not empty; otherwise nothing without a criterion;
    /// otherwise functions named `function`, else classes (`class`, or no `file`), else files,
    /// narrowed by `file_path`, `class_name` and `namespace` (the columns' collation), by key, at
    /// most [`FIND_LIMIT`].
    pub async fn find(&self, criteria: &Criteria<'_>) -> laravel::Result<Vec<GraphNode>> {
        if let Some(key) = criteria.key.filter(|key| !key.is_empty()) {
            return self
                .ws
                .query::<GraphNode>()
                .filter(GraphNode::key_hash.eq(keys::hash(key)))
                .get()
                .await;
        }
        let Criteria {
            file,
            class,
            function,
            namespace,
            ..
        } = *criteria;
        if file.is_none() && class.is_none() && function.is_none() && namespace.is_none() {
            return Ok(Vec::new());
        }
        let mut query = self.ws.query::<GraphNode>();
        query = match (function, class, file) {
            (Some(function), _, _) => {
                query.filter(GraphNode::kind.eq("function") & GraphNode::function_name.eq(function))
            }
            (None, Some(_), _) | (None, None, None) => query.filter(GraphNode::kind.eq("class")),
            _ => query.filter(GraphNode::kind.eq("file")),
        };
        if let Some(file) = file {
            query = query.filter(GraphNode::file_path.eq(file));
        }
        if let Some(class) = class {
            query = query.filter(GraphNode::class_name.eq(class));
        }
        if let Some(namespace) = namespace {
            query = query.filter(GraphNode::namespace.eq(namespace));
        }
        query
            .order_by(GraphNode::key)
            .order_by(GraphNode::id)
            .limit(FIND_LIMIT)
            .get()
            .await
    }

    /// PHP's `listing`: several matches, each with its non-null short fields.
    pub fn listing(nodes: &[GraphNode]) -> Vec<Value> {
        nodes
            .iter()
            .map(|node| {
                let mut out = Map::new();
                out.insert("key".to_owned(), json!(node.key));
                out.insert("kind".to_owned(), json!(node.kind));
                out.insert("label".to_owned(), json!(label_of(node)));
                for (name, value) in [
                    ("file", &node.file_path),
                    ("namespace", &node.namespace),
                    ("class", &node.class_name),
                    ("function", &node.function_name),
                    ("context", &node.context),
                    ("role", &node.role),
                ] {
                    if let Some(value) = value {
                        out.insert(name.to_owned(), json!(value));
                    }
                }
                Value::Object(out)
            })
            .collect()
    }

    /// PHP's `describe` as `graphs-map` answers it: `{node: full, contains, referenced_by}`, the
    /// descendants two levels down (each level by key), every graph that references the node with
    /// its owner described in one batch (`null` for an owner the door does not show, D67).
    pub async fn describe(&self, node: &GraphNode) -> laravel::Result<Value> {
        // Two levels, each one read ordered by key in the column's collation; the frontier of the
        // second level is the first level's nodes, at most MAX_CONTAINS ids.
        let mut contains: Vec<GraphNode> = Vec::new();
        let mut frontier = vec![node.id];
        let mut contains_cut = false;
        for _ in 0..2 {
            if frontier.is_empty() {
                break;
            }
            let room = MAX_CONTAINS - contains.len();
            let mut children = self
                .ws
                .query::<GraphNode>()
                .filter(GraphNode::parent_node_id.is_in(frontier.clone()))
                .order_by(GraphNode::key)
                .order_by(GraphNode::id)
                .limit((room + 1) as u64)
                .get()
                .await?;
            if children.len() > room {
                children.truncate(room);
                contains_cut = true;
            }
            frontier = children.iter().map(|child| child.id).collect();
            contains.extend(children);
        }

        let mut references = self
            .ws
            .query::<GraphReference>()
            .filter(GraphReference::graph_node_id.eq(node.id))
            .order_by(GraphReference::id)
            .limit(MAX_REFERENCED_BY + 1)
            .get()
            .await?;
        let referenced_cut = references.len() as u64 > MAX_REFERENCED_BY;
        references.truncate(MAX_REFERENCED_BY as usize);
        // Only the graphs listed (at most MAX_REFERENCED_BY ids), so the read and the owners described
        // stay within the cap however many graphs reference the node (fix round 1, review I1).
        let mut listed: Vec<u64> = references.iter().map(|reference| reference.graph_id).collect();
        listed.sort_unstable();
        listed.dedup();
        let graphs: HashMap<u64, Graph> = if listed.is_empty() {
            HashMap::new()
        } else {
            self.ws
                .query::<Graph>()
                .filter(Graph::id.is_in(listed))
                .get()
                .await?
                .into_iter()
                .map(|graph| (graph.id, graph))
                .collect()
        };
        let owners: Vec<(String, u64)> = graphs
            .values()
            .map(|graph| (graph.owner_type.clone(), graph.owner_id))
            .collect();
        let described = describe_owners(self.ws, &owners).await?;
        let referenced_by: Vec<Value> = references
            .iter()
            .map(|reference| {
                let graph = graphs.get(&reference.graph_id);
                let owner = graph
                    .and_then(|graph| described.get(&(graph.owner_type.clone(), graph.owner_id)))
                    .cloned()
                    .unwrap_or(Value::Null);
                json!({
                    "owner": owner,
                    "graph_id": reference.graph_id,
                    "graph": graph.map(|graph| graph.title.clone()),
                    "stage": graph.map(|graph| graph.stage.clone()),
                    "change": reference.change,
                    "summary": reference.summary,
                    "updated_at": graph.and_then(|graph| graph.updated_at.as_ref()).map(iso8601),
                })
            })
            .collect();

        let mut out = Map::new();
        out.insert("node".to_owned(), full(node));
        out.insert(
            "contains".to_owned(),
            Value::Array(contains.iter().map(|child| Value::Object(compact(child))).collect()),
        );
        if contains_cut {
            out.insert("contains_truncated".to_owned(), json!(true));
        }
        out.insert("referenced_by".to_owned(), Value::Array(referenced_by));
        if referenced_cut {
            out.insert("referenced_by_truncated".to_owned(), json!(true));
        }
        Ok(Value::Object(out))
    }

    /// PHP's `edgesTouching`: the edges of the workspace's graphs with an end in `frontier`,
    /// aggregated by `(source, target, relation)` (weight: distinct graphs), in that order. Two reads
    /// (by source, by target) per [`CHUNK`] frontier ids; the rows tallied in memory (D71), at most
    /// the budget's rows.
    async fn edges_touching(&self, frontier: &[u64], budget: &mut Budget) -> laravel::Result<Vec<Aggregate>> {
        let mut rows: HashMap<u64, (u64, u64, u64, String)> = HashMap::new();
        for chunk in frontier.chunks(CHUNK) {
            for by_source in [true, false] {
                if budget.left == 0 {
                    budget.exhausted = true;
                    break;
                }
                let touching = if by_source {
                    GraphEdge::source_node_id.is_in(chunk.to_vec())
                } else {
                    GraphEdge::target_node_id.is_in(chunk.to_vec())
                };
                let mut read = self
                    .ws
                    .query::<GraphEdge>()
                    .filter(touching)
                    .order_by(GraphEdge::id)
                    .limit(budget.left + 1)
                    .get()
                    .await?;
                if read.len() as u64 > budget.left {
                    read.truncate(budget.left as usize);
                    budget.exhausted = true;
                }
                budget.left -= read.len() as u64;
                for edge in read {
                    rows.insert(
                        edge.id,
                        (edge.graph_id, edge.source_node_id, edge.target_node_id, edge.relation),
                    );
                }
            }
        }
        // Only edges between nodes the door shows (a corrupt edge through another workspace's node is
        // not walked; fix round 1, review m7).
        let mut ends: Vec<u64> = rows
            .values()
            .flat_map(|(_, source, target, _)| [*source, *target])
            .collect();
        ends.sort_unstable();
        ends.dedup();
        let shown = visible(self.ws, &ends).await?;
        let mut grouped: BTreeMap<(u64, u64, String), HashSet<u64>> = BTreeMap::new();
        for (graph, source, target, relation) in rows.into_values() {
            if shown.contains(&source) && shown.contains(&target) {
                grouped.entry((source, target, relation)).or_default().insert(graph);
            }
        }
        Ok(grouped
            .into_iter()
            .map(|((source, target, relation), graphs)| Aggregate {
                source,
                target,
                relation,
                weight: graphs.len() as u64,
            })
            .collect())
    }

    async fn nodes_keyed(&self, ids: &[u64]) -> laravel::Result<HashMap<u64, GraphNode>> {
        Ok(nodes_by_id(self.ws, ids)
            .await?
            .into_iter()
            .map(|node| (node.id, node))
            .collect())
    }

    /// PHP's `neighbors`: the nodes up to `depth` (1–3) steps around `start` in either direction,
    /// with the edges between the nodes kept; with `context`, only nodes of that context (and
    /// `start`). At most [`MAX_NEIGHBORS`] neighbours: past it `truncated: true`.
    pub async fn neighbors(&self, start: &GraphNode, depth: u8, context: Option<&str>) -> laravel::Result<Value> {
        let depth = depth.clamp(1, MAX_DEPTH);
        let mut distance: HashMap<u64, u8> = HashMap::from([(start.id, 0)]);
        let mut frontier = vec![start.id];
        // PHP keeps `$edges[key] = $edge` in walk order: every edge first met at level 1 before the
        // edges of level 2 (an edge met again keeps its place). Within a level the port's order is
        // (source, target, relation); PHP's is the database's (final parity review m1).
        let mut edges: HashMap<(u64, u64, String), Aggregate> = HashMap::new();
        let mut edge_order: Vec<(u64, u64, String)> = Vec::new();
        let mut budget = Budget::new();
        let mut truncated = false;
        for level in 1..=depth {
            if frontier.is_empty() {
                break;
            }
            let mut next = Vec::new();
            let mut level_edges = self.edges_touching(&frontier, &mut budget).await?;
            level_edges.sort_by(|x, y| (x.source, x.target, &x.relation).cmp(&(y.source, y.target, &y.relation)));
            for edge in level_edges {
                for id in [edge.source, edge.target] {
                    if distance.contains_key(&id) {
                        continue;
                    }
                    if distance.len() > MAX_NEIGHBORS {
                        truncated = true;
                        continue;
                    }
                    distance.insert(id, level);
                    next.push(id);
                }
                let key = (edge.source, edge.target, edge.relation.clone());
                if !edges.contains_key(&key) {
                    edge_order.push(key.clone());
                }
                edges.insert(key, edge);
            }
            frontier = next;
        }
        truncated |= budget.exhausted;

        let mut ids: Vec<u64> = distance.keys().copied().collect();
        ids.sort_unstable();
        let mut nodes = self.nodes_keyed(&ids).await?;
        if let Some(context) = context {
            nodes.retain(|id, node| *id == start.id || node.context.as_deref() == Some(context));
        }
        let mut neighbors: Vec<&GraphNode> = nodes.values().filter(|node| node.id != start.id).collect();
        neighbors.sort_by_key(|node| (distance[&node.id], node.id));
        let neighbors: Vec<Value> = neighbors
            .into_iter()
            .map(|node| {
                let mut out = compact(node);
                out.insert("distance".to_owned(), json!(distance[&node.id]));
                Value::Object(out)
            })
            .collect();
        let mut out = Map::new();
        out.insert("node".to_owned(), Value::Object(compact(start)));
        out.insert("depth".to_owned(), json!(depth));
        out.insert("neighbors".to_owned(), Value::Array(neighbors));
        let ordered = edge_order.iter().filter_map(|key| edges.get(key));
        out.insert("edges".to_owned(), Value::Array(edge_payload(ordered, &nodes)));
        if truncated {
            out.insert("truncated".to_owned(), json!(true));
        }
        Ok(Value::Object(out))
    }

    /// PHP's `path`: the shortest undirected path from `from` to `to`, `{length, steps}`, or `None`
    /// when there is none within [`MAX_PATH`] steps, [`MAX_PATH_VISITED`] visited nodes or the
    /// walk's edge rows. A path found after the edge rows ran out ends with `truncated: true`.
    pub async fn path(&self, from: &GraphNode, to: &GraphNode) -> laravel::Result<Option<Value>> {
        if from.id == to.id {
            return Ok(Some(json!({ "length": 0, "steps": [] })));
        }
        let mut previous: HashMap<u64, Option<u64>> = HashMap::from([(from.id, None)]);
        let mut via: HashMap<u64, Aggregate> = HashMap::new();
        let mut frontier = vec![from.id];
        let mut budget = Budget::new();
        'levels: for _ in 1..=MAX_PATH {
            if frontier.is_empty() || previous.contains_key(&to.id) {
                break;
            }
            let in_frontier: HashSet<u64> = frontier.iter().copied().collect();
            let mut next = Vec::new();
            for edge in self.edges_touching(&frontier, &mut budget).await? {
                for (a, b) in [(edge.source, edge.target), (edge.target, edge.source)] {
                    if in_frontier.contains(&a) && !previous.contains_key(&b) {
                        if previous.len() >= MAX_PATH_VISITED {
                            break 'levels;
                        }
                        previous.insert(b, Some(a));
                        via.insert(b, edge.clone());
                        next.push(b);
                    }
                }
            }
            frontier = next;
        }
        if !previous.contains_key(&to.id) {
            return Ok(None);
        }
        let mut chain = Vec::new();
        let mut current = to.id;
        while let Some(Some(before)) = previous.get(&current) {
            chain.push(via[&current].clone());
            current = *before;
        }
        chain.reverse();
        let mut ids: Vec<u64> = chain.iter().flat_map(|edge| [edge.source, edge.target]).collect();
        ids.sort_unstable();
        ids.dedup();
        let nodes = self.nodes_keyed(&ids).await?;
        let mut found = json!({
            "length": chain.len(),
            "steps": edge_payload(&chain, &nodes),
        });
        // A path found after the edge budget ran out may not be the shortest and its weights count
        // only the rows read (fix round 1, review m1): say so.
        if budget.exhausted {
            found["truncated"] = json!(true);
        }
        Ok(Some(found))
    }

    /// PHP's `hotspots`: the nodes referenced by the most graphs of the workspace (with `context`
    /// and `kind`, only such nodes), most first then by id, `limit` (1–100) of them.
    pub async fn hotspots(&self, context: Option<&str>, kind: Option<&str>, limit: u64) -> laravel::Result<Vec<Value>> {
        let mut nodes = self.ws.query::<GraphNode>();
        if let Some(context) = context {
            nodes = nodes.filter(GraphNode::context.eq(context));
        }
        if let Some(kind) = kind {
            nodes = nodes.filter(GraphNode::kind.eq(kind));
        }
        let filter = if context.is_some() || kind.is_some() {
            GraphReference::graph_node_id.is_in(nodes.select_column(GraphNode::id))
        } else {
            laravel::db::all(Vec::<Condition>::new())
        };
        let rows = self
            .ws
            .count_by::<GraphReference, u64>(
                filter,
                GraphReference::graph_node_id,
                Some(GraphReference::graph_id),
                Some(limit.clamp(1, 100)),
            )
            .await?;
        let ids: Vec<u64> = rows.iter().filter_map(|(node, _)| *node).collect();
        let nodes = self.nodes_keyed(&ids).await?;
        Ok(rows
            .into_iter()
            .filter_map(|(node, total)| {
                let mut out = compact(nodes.get(&node?)?);
                out.insert("graphs".to_owned(), json!(total));
                Some(Value::Object(out))
            })
            .collect())
    }

    /// PHP's `subgraph`: [`for_map`] of `graphs`, compact and keyed by canonical key, without the
    /// `contains` links.
    pub async fn subgraph(&self, graphs: Condition, context: Option<&str>) -> laravel::Result<Value> {
        let map = for_map(self.ws, graphs, context).await?;
        let keys: HashMap<u64, Value> = map["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|node| (node["id"].as_u64().unwrap_or_default(), node["key"].clone()))
            .collect();
        let nodes: Vec<Value> = map["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|node| {
                json!({
                    "key": node["key"],
                    "kind": node["kind"],
                    "label": node["label"],
                    "context": node["context"],
                    "role": node["role"],
                    "graphs": node["graphs"],
                })
            })
            .collect();
        let edges: Vec<Value> = map["links"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|link| link["relation"] != "contains")
            .map(|link| {
                let key = |end: &Value| {
                    end.as_u64()
                        .and_then(|id| keys.get(&id).cloned())
                        .unwrap_or(Value::Null)
                };
                json!({
                    "from": key(&link["source"]),
                    "to": key(&link["target"]),
                    "relation": link["relation"],
                    "weight": link["weight"],
                })
            })
            .collect();
        Ok(json!({ "stats": map["stats"], "nodes": nodes, "edges": edges }))
    }
}
