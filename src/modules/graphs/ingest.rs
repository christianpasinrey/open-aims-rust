//! Writing a graph (PHP: `IngestGraph::write`), decision D63.
//!
//! Outside the transaction the caller resolves the owner, [`validate`](super::payload::validate)s
//! the payload and checks its edges with [`unknown_endpoints`]. Then [`ingest`] runs ONE root
//! transaction (run again after a deadlock or a concurrent first insert of the same node key or graph
//! title, `retrying_conflicts` with `outermost`; D83):
//! 1. the owner row locked (`FOR UPDATE` by key), the first statement: a graph is never written for
//!    an owner a concurrent trash or force delete has removed, and two attaches to one owner queue;
//! 2. the graph by `(owner_type, owner_id, title)`, a plain read (the title's collation decides, as
//!    in PHP; under the owner's lock nobody else creates or replaces this owner's graphs, but a
//!    `graphs-delete`, which does not take the owner, may remove one: the lock below detects it);
//!    found, it is locked by key (gone meanwhile: created again), its references and edges deleted
//!    and its fields updated (`version + 1`, the creator kept); else it is created (`version 1`, the
//!    caller as creator);
//! 3. every node the payload names, computed first in PHP's order (later non-null values win on the
//!    node; the first reference to a node keeps its texts and the strongest `change`), then read in
//!    chunks of 500 `key_hash`es; every existing node this attach names (written or not: an edge
//!    endpoint of another graph, an unchanged node a reference or a new child points at) is locked in
//!    ONE `lock_all` sweep by ascending id, then every existing node it writes (a value, its new parent
//!    or only `last_referenced_at`) is stamped by `touch_all` (re-entering those locks), before any
//!    other node write, so two attaches take existing-node locks in one order; then the nodes are
//!    written level by level (files and resources, then classes and free functions, then methods: a
//!    parent exists before its children), each level in ascending `key_hash`: an existing node is
//!    updated only when a value differs (PHP's dirty check; it re-enters the sweep's lock), the
//!    missing ones inserted with one `insert_all` per level (a unique-key refusal, a concurrent first
//!    insert of the same key whose row this view cannot see, is [`IngestConflict`]: the whole root
//!    runs again, as after a refusal on the graph's title key);
//! 4. references and edges with `insert_all`, edges deduplicated by source, target and relation (the
//!    first label wins).

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde_json::{Map, Value};

use super::keys;
use super::models::{Graph, GraphEdge, GraphNode, GraphReference};
use super::owner::GraphOwner;
use super::payload::{GraphPayload, MAX_PROBLEMS};
use super::vocabulary::language_of;
use crate::actions::deadlocks::{outermost, retrying_conflicts};
use crate::core::workspace::{CurrentWorkspace, NewRow, WorkspaceViolation};
use crate::mcp::validation::php_empty;

/// Keys bound into one node read (PHP reads one node at a time).
const READ_CHUNK: usize = 500;

/// Every way an edge of this payload can name a node of it, mapped to the node's canonical key
/// (PHP's `localEndpoints`): a reference id (its class, or its file without class), `id#function`,
/// a resource id. A later entry with the same local name wins, as in PHP's array.
fn local_endpoints(payload: &GraphPayload) -> HashMap<String, String> {
    let mut endpoints = HashMap::new();
    let repo = &payload.repo;
    for reference in &payload.references {
        let anchor = match reference.class() {
            Some(class) => keys::class(repo, &reference.file, class),
            None => keys::file(repo, &reference.file),
        };
        endpoints.insert(reference.id.clone(), anchor);
        for function in &reference.functions {
            endpoints.insert(
                format!("{}#{}", reference.id, function.name),
                keys::function(repo, &reference.file, reference.class(), &function.name),
            );
        }
    }
    for resource in &payload.resources {
        endpoints.insert(
            resource.id.clone(),
            keys::resource(repo, &resource.kind, &resource.name),
        );
    }
    endpoints
}

