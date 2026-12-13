use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::{Project, ProjectMilestone};

/// The `owner_type` PHP stores for a graph of an issue (no morph map: the class name; checked on a
/// row PHP wrote, task 4.0).
pub const OWNER_ISSUE: &str = r"App\Modules\Issues\Models\Issue";
/// The `owner_type` PHP stores for a graph of a project.
pub const OWNER_PROJECT: &str = r"App\Modules\Projects\Models\Project";
/// The `owner_type` PHP stores for a graph of a project milestone.
pub const OWNER_MILESTONE: &str = r"App\Modules\Projects\Models\ProjectMilestone";

/// The owner classes the door scopes, in PHP's order of `graphs-attach`'s `owner_type`.
pub const GRAPH_OWNERS: [&str; 3] = [OWNER_ISSUE, OWNER_PROJECT, OWNER_MILESTONE];

/// A code graph (PHP's `App\Modules\Graphs\Models\Graph`), owned polymorphically by an issue, a
/// project or a milestone (morph `owner`).
///
/// In the workspace by its `workspace_id` alone (PHP's `BelongsToWorkspace`; ruling D81): a graph
/// whose owner is trashed, deleted, of an unknown type or (a corrupt copy) of another workspace is
/// still the workspace's row, visible and deletable through the door, as PHP shows it (D65).
///
/// The owner is checked when a graph is written: `created_in` narrows the rows `ws.create` may leave
/// to those whose owner the door sees (live, under live parents), branch by branch as for plans and
/// media, so a new graph of an unknown owner type, of another workspace's owner or of a trashed owner
/// is `OutsideWorkspace`. The owner cannot be declared in `REFERENCES`. A new owner class must be
/// added to `created_in`, [`GRAPH_OWNERS`] and the door's `refuse_polymorphic_dependants`.
#[model]
pub struct Graph {
    pub id: u64,
    pub workspace_id: u64,
    pub owner_type: String,
    pub owner_id: u64,
    pub title: String,
    pub summary: String,
    pub stage: String,
    pub repo: String,
    #[column("ref")]
    #[serde(rename = "ref")]
    pub ref_: String,
    #[default]
    pub version: u32,
    pub created_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for Graph {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(Graph::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[Reference::member(Graph::created_by_user_id)];
    // PHP never moves a graph to another owner nor changes its creator (`IngestGraph` updates the
    // title, summary, stage, repo, ref and version of the graph it found by owner and title).
    const IMMUTABLE: &'static [&'static str] = &[
        Graph::owner_type.name(),
        Graph::owner_id.name(),
        Graph::created_by_user_id.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        Graph::workspace_id.eq(workspace_id)
    }

    fn created_in(workspace_id: u64) -> Condition {
        Graph::workspace_id.eq(workspace_id)
            & ((Graph::owner_type.eq(OWNER_ISSUE) & owned_through::<Self, Issue>(Graph::owner_id, workspace_id))
                | (Graph::owner_type.eq(OWNER_PROJECT) & owned_through::<Self, Project>(Graph::owner_id, workspace_id))
                | (Graph::owner_type.eq(OWNER_MILESTONE)
                    & owned_through::<Self, ProjectMilestone>(Graph::owner_id, workspace_id)))
    }
}

/// The owner decides the workspace, so the definition sets none of `workspace_id`, `owner_type` or
/// `owner_id`: pass all three.
#[factory(Graph)]
pub struct GraphFactory;

impl GraphFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Graph> {
        create!(Graph {
            title: fake.unique().slug(),
            summary: fake.sentence(),
            stage: "planned",
            repo: "acme/app",
            ref_: "main",
            version: 1_u32,
            ..
        })
    }
}

