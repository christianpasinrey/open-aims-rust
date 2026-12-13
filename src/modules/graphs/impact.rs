//! PHP's `GraphImpact`: what a graph would affect in the workspace map. Seeds are the nodes the
//! graph marks `modified` or `removed`; the walk goes backwards through dependencies (whoever calls,
//! reads, listens to, renders, uses, extends, implements, routes to or tests a seed) and forwards
//! through hand-offs (data a seed writes, events it dispatches), over the edges of the workspace's
//! OTHER graphs. Every read goes through the door; a constant number of statements per level.
//!
//! D69: at most [`MAX_AFFECTED`] affected nodes (the walk stops adding there), at most
//! [`MAX_EDGE_ROWS`] edge rows read by the walk, [`MAX_COLLISION_ROWS`] reference rows read for the
//! collisions and [`MAX_SIGNATURE_ROWS`] for the signature changes; when any of them cut something,
//! `truncated: true` ends the answer (absent otherwise).
//!
//! Orders PHP leaves to the database (D83): seeds by reference id; edges of one level by `(source,
//! target, relation)` (the dependency edges before the hand-offs, as PHP); collisions by graph id,
//! their shared nodes by reference id.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value, json};

use super::models::{Graph, GraphEdge, GraphNode, GraphReference};
use super::owner::{describe_owners, open_owners};
use super::view::{label_of, nodes_by_id, visible};
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::php_empty;

pub const MAX_DEPTH: u8 = 3;
/// `source RELATION node`: source depends on node.
pub const DEPENDS: [&str; 9] = [
    "calls",
    "reads",
    "listens",
    "renders",
    "uses",
    "extends",
    "implements",
    "routes_to",
    "tests",
];
/// `node RELATION target`: the change travels on to whoever depends on target.
pub const HANDS_OFF: [&str; 2] = ["writes", "dispatches"];
const SEED_CHANGES: [&str; 2] = ["modified", "removed"];
pub const MAX_AFFECTED: usize = 2_000;
pub const MAX_EDGE_ROWS: u64 = 20_000;
pub const MAX_COLLISION_ROWS: u64 = 20_000;
pub const MAX_SIGNATURE_ROWS: u64 = 20_000;
/// Ids bound into one read.
const CHUNK: usize = 500;

/// How a node was reached: the relation and the node it was reached from.
struct Via {
    relation: String,
    from: u64,
}

/// The walk's state (PHP's `$distance`, `$via` and the caps).
struct Walk {
    distance: HashMap<u64, u8>,
    via: HashMap<u64, Via>,
    affected: usize,
    rows_left: u64,
    truncated: bool,
}

impl Walk {
    /// PHP's `reach`: `node` reached at `level` from `from`, unless already reached or the cap is full.
    fn reach(&mut self, node: u64, from: u64, relation: &str, level: u8, next: &mut Vec<u64>) {
        if self.distance.contains_key(&node) {
            return;
        }
        if self.affected >= MAX_AFFECTED {
            self.truncated = true;
            return;
        }
        self.distance.insert(node, level);
        self.via.insert(
            node,
            Via {
                relation: relation.to_owned(),
                from,
            },
        );
        self.affected += 1;
        next.push(node);
    }
}

/// The distinct `(source, target, relation)` of the edges of the workspace's graphs other than
/// `graph_id` whose `column` end is in `frontier` and whose relation is one of `relations`; one read
/// per [`CHUNK`] ids, within the walk's row budget.
async fn edges(
    ws: &CurrentWorkspace,
    walk: &mut Walk,
    graph_id: u64,
    frontier: &[u64],
    by_target: bool,
    relations: &[&str],
) -> laravel::Result<Vec<(u64, u64, String)>> {
    let mut found = Vec::new();
    for chunk in frontier.chunks(CHUNK) {
        if walk.rows_left == 0 {
            walk.truncated = true;
            break;
        }
        let end = if by_target {
            GraphEdge::target_node_id.is_in(chunk.to_vec())
        } else {
            GraphEdge::source_node_id.is_in(chunk.to_vec())
        };
        let mut rows: Vec<(u64, u64, String)> = ws
            .query::<GraphEdge>()
            .filter(end & GraphEdge::graph_id.ne(graph_id) & GraphEdge::relation.is_in(relations.to_vec()))
            .select_column(GraphEdge::source_node_id)
            .add_select([GraphEdge::target_node_id.expr(), GraphEdge::relation.expr()])
            .distinct()
            .order_by(GraphEdge::source_node_id)
            .order_by(GraphEdge::target_node_id)
            .order_by(GraphEdge::relation)
            .limit(walk.rows_left + 1)
            .get()
            .await?;
        if rows.len() as u64 > walk.rows_left {
            rows.truncate(walk.rows_left as usize);
            walk.truncated = true;
        }
        walk.rows_left -= rows.len() as u64;
        found.extend(rows);
    }
    // Only edges between nodes the door shows (a corrupt edge through another workspace's node is
    // not walked; fix round 1, review m7).
    let mut ends: Vec<u64> = found
        .iter()
        .flat_map(|(source, target, _)| [*source, *target])
        .collect();
    ends.sort_unstable();
    ends.dedup();
    let shown = visible(ws, &ends).await?;
    found.retain(|(source, target, _)| shown.contains(source) && shown.contains(target));
    Ok(found)
}