/// The `key_hash`es of `keys` that name a node of this workspace, one read per [`READ_CHUNK`].
async fn existing_hashes(ws: &CurrentWorkspace, hashes: Vec<String>) -> laravel::Result<HashSet<String>> {
    let mut found = HashSet::new();
    for chunk in hashes.chunks(READ_CHUNK) {
        found.extend(
            ws.query::<GraphNode>()
                .filter(GraphNode::key_hash.is_in(chunk.to_vec()))
                .pluck(GraphNode::key_hash)
                .await?,
        );
    }
    Ok(found)
}

/// PHP's `validateEdges`: an endpoint that is not a name of this payload must be a canonical key
/// (it contains `:`) of this payload or of a node of the workspace. One `key_hash IN` read per 500
/// distinct keys (D82; PHP reads one node per endpoint), the problems in PHP's order (edge by edge,
/// `from` before `to`), at most [`MAX_PROBLEMS`]. A key that only another workspace has is unknown.
pub async fn unknown_endpoints(ws: &CurrentWorkspace, payload: &GraphPayload) -> laravel::Result<Vec<String>> {
    let endpoints = local_endpoints(payload);
    let payload_keys: HashSet<&String> = endpoints.values().collect();
    let canonical = |endpoint: &str| {
        !endpoints.contains_key(endpoint)
            && keys::is_canonical(endpoint)
            && !payload_keys.contains(&endpoint.to_owned())
    };
    let mut to_read: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for edge in &payload.edges {
        for endpoint in [&edge.from, &edge.to] {
            if canonical(endpoint) && seen.insert(endpoint.clone()) {
                to_read.push(keys::hash(endpoint));
            }
        }
    }
    let existing = existing_hashes(ws, to_read).await?;
    let mut problems = Vec::new();
    for edge in &payload.edges {
        for (side, endpoint) in [("from", &edge.from), ("to", &edge.to)] {
            let known = endpoints.contains_key(endpoint.as_str())
                || (keys::is_canonical(endpoint)
                    && (payload_keys.contains(endpoint) || existing.contains(&keys::hash(endpoint))));
            if !known && problems.len() < MAX_PROBLEMS {
                problems.push(format!(
                    "edges.{}.{side}: '{endpoint}' is not a reference, reference#function or resource of this graph, nor an existing node key.",
                    edge.key
                ));
            }
        }
    }
    Ok(problems)
}

/// The values a payload gives a node (PHP's attribute arrays of `upsertNode`, nulls dropped).
#[derive(Debug, Clone, Default, PartialEq)]
struct NodeValues {
    kind: Option<String>,
    repo: Option<String>,
    parent_key: Option<String>,
    file_path: Option<String>,
    language: Option<String>,
    namespace: Option<String>,
    class_name: Option<String>,
    class_type: Option<String>,
    function_name: Option<String>,
    signature: Option<String>,
    visibility: Option<String>,
    resource_type: Option<String>,
    resource_name: Option<String>,
    context: Option<String>,
    role: Option<String>,
    description: Option<String>,
    purpose: Option<String>,
    summary: Option<String>,
    meta: Option<Value>,
}

impl NodeValues {
    /// PHP's `fill`: every value given replaces the one before; a null keeps it.
    fn merge(&mut self, later: NodeValues) {
        macro_rules! take {
            ($($field:ident),*) => {$( if later.$field.is_some() { self.$field = later.$field; } )*};
        }
        take!(
            kind,
            repo,
            parent_key,
            file_path,
            language,
            namespace,
            class_name,
            class_type,
            function_name,
            signature,
            visibility,
            resource_type,
            resource_name,
            context,
            role,
            description,
            purpose,
            summary,
            meta
        );
    }
}

/// A node of the payload: its key, its level in the tree (0 files and resources, 1 classes and free
/// functions, 2 methods) and its merged values.
struct NodeDraft {
    key: String,
    hash: String,
    level: u8,
    values: NodeValues,
}