/// A canonical code node of the workspace (PHP's `GraphNode`), shared by every graph that
/// references it; `key_hash` is unique per workspace.
#[model]
pub struct GraphNode {
    pub id: u64,
    pub workspace_id: u64,
    pub key: String,
    pub key_hash: String,
    pub kind: String,
    pub repo: String,
    pub parent_node_id: Option<u64>,
    pub file_path: Option<String>,
    pub language: Option<String>,
    pub namespace: Option<String>,
    pub class_name: Option<String>,
    pub class_type: Option<String>,
    pub function_name: Option<String>,
    pub signature: Option<String>,
    pub visibility: Option<String>,
    pub resource_type: Option<String>,
    pub resource_name: Option<String>,
    pub context: Option<String>,
    pub role: Option<String>,
    pub description: Option<String>,
    pub purpose: Option<String>,
    pub summary: Option<String>,
    pub meta: Option<serde_json::Value>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub last_referenced_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GraphNode {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(GraphNode::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<GraphNode, _>(GraphNode::parent_node_id)];
    // The canonical key is the node's identity: PHP finds a node by `key_hash` and never rewrites it.
    const IMMUTABLE: &'static [&'static str] = &[GraphNode::key.name(), GraphNode::key_hash.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        GraphNode::workspace_id.eq(workspace_id)
    }
}

/// The workspace decides everything else: pass `workspace_id` (and `parent_node_id` if any).
#[factory(GraphNode)]
pub struct GraphNodeFactory;

impl GraphNodeFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<GraphNode> {
        let key = format!("acme/app:src/{}.php", fake.unique().slug());
        create!(GraphNode {
            key_hash: hex::encode(Sha256::digest(key.as_bytes())),
            key: key,
            kind: "file",
            repo: "acme/app",
            ..
        })
    }
}

/// A graph's use of a node (PHP's `GraphReference`), with what the graph says about it. Owned
/// through its graph. Not a join row: `change` is required and has no default.
#[model]
pub struct GraphReference {
    pub id: u64,
    pub graph_id: u64,
    pub graph_node_id: u64,
    pub context: Option<String>,
    pub role: Option<String>,
    pub change: String,
    pub description: Option<String>,
    pub purpose: Option<String>,
    pub summary: Option<String>,
    pub meta: Option<serde_json::Value>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GraphReference {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Graph, _>(GraphReference::graph_id),
        Reference::parent::<GraphNode, _>(GraphReference::graph_node_id),
    ];
    // PHP deletes a graph's references and inserts them again; it never repoints one.
    const IMMUTABLE: &'static [&'static str] = &[GraphReference::graph_id.name(), GraphReference::graph_node_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Graph>(GraphReference::graph_id, workspace_id)
    }
}

/// The graph and the node decide the workspace: pass `graph_id` and `graph_node_id`.
#[factory(GraphReference)]
pub struct GraphReferenceFactory;

impl GraphReferenceFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<GraphReference> {
        create!(GraphReference {
            change: "unchanged",
            ..
        })
    }
}

/// An edge between two nodes as one graph draws it (PHP's `GraphEdge`). Owned through its graph.
#[model]
pub struct GraphEdge {
    pub id: u64,
    pub graph_id: u64,
    pub source_node_id: u64,
    pub target_node_id: u64,
    pub relation: String,
    pub label: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for GraphEdge {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Graph, _>(GraphEdge::graph_id),
        Reference::parent::<GraphNode, _>(GraphEdge::source_node_id),
        Reference::parent::<GraphNode, _>(GraphEdge::target_node_id),
    ];
    // PHP deletes a graph's edges and inserts them again; it never changes one.
    const IMMUTABLE: &'static [&'static str] = &[
        GraphEdge::graph_id.name(),
        GraphEdge::source_node_id.name(),
        GraphEdge::target_node_id.name(),
        GraphEdge::relation.name(),
        GraphEdge::label.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Graph>(GraphEdge::graph_id, workspace_id)
    }
}

/// The graph and the nodes decide the workspace: pass `graph_id`, `source_node_id` and
/// `target_node_id`.
#[factory(GraphEdge)]
pub struct GraphEdgeFactory;

impl GraphEdgeFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<GraphEdge> {
        create!(GraphEdge { relation: "calls", .. })
    }
}