/// PHP's `countBy` of the non-empty values, in order of first appearance; `[]` when there is none
/// (PHP encodes an empty array as a list).
fn count_by(values: impl Iterator<Item = Option<String>>) -> Value {
    let mut counts: Map<String, Value> = Map::new();
    for value in values.flatten() {
        if php_empty(Some(&Value::String(value.clone()))) {
            continue;
        }
        let count = counts.get(&value).and_then(Value::as_u64).unwrap_or(0);
        counts.insert(value, json!(count + 1));
    }
    if counts.is_empty() {
        json!([])
    } else {
        Value::Object(counts)
    }
}

/// PHP's `GraphImpact::analyse` of `graph` at `depth` (1–3).
pub async fn analyse(ws: &CurrentWorkspace, graph: &Graph, depth: u8) -> laravel::Result<Value> {
    let depth = depth.clamp(1, MAX_DEPTH);
    let seed_filter = || GraphReference::graph_id.eq(graph.id) & GraphReference::change.is_in(SEED_CHANGES.to_vec());
    let references = ws
        .query::<GraphReference>()
        .filter(seed_filter())
        .order_by(GraphReference::id)
        .get()
        .await?;
    let seed_nodes: HashMap<u64, GraphNode> = if references.is_empty() {
        HashMap::new()
    } else {
        ws.query::<GraphNode>()
            .filter(
                GraphNode::id.is_in(
                    ws.query::<GraphReference>()
                        .filter(seed_filter())
                        .select_column(GraphReference::graph_node_id),
                ),
            )
            .get()
            .await?
            .into_iter()
            .map(|node| (node.id, node))
            .collect()
    };
    // A reference whose node the door does not show is not a seed (PHP's `->filter(node !== null)`).
    let seeds: Vec<(&GraphReference, &GraphNode)> = references
        .iter()
        .filter_map(|reference| Some((reference, seed_nodes.get(&reference.graph_node_id)?)))
        .collect();
    let mut unique = HashSet::new();
    let seed_ids: Vec<u64> = seeds
        .iter()
        .map(|(_, node)| node.id)
        .filter(|id| unique.insert(*id))
        .collect();

    let mut walk = Walk {
        distance: seed_ids.iter().map(|id| (*id, 0)).collect(),
        via: HashMap::new(),
        affected: 0,
        rows_left: MAX_EDGE_ROWS,
        truncated: false,
    };
    let mut frontier = seed_ids.clone();
    for level in 1..=depth {
        if frontier.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for (source, target, relation) in edges(ws, &mut walk, graph.id, &frontier, true, &DEPENDS).await? {
            walk.reach(source, target, &relation, level, &mut next);
        }
        for (source, target, relation) in edges(ws, &mut walk, graph.id, &frontier, false, &HANDS_OFF).await? {
            walk.reach(target, source, &relation, level, &mut next);
        }
        frontier = next;
    }

    let mut ids: Vec<u64> = walk.distance.keys().copied().collect();
    ids.sort_unstable();
    let nodes: HashMap<u64, GraphNode> = nodes_by_id(ws, &ids)
        .await?
        .into_iter()
        .map(|node| (node.id, node))
        .collect();
    let mut reached: Vec<&GraphNode> = nodes.values().filter(|node| walk.distance[&node.id] > 0).collect();
    reached.sort_by(|one, other| {
        (walk.distance[&one.id], one.key.as_bytes()).cmp(&(walk.distance[&other.id], other.key.as_bytes()))
    });
    let affected: Vec<Value> = reached
        .iter()
        .map(|node| {
            let via = &walk.via[&node.id];
            let from = nodes.get(&via.from);
            json!({
                "id": node.id,
                "key": node.key,
                "label": label_of(node),
                "kind": node.kind,
                "file": node.file_path,
                "context": node.context,
                "role": node.role,
                "signature": node.signature,
                "visibility": node.visibility,
                "distance": walk.distance[&node.id],
                "via": {
                    "relation": via.relation,
                    "from": from.map(|from| from.key.clone()),
                    "from_label": from.map(label_of),
                },
            })
        })
        .collect();
    let tests_to_run: Vec<Value> = reached
        .iter()
        .filter(|node| node.context.as_deref() == Some("tests") || node.role.as_deref() == Some("test"))
        .map(|node| json!({ "key": node.key, "label": label_of(node), "file": node.file_path }))
        .collect();

    let mut truncated = walk.truncated;
    let collisions = collisions(ws, graph, &seeds, &mut truncated).await?;
    let signature_changes = signature_changes(ws, graph, &seeds, &mut truncated).await?;

    let mut seen = HashSet::new();
    let seeds_out: Vec<Value> = seeds
        .iter()
        .filter(|(_, node)| seen.insert(node.id))
        .map(|(reference, node)| {
            json!({
                "id": node.id,
                "key": node.key,
                "label": label_of(node),
                "kind": node.kind,
                "change": reference.change,
                "visibility": node.visibility,
            })
        })
        .collect();
    let public_seeds: HashSet<u64> = seeds
        .iter()
        .filter(|(_, node)| matches!(node.visibility.as_deref(), Some("public" | "exported")))
        .map(|(_, node)| node.id)
        .collect();

    let mut out = Map::new();
    out.insert(
        "graph".to_owned(),
        json!({ "id": graph.id, "title": graph.title, "stage": graph.stage }),
    );
    out.insert("depth".to_owned(), json!(depth));
    out.insert("seeds".to_owned(), Value::Array(seeds_out));
    out.insert("affected".to_owned(), Value::Array(affected));
    out.insert("tests_to_run".to_owned(), Value::Array(tests_to_run));
    out.insert("collisions".to_owned(), Value::Array(collisions));
    out.insert("signature_changes".to_owned(), Value::Array(signature_changes));
    out.insert(
        "summary".to_owned(),
        json!({
            "seeds": seed_ids.len(),
            "public_seeds": public_seeds.len(),
            "affected": reached.len(),
            "by_context": count_by(reached.iter().map(|node| node.context.clone())),
            "by_role": count_by(reached.iter().map(|node| node.role.clone())),
        }),
    );
    if truncated {
        out.insert("truncated".to_owned(), json!(true));
    }
    Ok(Value::Object(out))
}