/// What one graph says about one node (PHP's reference row before insert).
struct ReferenceDraft {
    node_key: String,
    context: Option<String>,
    role: Option<String>,
    change: String,
    description: Option<String>,
    purpose: Option<String>,
    summary: Option<String>,
    meta: Option<Value>,
}

fn change_weight(change: &str) -> u8 {
    match change {
        "modified" => 1,
        "added" => 2,
        "removed" => 3,
        _ => 0,
    }
}

/// `array_filter` without a callback: the entries PHP's `empty()` keeps, in order.
fn filtered(entries: Vec<(&str, Option<Value>)>) -> Map<String, Value> {
    entries
        .into_iter()
        .filter_map(|(key, value)| {
            value
                .filter(|value| !php_empty(Some(value)))
                .map(|value| (key.to_owned(), value))
        })
        .collect()
}

fn some_object(map: Map<String, Value>) -> Option<Value> {
    (!map.is_empty()).then_some(Value::Object(map))
}

/// The nodes and references of `payload`, in PHP's order of `write` (`IngestGraph.php:288-381`).
struct NodePlan {
    nodes: Vec<NodeDraft>,
    references: Vec<ReferenceDraft>,
}

fn plan(payload: &GraphPayload) -> NodePlan {
    let mut order: Vec<String> = Vec::new();
    let mut nodes: HashMap<String, NodeDraft> = HashMap::new();
    let mut references: Vec<ReferenceDraft> = Vec::new();
    let mut referenced: HashMap<String, usize> = HashMap::new();
    let repo = payload.repo.clone();

    let mut upsert = |key: String, level: u8, values: NodeValues| match nodes.get_mut(&key) {
        Some(node) => node.values.merge(values),
        None => {
            order.push(key.clone());
            nodes.insert(
                key.clone(),
                NodeDraft {
                    hash: keys::hash(&key),
                    key,
                    level,
                    values,
                },
            );
        }
    };
    let mut add_reference = |draft: ReferenceDraft| match referenced.get(&draft.node_key) {
        Some(&at) => {
            if change_weight(&draft.change) > change_weight(&references[at].change) {
                references[at].change = draft.change;
            }
        }
        None => {
            referenced.insert(draft.node_key.clone(), references.len());
            references.push(draft);
        }
    };

    for reference in &payload.references {
        let file = &reference.file;
        let class = reference.class();
        let language = reference
            .language
            .clone()
            .or_else(|| language_of(file).map(str::to_owned));
        let shared = NodeValues {
            repo: Some(repo.clone()),
            file_path: Some(file.clone()),
            language: language.clone(),
            context: Some(reference.context.clone()),
            role: Some(reference.role.clone()),
            ..NodeValues::default()
        };
        let texts = NodeValues {
            description: Some(reference.description.clone()),
            purpose: Some(reference.purpose.clone()),
            summary: Some(reference.summary.clone()),
            ..NodeValues::default()
        };
        let with = |mut values: NodeValues, extra: &[&NodeValues]| {
            for extra in extra {
                values.merge((*extra).clone());
            }
            values
        };

        let file_key = keys::file(&repo, file);
        upsert(
            file_key.clone(),
            0,
            with(
                NodeValues {
                    kind: Some("file".to_owned()),
                    ..NodeValues::default()
                },
                &[&shared, &texts],
            ),
        );
        add_reference(ReferenceDraft {
            node_key: file_key.clone(),
            context: Some(reference.context.clone()),
            role: Some(reference.role.clone()),
            change: reference.change.clone(),
            description: Some(reference.description.clone()),
            purpose: Some(reference.purpose.clone()),
            summary: Some(reference.summary.clone()),
            meta: None,
        });
        let mut anchor = file_key.clone();

        if let Some(class) = class {
            let class_meta = some_object(filtered(vec![
                ("extends", reference.extends.clone().map(Value::String)),
                ("implements", reference.implements.clone()),
            ]));
            let class_key = keys::class(&repo, file, class);
            upsert(
                class_key.clone(),
                1,
                with(
                    NodeValues {
                        kind: Some("class".to_owned()),
                        parent_key: Some(file_key.clone()),
                        namespace: reference.namespace.clone(),
                        class_name: Some(class.to_owned()),
                        class_type: reference.class_type.clone(),
                        meta: class_meta.clone(),
                        ..NodeValues::default()
                    },
                    &[&shared, &texts],
                ),
            );
            add_reference(ReferenceDraft {
                node_key: class_key.clone(),
                context: Some(reference.context.clone()),
                role: Some(reference.role.clone()),
                change: reference.change.clone(),
                description: Some(reference.description.clone()),
                purpose: Some(reference.purpose.clone()),
                summary: Some(reference.summary.clone()),
                meta: class_meta,
            });
            anchor = class_key;
        }

        for function in &reference.functions {
            let function_meta = filtered(vec![
                ("signature", Some(Value::String(function.signature.clone()))),
                ("visibility", Some(Value::String(function.visibility.clone()))),
                ("lines", function.lines.clone()),
                ("side_effects", function.side_effects.clone()),
                ("throws", function.throws.clone()),
            ]);
            let mut node_meta = function_meta.clone();
            node_meta.shift_remove("signature");
            node_meta.shift_remove("visibility");
            let key = keys::function(&repo, file, class, &function.name);
            upsert(
                key.clone(),
                if class.is_some() { 2 } else { 1 },
                with(
                    NodeValues {
                        kind: Some("function".to_owned()),
                        parent_key: Some(anchor.clone()),
                        namespace: class.and(reference.namespace.clone()),
                        class_name: class.map(str::to_owned),
                        function_name: Some(function.name.clone()),
                        signature: Some(function.signature.clone()),
                        visibility: Some(function.visibility.clone()),
                        summary: Some(function.summary.clone()),
                        meta: some_object(node_meta),
                        ..NodeValues::default()
                    },
                    &[&shared],
                ),
            );
            add_reference(ReferenceDraft {
                node_key: key,
                context: Some(reference.context.clone()),
                role: Some(reference.role.clone()),
                change: function.change.clone().unwrap_or_else(|| reference.change.clone()),
                description: None,
                purpose: None,
                summary: Some(function.summary.clone()),
                meta: Some(Value::Object(function_meta)),
            });
        }
    }

    for resource in &payload.resources {
        let key = keys::resource(&repo, &resource.kind, &resource.name);
        upsert(
            key.clone(),
            0,
            NodeValues {
                kind: Some("resource".to_owned()),
                repo: Some(repo.clone()),
                resource_type: Some(resource.kind.clone()),
                resource_name: Some(resource.name.clone()),
                description: Some(resource.description.clone()),
                ..NodeValues::default()
            },
        );
        add_reference(ReferenceDraft {
            node_key: key,
            context: None,
            role: None,
            change: resource.change.clone(),
            description: Some(resource.description.clone()),
            purpose: None,
            summary: None,
            meta: None,
        });
    }

    let mut drafts: Vec<NodeDraft> = order.into_iter().filter_map(|key| nodes.remove(&key)).collect();
    drafts.sort_by(|one, other| (one.level, &one.hash).cmp(&(other.level, &other.hash)));
    NodePlan {
        nodes: drafts,
        references,
    }
}

/// The columns PHP's `fill` may change on an existing node. `Missing` leaves a column as it is.
#[derive(Fill)]
#[fills(GraphNode)]
struct NodeChanges {
    kind: Sometimes<String>,
    repo: Sometimes<String>,
    parent_node_id: Sometimes<Option<u64>>,
    file_path: Sometimes<Option<String>>,
    language: Sometimes<Option<String>>,
    namespace: Sometimes<Option<String>>,
    class_name: Sometimes<Option<String>>,
    class_type: Sometimes<Option<String>>,
    function_name: Sometimes<Option<String>>,
    signature: Sometimes<Option<String>>,
    visibility: Sometimes<Option<String>>,
    resource_type: Sometimes<Option<String>>,
    resource_name: Sometimes<Option<String>>,
    context: Sometimes<Option<String>>,
    role: Sometimes<Option<String>>,
    description: Sometimes<Option<String>>,
    purpose: Sometimes<Option<String>>,
    summary: Sometimes<Option<String>>,
    meta: Sometimes<Option<Value>>,
    last_referenced_at: Sometimes<Option<Timestamp>>,
}

/// A node's values with its parent resolved to an id, and `last_referenced_at` (PHP sets it on every
/// upsert).
struct Resolved {
    values: NodeValues,
    parent_node_id: Option<u64>,
    at: Timestamp,
}