/// PHP's `collisions`: the other graphs of the workspace that reference a seed, grouped by graph (by
/// id), kept when their owner's work is open, each with its owner described and the seeds it shares
/// (by reference id). One read of the references (newest graphs first, at most [`MAX_COLLISION_ROWS`]),
/// one of their graphs, and the owners in batches.
async fn collisions(
    ws: &CurrentWorkspace,
    graph: &Graph,
    seeds: &[(&GraphReference, &GraphNode)],
    truncated: &mut bool,
) -> laravel::Result<Vec<Value>> {
    let labels: HashMap<u64, String> = seeds.iter().map(|(_, node)| (node.id, label_of(node))).collect();
    if labels.is_empty() {
        return Ok(Vec::new());
    }
    let seed_nodes = ws
        .query::<GraphReference>()
        .filter(GraphReference::graph_id.eq(graph.id) & GraphReference::change.is_in(SEED_CHANGES.to_vec()))
        .select_column(GraphReference::graph_node_id);
    // Newest graphs first, so the cap keeps recent (likely open) work rather than old finished
    // graphs (fix round 1, review I2); the groups come out by graph id ascending (the BTreeMap).
    let mut rows = ws
        .query::<GraphReference>()
        .filter(GraphReference::graph_node_id.is_in(seed_nodes) & GraphReference::graph_id.ne(graph.id))
        .order_by(GraphReference::graph_id.expr().desc())
        .order_by(GraphReference::id)
        .limit(MAX_COLLISION_ROWS + 1)
        .get()
        .await?;
    if rows.len() as u64 > MAX_COLLISION_ROWS {
        rows.truncate(MAX_COLLISION_ROWS as usize);
        *truncated = true;
    }
    rows.retain(|row| labels.contains_key(&row.graph_node_id));
    let mut grouped: BTreeMap<u64, Vec<&GraphReference>> = BTreeMap::new();
    for row in &rows {
        grouped.entry(row.graph_id).or_default().push(row);
    }
    let ids: Vec<u64> = grouped.keys().copied().collect();
    let mut graphs: HashMap<u64, Graph> = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        for other in ws
            .query::<Graph>()
            .filter(Graph::id.is_in(chunk.to_vec()))
            .get()
            .await?
        {
            graphs.insert(other.id, other);
        }
    }
    let owners: Vec<(String, u64)> = graphs
        .values()
        .map(|other| (other.owner_type.clone(), other.owner_id))
        .collect();
    let open = open_owners(ws, &owners).await?;
    let open_owners: Vec<(String, u64)> = owners.into_iter().filter(|owner| open.contains(owner)).collect();
    let described = describe_owners(ws, &open_owners).await?;
    Ok(grouped
        .into_iter()
        .filter_map(|(graph_id, rows)| {
            let other = graphs.get(&graph_id)?;
            let owner = (other.owner_type.clone(), other.owner_id);
            if !open.contains(&owner) {
                return None;
            }
            Some(json!({
                "graph_id": graph_id,
                "graph": other.title,
                "stage": other.stage,
                "owner": described.get(&owner).cloned().unwrap_or(Value::Null),
                "shared": rows
                    .iter()
                    .map(|row| json!({ "label": labels[&row.graph_node_id], "their_change": row.change }))
                    .collect::<Vec<Value>>(),
            }))
        })
        .collect())
}