impl Resolved {
    /// Whether these values change `node` beyond `last_referenced_at` (PHP's dirty check): such a node
    /// is written with `ws.update`; one whose only change is `last_referenced_at` ([`Self::stale`]) is
    /// stamped with the others in one `touch_all`.
    fn changes(&self, node: &GraphNode) -> bool {
        let values = &self.values;
        let differs = |new: &Option<String>, old: &Option<String>| new.is_some() && new != old;
        values.kind.as_ref().is_some_and(|kind| *kind != node.kind)
            || values.repo.as_ref().is_some_and(|repo| *repo != node.repo)
            || (self.parent_node_id.is_some() && self.parent_node_id != node.parent_node_id)
            || differs(&values.file_path, &node.file_path)
            || differs(&values.language, &node.language)
            || differs(&values.namespace, &node.namespace)
            || differs(&values.class_name, &node.class_name)
            || differs(&values.class_type, &node.class_type)
            || differs(&values.function_name, &node.function_name)
            || differs(&values.signature, &node.signature)
            || differs(&values.visibility, &node.visibility)
            || differs(&values.resource_type, &node.resource_type)
            || differs(&values.resource_name, &node.resource_name)
            || differs(&values.context, &node.context)
            || differs(&values.role, &node.role)
            || differs(&values.description, &node.description)
            || differs(&values.purpose, &node.purpose)
            || differs(&values.summary, &node.summary)
            || (values.meta.is_some() && values.meta != node.meta)
    }

    /// Whether `node`'s `last_referenced_at` is not this attach's instant.
    fn stale(&self, node: &GraphNode) -> bool {
        node.last_referenced_at != Some(self.at)
    }

    fn fill(&self) -> NodeChanges {
        fn some<T: Clone>(value: &Option<T>) -> Sometimes<Option<T>> {
            match value {
                Some(value) => Sometimes::Present(Some(value.clone())),
                None => Sometimes::Missing,
            }
        }
        let values = &self.values;
        NodeChanges {
            kind: values.kind.clone().map_or(Sometimes::Missing, Sometimes::Present),
            repo: values.repo.clone().map_or(Sometimes::Missing, Sometimes::Present),
            parent_node_id: some(&self.parent_node_id),
            file_path: some(&values.file_path),
            language: some(&values.language),
            namespace: some(&values.namespace),
            class_name: some(&values.class_name),
            class_type: some(&values.class_type),
            function_name: some(&values.function_name),
            signature: some(&values.signature),
            visibility: some(&values.visibility),
            resource_type: some(&values.resource_type),
            resource_name: some(&values.resource_name),
            context: some(&values.context),
            role: some(&values.role),
            description: some(&values.description),
            purpose: some(&values.purpose),
            summary: some(&values.summary),
            meta: some(&values.meta),
            last_referenced_at: Sometimes::Present(Some(self.at)),
        }
    }

    fn row(&self, key: &str, hash: &str) -> NewRow<GraphNode> {
        let values = self.values.clone();
        NewRow::new()
            .set(GraphNode::key, key.to_owned())
            .set(GraphNode::key_hash, hash.to_owned())
            .set(GraphNode::kind, values.kind.unwrap_or_default())
            .set(GraphNode::repo, values.repo.unwrap_or_default())
            .set(GraphNode::parent_node_id, self.parent_node_id)
            .set(GraphNode::file_path, values.file_path)
            .set(GraphNode::language, values.language)
            .set(GraphNode::namespace, values.namespace)
            .set(GraphNode::class_name, values.class_name)
            .set(GraphNode::class_type, values.class_type)
            .set(GraphNode::function_name, values.function_name)
            .set(GraphNode::signature, values.signature)
            .set(GraphNode::visibility, values.visibility)
            .set(GraphNode::resource_type, values.resource_type)
            .set(GraphNode::resource_name, values.resource_name)
            .set(GraphNode::context, values.context)
            .set(GraphNode::role, values.role)
            .set(GraphNode::description, values.description)
            .set(GraphNode::purpose, values.purpose)
            .set(GraphNode::summary, values.summary)
            .set(GraphNode::meta, values.meta)
            .set(GraphNode::last_referenced_at, Some(self.at))
    }
}

/// The nodes of this workspace with these hashes, one read per [`READ_CHUNK`].
async fn nodes_by_hash(ws: &CurrentWorkspace, hashes: &[String]) -> laravel::Result<HashMap<String, GraphNode>> {
    let mut found = HashMap::new();
    for chunk in hashes.chunks(READ_CHUNK) {
        for node in ws
            .query::<GraphNode>()
            .filter(GraphNode::key_hash.is_in(chunk.to_vec()))
            .get()
            .await?
        {
            found.insert(node.key_hash.clone(), node);
        }
    }
    Ok(found)
}

/// A first insert of a node key or of an owner's graph title that another attach committed after
/// this root's read view opened (decision D83): the root runs again with a fresh view, which sees the
/// other row and updates or replaces it. PHP answers `-32603` here. It keeps the database's own
/// error (review 4.3 fix 1 N4): when the retries run out (a duplicate no fresh view can see, such as
/// a corrupt graph of another workspace holding this owner's title) the failure logged names the key.
#[derive(Debug, thiserror::Error)]
#[error("a concurrent attach wrote the same node key or graph title first: {cause}")]
pub struct IngestConflict {
    /// The duplicate-key error as the database reported it.
    pub cause: String,
}

fn conflict_on_duplicate(error: laravel::Error) -> laravel::Error {
    if db::is_unique_violation(&error) {
        IngestConflict {
            cause: format!("{error:#}"),
        }
        .into()
    } else {
        error
    }
}