/// PHP's `signatureChanges`: for each seed function whose reference records a signature, the latest
/// signature another graph recorded for it (`updated_at` then id, descending; the first non-empty
/// one), when it differs. One read per [`CHUNK`] seed functions, not one per seed.
async fn signature_changes(
    ws: &CurrentWorkspace,
    graph: &Graph,
    seeds: &[(&GraphReference, &GraphNode)],
    truncated: &mut bool,
) -> laravel::Result<Vec<Value>> {
    let signature = |reference: &GraphReference| {
        reference
            .meta
            .as_ref()
            .and_then(|meta| meta.get("signature"))
            .filter(|signature| !signature.is_null())
            .cloned()
    };
    let functions: Vec<(&GraphReference, &GraphNode)> = seeds
        .iter()
        .filter(|(reference, node)| node.kind == "function" && signature(reference).is_some())
        .copied()
        .collect();
    if functions.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids: Vec<u64> = functions.iter().map(|(_, node)| node.id).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut previous: HashMap<u64, Value> = HashMap::new();
    let mut left = MAX_SIGNATURE_ROWS;
    for chunk in ids.chunks(CHUNK) {
        if left == 0 {
            *truncated = true;
            break;
        }
        let mut rows = ws
            .query::<GraphReference>()
            .filter(
                GraphReference::graph_node_id.is_in(chunk.to_vec())
                    & GraphReference::graph_id.ne(graph.id)
                    & GraphReference::meta.is_not_null(),
            )
            .order_by(GraphReference::graph_node_id)
            .order_by(GraphReference::updated_at.expr().desc())
            .order_by(GraphReference::id.expr().desc())
            .limit(left + 1)
            .get()
            .await?;
        if rows.len() as u64 > left {
            rows.truncate(left as usize);
            *truncated = true;
        }
        left -= rows.len() as u64;
        for row in rows {
            if previous.contains_key(&row.graph_node_id) {
                continue;
            }
            if let Some(found) = signature(&row).filter(|found| !php_empty(Some(found))) {
                previous.insert(row.graph_node_id, found);
            }
        }
    }
    Ok(functions
        .into_iter()
        .filter_map(|(reference, node)| {
            let to = signature(reference)?;
            let from = previous.get(&node.id)?;
            if *from == to {
                return None;
            }
            Some(json!({
                "key": node.key,
                "label": label_of(node),
                "visibility": node.visibility,
                "from": from,
                "to": to,
            }))
        })
        .collect())
}