/// Upserts the planned nodes (see the module doc) and returns every node id by key, including the
/// existing nodes the edges name by canonical key (`extra`).
async fn write_nodes(
    ws: &CurrentWorkspace,
    drafts: &[NodeDraft],
    extra: &[String],
) -> laravel::Result<HashMap<String, u64>> {
    // To the second, as the column stores it and PHP's dirty check compares datetimes.
    let now: Timestamp = laravel::now().into();
    let at = Timestamp::from_second(now.as_second()).unwrap_or(now);
    let mut hashes: Vec<String> = drafts.iter().map(|draft| draft.hash.clone()).collect();
    hashes.extend(extra.iter().map(|key| keys::hash(key)));
    let mut existing = nodes_by_hash(ws, &hashes).await?;
    let mut ids: HashMap<String, u64> = existing.values().map(|node| (node.key.clone(), node.id)).collect();

    // Every existing node this attach writes (a value, its parent or only `last_referenced_at`),
    // locked and stamped in ONE sweep by ascending id before anything else (review 4.3 fix 1 N3): two
    // attaches then take existing-node locks in one order; the `ws.update` of a changed node below
    // re-enters a lock it holds. A node whose parent is new gets that parent's id: it is written.
    let written: Vec<u64> = drafts
        .iter()
        .filter_map(|draft| {
            let node = existing.get(&draft.hash)?;
            let parent_known = draft.values.parent_key.as_ref().is_none_or(|key| ids.contains_key(key));
            let resolved = Resolved {
                parent_node_id: draft.values.parent_key.as_ref().and_then(|key| ids.get(key).copied()),
                values: draft.values.clone(),
                at,
            };
            (!parent_known || resolved.changes(node) || resolved.stale(node)).then_some(node.id)
        })
        .collect();
    // Every existing node the attach names, written or not (an edge endpoint of another graph, an
    // unchanged node already stamped this second that a reference or a new child will point at), is
    // locked first in that same ascending sweep (Task 4.5, review 4.4 carried m1); `touch_all` then
    // re-enters the locks of the written ones.
    let named: Vec<u64> = existing.values().map(|node| node.id).collect();
    if !named.is_empty() {
        ws.lock_all::<GraphNode>(&named).await?;
    }
    if !written.is_empty() {
        ws.touch_all::<GraphNode>(&written, GraphNode::last_referenced_at, at)
            .await?;
    }

    for level in 0..=2_u8 {
        let mut missing: Vec<(&NodeDraft, Resolved)> = Vec::new();
        for draft in drafts.iter().filter(|draft| draft.level == level) {
            let resolved = Resolved {
                parent_node_id: draft.values.parent_key.as_ref().and_then(|key| ids.get(key).copied()),
                values: draft.values.clone(),
                at,
            };
            match existing.get(&draft.hash) {
                Some(node) => {
                    if resolved.changes(node) {
                        ws.update(node, resolved.fill()).await?;
                    }
                }
                None => missing.push((draft, resolved)),
            }
        }
        if missing.is_empty() {
            continue;
        }
        let rows: Vec<NewRow<GraphNode>> = missing
            .iter()
            .map(|(draft, resolved)| resolved.row(&draft.key, &draft.hash))
            .collect();
        // Another attach inserted one of these keys after this root's read view opened: the row is
        // invisible here (REPEATABLE READ), so the whole root runs again with a fresh view.
        ws.insert_all(rows).await.map_err(conflict_on_duplicate)?;
        let inserted: Vec<String> = missing.iter().map(|(draft, _)| draft.hash.clone()).collect();
        let read = nodes_by_hash(ws, &inserted).await?;
        for node in read.into_values() {
            ids.insert(node.key.clone(), node.id);
            existing.insert(node.key_hash.clone(), node);
        }
    }
    Ok(ids)
}

#[derive(Fill)]
#[fills(Graph)]
struct NewGraph {
    owner_type: String,
    owner_id: u64,
    title: String,
    summary: String,
    stage: String,
    repo: String,
    ref_: String,
    version: u32,
    created_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Graph)]
struct GraphChanges {
    summary: String,
    stage: String,
    repo: String,
    ref_: String,
    version: u32,
}

/// The graph of `owner` titled like the payload, created or replaced (step 2 of the module doc).
async fn graph_for(
    ws: &CurrentWorkspace,
    owner: &GraphOwner,
    payload: &GraphPayload,
    user_id: u64,
) -> laravel::Result<Graph> {
    let found = ws
        .query::<Graph>()
        .filter(
            Graph::owner_type.eq(owner.owner_type())
                & Graph::owner_id.eq(owner.owner_id())
                & Graph::title.eq(&payload.title),
        )
        .first()
        .await?;
    let locked = match found {
        Some(graph) => match ws.lock(&graph).await {
            Ok(graph) => Some(graph),
            // Deleted since the read (by a graph delete that does not hold the owner): create it again.
            Err(error)
                if matches!(
                    error.downcast_ref::<WorkspaceViolation>(),
                    Some(WorkspaceViolation::OutsideWorkspace)
                ) =>
            {
                None
            }
            Err(error) => return Err(error),
        },
        None => None,
    };
    let Some(graph) = locked else {
        return ws
            .create(NewGraph {
                owner_type: owner.owner_type().to_owned(),
                owner_id: owner.owner_id(),
                title: payload.title.clone(),
                summary: payload.summary.clone(),
                stage: payload.stage.clone(),
                repo: payload.repo.clone(),
                ref_: payload.r#ref.clone(),
                version: 1,
                created_by_user_id: Some(user_id),
            })
            .await
            .map_err(conflict_on_duplicate);
    };
    // PHP's `$graph->references()->delete()` and `edges()->delete()`: a few statements per 500 rows
    // (the graph and its owner are locked, and only an ingest under the owner's lock writes them).
    ws.force_delete_owned_by::<GraphReference, Graph>(&graph, GraphReference::graph_id)
        .await?;
    ws.force_delete_owned_by::<GraphEdge, Graph>(&graph, GraphEdge::graph_id)
        .await?;
    let version = graph
        .version
        .checked_add(1)
        .ok_or_else(|| laravel::Error::msg("the graph's version is at the column's limit"))?;
    ws.update(
        &graph,
        GraphChanges {
            summary: payload.summary.clone(),
            stage: payload.stage.clone(),
            repo: payload.repo.clone(),
            ref_: payload.r#ref.clone(),
            version,
        },
    )
    .await
}

/// Stores `payload` as the graph of `owner` titled like it (see the module doc). `payload` passed
/// [`validate`](super::payload::validate), [`unknown_endpoints`] and
/// [`unwritable`](super::payload::unwritable). An owner gone since it was resolved is
/// [`OwnerGone`](super::owner::OwnerGone) and nothing is written. Must not run inside another
/// transaction.
pub async fn ingest(
    ws: &CurrentWorkspace,
    owner: &GraphOwner,
    payload: &GraphPayload,
    user_id: u64,
) -> laravel::Result<Graph> {
    let plan = plan(payload);
    let endpoints = local_endpoints(payload);
    let planned: HashSet<&str> = plan.nodes.iter().map(|node| node.key.as_str()).collect();
    let mut extra: Vec<String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for edge in &payload.edges {
        for endpoint in [&edge.from, &edge.to] {
            let key = endpoints.get(endpoint.as_str()).unwrap_or(endpoint);
            if !planned.contains(key.as_str()) && seen.insert(key.as_str()) {
                extra.push(key.clone());
            }
        }
    }

    let conflict = |error: &laravel::Error| error.downcast_ref::<IngestConflict>().is_some();
    retrying_conflicts(
        || async {
            db::transaction(async |transaction| {
                outermost(transaction.level())?;
                owner.lock(ws).await?;
                let graph = graph_for(ws, owner, payload, user_id).await?;
                let ids = write_nodes(ws, &plan.nodes, &extra).await?;
                let node_id = |key: &str| {
                    ids.get(key)
                        .copied()
                        .ok_or_else(|| laravel::Error::msg("a node the graph names was not written"))
                };

                let mut references = Vec::with_capacity(plan.references.len());
                for reference in &plan.references {
                    references.push(
                        NewRow::<GraphReference>::new()
                            .set(GraphReference::graph_id, graph.id)
                            .set(GraphReference::graph_node_id, node_id(&reference.node_key)?)
                            .set(GraphReference::context, reference.context.clone())
                            .set(GraphReference::role, reference.role.clone())
                            .set(GraphReference::change, reference.change.clone())
                            .set(GraphReference::description, reference.description.clone())
                            .set(GraphReference::purpose, reference.purpose.clone())
                            .set(GraphReference::summary, reference.summary.clone())
                            .set(GraphReference::meta, reference.meta.clone()),
                    );
                }
                ws.insert_all(references).await?;

                let mut edges = Vec::new();
                let mut unique = HashSet::new();
                for edge in &payload.edges {
                    let source = node_id(endpoints.get(edge.from.as_str()).unwrap_or(&edge.from))?;
                    let target = node_id(endpoints.get(edge.to.as_str()).unwrap_or(&edge.to))?;
                    if unique.insert((source, target, edge.relation.clone())) {
                        edges.push(
                            NewRow::<GraphEdge>::new()
                                .set(GraphEdge::graph_id, graph.id)
                                .set(GraphEdge::source_node_id, source)
                                .set(GraphEdge::target_node_id, target)
                                .set(GraphEdge::relation, edge.relation.clone())
                                .set(GraphEdge::label, edge.label.clone()),
                        );
                    }
                }
                ws.insert_all(edges).await?;
                Ok(graph)
            })
            .await
        },
        conflict,
    )
    .await
}
