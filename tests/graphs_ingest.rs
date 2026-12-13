//! The graph ingest and its two tools beyond what the PHP fixture pins
//! (`mcp-calls-graphs-ingest.json`, replayed in `tests/mcp_tools.rs`): PHP's own tests of them
//! (IngestGraphTest, GraphsSchemaTest and the attach and owner cases of GraphsToolsTest) and who may
//! call `graphs-attach` (decision D75: everyone, guests included).

mod support;

use app::core::workspace::CurrentWorkspace;
use app::modules::graphs::ingest::{ingest, unknown_endpoints};
use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference, OWNER_ISSUE, OWNER_MILESTONE};
use app::modules::graphs::owner::GraphOwner;
use app::modules::graphs::payload::validate;
use app::modules::graphs::schema;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call_tool, error_text, payload};
use support::{WsFixture, join, two_workspaces};

const BASE: &str = "open-aims:app/Modules/Issues/Mcp/Tools/IssuesUpdate.php";

fn function(overrides: Value) -> Value {
    let mut function = json!({
        "name": "handle",
        "signature": "handle(Request $request): Response",
        "visibility": "public",
        "summary": "Applies the partial update.",
    });
    merge(&mut function, overrides);
    function
}

fn reference(overrides: Value) -> Value {
    let mut reference = json!({
        "id": "update",
        "file": "app/Modules/Issues/Mcp/Tools/IssuesUpdate.php",
        "context": "backend",
        "role": "mcp_tool",
        "change": "modified",
        "namespace": "App\\Modules\\Issues\\Mcp\\Tools",
        "class": "IssuesUpdate",
        "class_type": "class",
        "description": "MCP tool that partially updates an issue.",
        "purpose": "Entry point for Claude to change an issue.",
        "summary": "Resolves and stores the milestone.",
        "functions": [
            function(json!({})),
            function(json!({
                "name": "schema",
                "signature": "schema(JsonSchema $schema): array",
                "summary": "Declares the milestone parameter.",
            })),
        ],
    });
    merge(&mut reference, overrides);
    reference
}

fn resolver_reference() -> Value {
    reference(json!({
        "id": "resolver",
        "file": "app/Modules/Issues/Mcp/Tools/ResolvesIssueRefs.php",
        "class": "ResolvesIssueRefs",
        "class_type": "trait",
        "summary": "Adds the milestone lookup.",
        "functions": [function(json!({
            "name": "resolveProjectMilestone",
            "signature": "resolveProjectMilestone(?int $projectId, string $reference): array",
            "visibility": "private",
            "summary": "Finds a milestone by id or name inside a project.",
        }))],
    }))
}

fn graph_payload(overrides: Value) -> Value {
    let mut payload = json!({
        "title": "Milestones",
        "summary": "Link issues to milestones.",
        "stage": "implemented",
        "repo": "open-aims",
        "ref": "feat/issue-milestones",
        "references": [reference(json!({}))],
        "resources": [],
        "edges": [],
    });
    merge(&mut payload, overrides);
    payload
}

fn merge(target: &mut Value, overrides: Value) {
    for (key, value) in overrides.as_object().unwrap() {
        target[key] = value.clone();
    }
}

fn without(mut value: Value, key: &str) -> Value {
    value.as_object_mut().unwrap().remove(key);
    value
}

/// PHP's `IngestGraph` called directly: the problems as PHP's message, or the graph.
async fn attach(
    ws: &CurrentWorkspace,
    owner: &GraphOwner,
    payload: &Value,
    user_id: u64,
) -> laravel::Result<Result<Graph, String>> {
    let graph = match validate(payload) {
        Ok(graph) => graph,
        Err(invalid) => return Ok(Err(invalid.to_string())),
    };
    let problems = unknown_endpoints(ws, &graph).await?;
    if !problems.is_empty() {
        return Ok(Err(format!("Invalid graph: {}", problems.join(" "))));
    }
    Ok(Ok(ingest(ws, owner, &graph, user_id).await?))
}

async fn node(key: &str) -> laravel::Result<GraphNode> {
    Ok(GraphNode::query()
        .filter(GraphNode::key.eq(key))
        .first()
        .await?
        .expect("the node"))
}

async fn nodes_of(fix: &WsFixture) -> laravel::Result<u64> {
    GraphNode::query()
        .filter(GraphNode::workspace_id.eq(fix.workspace.id))
        .count()
        .await
}

async fn project_of(fix: &WsFixture) -> laravel::Result<Project> {
    create!(Project::factory() { workspace: &fix.workspace }).await
}

// ---- ported from PHP: IngestGraphTest ----

#[laravel::test]
async fn creates_canonical_file_class_and_function_nodes_with_their_hierarchy(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let issue = a.issues[0].clone();
    let graph = attach(
        &ws,
        &GraphOwner::Issue(Box::new(issue.clone())),
        &graph_payload(json!({})),
        a.user.id,
    )
    .await?
    .unwrap();

    let file = node(BASE).await?;
    let class = node(&format!("{BASE}#IssuesUpdate")).await?;
    let handle = node(&format!("{BASE}#IssuesUpdate::handle")).await?;
    assert_eq!(nodes_of(&a).await?, 4);
    assert_eq!(
        (file.kind.as_str(), file.language.as_deref(), file.parent_node_id),
        ("file", Some("php"), None)
    );
    assert_eq!((class.kind.as_str(), class.parent_node_id), ("class", Some(file.id)));
    assert_eq!(class.namespace.as_deref(), Some("App\\Modules\\Issues\\Mcp\\Tools"));
    assert_eq!(class.class_type.as_deref(), Some("class"));
    assert_eq!(
        (handle.kind.as_str(), handle.parent_node_id),
        ("function", Some(class.id))
    );
    assert_eq!(handle.signature.as_deref(), Some("handle(Request $request): Response"));
    assert_eq!(handle.visibility.as_deref(), Some("public"));
    assert_eq!(handle.context.as_deref(), Some("backend"));
    assert_eq!((graph.version, graph.stage.as_str()), (1, "implemented"));
    assert_eq!((graph.owner_type.as_str(), graph.owner_id), (OWNER_ISSUE, issue.id));
    assert_eq!(graph.created_by_user_id, Some(a.user.id));
    let references = GraphReference::query()
        .filter(GraphReference::graph_id.eq(graph.id))
        .count()
        .await?;
    assert_eq!(references, 4);
    Ok(())
}

#[laravel::test]
async fn shares_nodes_between_graphs_and_keeps_the_texts_of_each_graph(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = project_of(&a).await?;
    let first = attach(
        &ws,
        &GraphOwner::Issue(Box::new(a.issues[0].clone())),
        &graph_payload(json!({})),
        a.user.id,
    )
    .await?
    .unwrap();
    let second = attach(
        &ws,
        &GraphOwner::Project(project),
        &graph_payload(json!({
            "title": "Roadmap",
            "references": [reference(json!({
                "summary": "Second look at the tool.",
                "functions": [function(json!({ "summary": "Handles it the second way." }))],
            }))],
        })),
        a.user.id,
    )
    .await?
    .unwrap();

    let handle = node(&format!("{BASE}#IssuesUpdate::handle")).await?;
    assert_eq!(nodes_of(&a).await?, 4);
    assert_eq!(handle.summary.as_deref(), Some("Handles it the second way."));
    let summary_in = async |graph: &Graph| -> laravel::Result<Option<String>> {
        Ok(GraphReference::query()
            .filter(GraphReference::graph_id.eq(graph.id) & GraphReference::graph_node_id.eq(handle.id))
            .first()
            .await?
            .and_then(|reference| reference.summary))
    };
    assert_eq!(
        summary_in(&first).await?.as_deref(),
        Some("Applies the partial update.")
    );
    assert_eq!(
        summary_in(&second).await?.as_deref(),
        Some("Handles it the second way.")
    );
    Ok(())
}

#[laravel::test]
async fn replaces_references_and_edges_when_a_graph_is_sent_again_with_the_same_title(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let owner = GraphOwner::Issue(Box::new(a.issues[0].clone()));
    attach(
        &ws,
        &owner,
        &graph_payload(json!({
            "references": [reference(json!({})), resolver_reference()],
            "edges": [{ "from": "update#handle", "to": "resolver#resolveProjectMilestone", "relation": "calls" }],
        })),
        a.user.id,
    )
    .await?
    .unwrap();

    let graph = attach(&ws, &owner, &graph_payload(json!({ "stage": "observed" })), a.user.id)
        .await?
        .unwrap();
    assert_eq!(Graph::query().count().await?, 1);
    assert_eq!((graph.version, graph.stage.as_str()), (2, "observed"));
    assert_eq!(
        GraphReference::query()
            .filter(GraphReference::graph_id.eq(graph.id))
            .count()
            .await?,
        4
    );
    assert_eq!(
        GraphEdge::query()
            .filter(GraphEdge::graph_id.eq(graph.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test]
async fn stores_resources_and_links_edges_to_references_resources_and_existing_canonical_keys(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = project_of(&a).await?;
    attach(
        &ws,
        &GraphOwner::Issue(Box::new(a.issues[0].clone())),
        &graph_payload(json!({
            "resources": [{
                "id": "column", "type": "column", "name": "issues.project_milestone_id",
                "description": "Milestone an issue belongs to.", "change": "added",
            }],
            "edges": [{ "from": "update#handle", "to": "column", "relation": "writes" }],
        })),
        a.user.id,
    )
    .await?
    .unwrap();

    let column = node("open-aims:resource:column:issues.project_milestone_id").await?;
    let handle = node(&format!("{BASE}#IssuesUpdate::handle")).await?;
    assert_eq!(
        (column.kind.as_str(), column.resource_type.as_deref()),
        ("resource", Some("column"))
    );
    let writes = GraphEdge::query()
        .filter(
            GraphEdge::source_node_id.eq(handle.id)
                & GraphEdge::target_node_id.eq(column.id)
                & GraphEdge::relation.eq("writes"),
        )
        .exists()
        .await?;
    assert!(writes);

    let graph = attach(
        &ws,
        &GraphOwner::Project(project),
        &graph_payload(json!({
            "title": "Uses the tool",
            "references": [resolver_reference()],
            "edges": [{ "from": format!("{BASE}#IssuesUpdate::handle"), "to": "resolver#resolveProjectMilestone", "relation": "calls" }],
        })),
        a.user.id,
    )
    .await?
    .unwrap();
    let calls = GraphEdge::query()
        .filter(
            GraphEdge::graph_id.eq(graph.id)
                & GraphEdge::source_node_id.eq(handle.id)
                & GraphEdge::relation.eq("calls"),
        )
        .exists()
        .await?;
    assert!(calls);
    Ok(())
}

/// The problems of a payload sent for the fixture's first issue; nothing may be written.
async fn refused(app: &Application, payload: Value, expected: &str) -> laravel::Result<()> {
    let _ = app;
    let (a, _b) = two_workspaces(app).await?;
    let ws = a.door().await?;
    let answer = attach(
        &ws,
        &GraphOwner::Issue(Box::new(a.issues[0].clone())),
        &payload,
        a.user.id,
    )
    .await?;
    let message = answer.expect_err("refused");
    assert!(message.contains(expected), "{expected} in {message}");
    assert_eq!(Graph::query().count().await?, 0);
    assert_eq!(GraphNode::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn rejects_a_reference_missing_a_required_field_and_names_it(app: Application) -> laravel::Result<()> {
    for field in [
        "file",
        "context",
        "role",
        "change",
        "description",
        "purpose",
        "summary",
        "functions",
    ] {
        let (a, _b) = two_workspaces(&app).await?;
        let ws = a.door().await?;
        let payload = graph_payload(json!({ "references": [without(reference(json!({})), field)] }));
        let message = attach(
            &ws,
            &GraphOwner::Issue(Box::new(a.issues[0].clone())),
            &payload,
            a.user.id,
        )
        .await?
        .expect_err("refused");
        assert!(
            message.contains(&format!("references[update].{field}")),
            "{field}: {message}"
        );
    }
    assert_eq!(Graph::query().count().await?, 0);
    assert_eq!(GraphNode::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn rejects_a_function_missing_name_signature_visibility_or_summary(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    for field in ["name", "signature", "visibility", "summary"] {
        let payload = graph_payload(json!({
            "references": [reference(json!({ "functions": [without(function(json!({})), field)] }))],
        }));
        let message = attach(
            &ws,
            &GraphOwner::Issue(Box::new(a.issues[0].clone())),
            &payload,
            a.user.id,
        )
        .await?
        .expect_err("refused");
        assert!(
            message.contains(&format!("references[update].functions.0.{field}")),
            "{field}: {message}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn requires_namespace_and_class_type_when_a_class_is_given(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    for field in ["namespace", "class_type"] {
        let payload = graph_payload(json!({ "references": [without(reference(json!({})), field)] }));
        let message = attach(
            &ws,
            &GraphOwner::Issue(Box::new(a.issues[0].clone())),
            &payload,
            a.user.id,
        )
        .await?
        .expect_err("refused");
        assert!(
            message.contains(&format!("references[update].{field}")),
            "{field}: {message}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn rejects_unsafe_file_paths(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    for path in [
        "../etc/passwd",
        "/app/Models/Issue.php",
        "app/Models/../Issue.php",
        "app\\Models\\Issue.php",
        "app/Models/Issue.php#Issue",
    ] {
        let payload = graph_payload(json!({ "references": [reference(json!({ "file": path }))] }));
        let message = attach(
            &ws,
            &GraphOwner::Issue(Box::new(a.issues[0].clone())),
            &payload,
            a.user.id,
        )
        .await?
        .expect_err("refused");
        assert!(message.contains("references[update].file"), "{path}: {message}");
    }
    Ok(())
}

#[laravel::test]
async fn rejects_an_edge_endpoint_that_is_neither_in_the_graph_nor_an_existing_key(
    app: Application,
) -> laravel::Result<()> {
    refused(
        &app,
        graph_payload(json!({ "edges": [{ "from": "update#handle", "to": "ghost#run", "relation": "calls" }] })),
        "edges.0.to",
    )
    .await
}

#[laravel::test]
async fn rejects_values_outside_the_vocabulary(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let cases = [
        (json!({ "stage": "done" }), "stage"),
        (
            json!({ "references": [reference(json!({ "context": "web" }))] }),
            "references[update].context",
        ),
        (
            json!({ "references": [reference(json!({ "role": "helper" }))] }),
            "references[update].role",
        ),
        (
            json!({
                "references": [reference(json!({})), resolver_reference()],
                "edges": [{ "from": "update", "to": "resolver", "relation": "owns" }],
            }),
            "edges.0.relation",
        ),
    ];
    for (overrides, path) in cases {
        let message = attach(
            &ws,
            &GraphOwner::Issue(Box::new(a.issues[0].clone())),
            &graph_payload(overrides),
            a.user.id,
        )
        .await?
        .expect_err("refused");
        assert!(message.contains(path), "{path}: {message}");
    }
    Ok(())
}

#[laravel::test]
async fn rejects_duplicated_reference_ids(app: Application) -> laravel::Result<()> {
    refused(
        &app,
        graph_payload(json!({ "references": [reference(json!({})), reference(json!({ "file": "app/Other.php" }))] })),
        "references[update].id",
    )
    .await
}

#[laravel::test]
async fn keeps_the_nodes_of_each_workspace_apart(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    for fix in [&a, &b] {
        let ws = fix.door().await?;
        attach(
            &ws,
            &GraphOwner::Issue(Box::new(fix.issues[0].clone())),
            &graph_payload(json!({})),
            fix.user.id,
        )
        .await?
        .unwrap();
    }
    assert_eq!(nodes_of(&a).await?, 4);
    assert_eq!(nodes_of(&b).await?, 4);
    assert_eq!(GraphNode::query().count().await?, 8);
    Ok(())
}

// ---- ported from PHP: GraphsSchemaTest ----

#[laravel::test]
async fn graphs_schema_explains_every_part_by_default(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let answer = call_tool(&app, &a.user, "graphs-schema", json!({})).await;
    let text = answer["content"][0]["text"].as_str().unwrap();
    for needle in [
        "\"graph\"",
        "\"reference\"",
        "\"required_with_class\"",
        "\"function\"",
        "\"resource\"",
        "\"edge\"",
        "\"keys\"",
        "\"vocabulary\"",
        "\"limits\"",
        "\"example\"",
        "\"planned\"",
        "\"mcp_tool\"",
        "\"routes_to\"",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
    Ok(())
}

#[laravel::test]
async fn graphs_schema_returns_a_single_topic_when_asked(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let answer = call_tool(&app, &a.user, "graphs-schema", json!({ "topic": "relations" })).await;
    let text = answer["content"][0]["text"].as_str().unwrap();
    for needle in ["\"relations\"", "\"calls\"", "\"migrates\""] {
        assert!(text.contains(needle), "{needle}");
    }
    for absent in ["\"contexts\"", "\"example\""] {
        assert!(!text.contains(absent), "{absent}");
    }
    Ok(())
}

#[laravel::test]
async fn graphs_schema_rejects_an_unknown_topic(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let answer = call_tool(&app, &a.user, "graphs-schema", json!({ "topic": "everything" })).await;
    assert!(error_text(&answer).contains("topic"));
    Ok(())
}

#[test]
fn graphs_schema_defines_every_vocabulary_value_and_nothing_else() {
    for (definitions, values) in schema::definitions() {
        let keys: Vec<&str> = definitions.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys, values);
    }
}

#[laravel::test]
async fn graphs_schema_ships_an_example_that_ingests_as_is(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let issue = a.issues[0].clone();
    let graph = attach(
        &ws,
        &GraphOwner::Issue(Box::new(issue.clone())),
        &schema::example(),
        a.user.id,
    )
    .await?
    .unwrap();
    assert_eq!(graph.version, 1);
    assert_eq!(
        GraphEdge::query()
            .filter(GraphEdge::graph_id.eq(graph.id))
            .count()
            .await?,
        3
    );

    let mut arguments = schema::example();
    arguments["owner_type"] = json!("issue");
    arguments["owner"] = json!(format!("{}-{}", a.team.key, issue.number));
    let answer = call_tool(&app, &a.user, "graphs-attach", arguments).await;
    assert_eq!(payload(&answer)["version"], 2, "{answer}");
    Ok(())
}

// ---- ported from PHP: GraphsToolsTest (attach and owner cases) ----

fn tool_payload(owner_type: &str, owner: &str) -> Value {
    json!({
        "owner_type": owner_type,
        "owner": owner,
        "title": "Milestones",
        "summary": "Link issues to milestones.",
        "stage": "planned",
        "repo": "open-aims",
        "ref": "feat/issue-milestones",
        "references": [{
            "id": "update",
            "file": "app/Modules/Issues/Mcp/Tools/IssuesUpdate.php",
            "context": "backend",
            "role": "mcp_tool",
            "change": "modified",
            "namespace": "App\\Modules\\Issues\\Mcp\\Tools",
            "class": "IssuesUpdate",
            "class_type": "class",
            "description": "MCP tool that partially updates an issue.",
            "purpose": "Entry point for Claude to change an issue.",
            "summary": "Resolves and stores the milestone.",
            "functions": [{
                "name": "handle",
                "signature": "handle(Request $request): Response",
                "visibility": "public",
                "summary": "Applies the partial update.",
            }],
        }],
        "resources": [{
            "id": "column", "type": "column", "name": "issues.project_milestone_id",
            "description": "Milestone an issue belongs to.", "change": "added",
        }],
        "edges": [{ "from": "update#handle", "to": "column", "relation": "writes" }],
    })
}

#[laravel::test]
async fn graphs_attach_attaches_a_graph_to_an_issue_and_reports_its_size(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let issue = &a.issues[0];
    let answer = call_tool(
        &app,
        &a.user,
        "graphs-attach",
        tool_payload("issue", &format!("{}-{}", a.team.key, issue.number)),
    )
    .await;
    let got = payload(&answer);
    assert_eq!(
        (
            got["title"].clone(),
            got["stage"].clone(),
            got["version"].clone(),
            got["references"].clone(),
            got["edges"].clone()
        ),
        (json!("Milestones"), json!("planned"), json!(1), json!(4), json!(1))
    );
    let graph = Graph::query().first().await?.unwrap();
    assert_eq!((graph.owner_id, graph.created_by_user_id), (issue.id, Some(a.user.id)));
    Ok(())
}

#[laravel::test]
async fn graphs_attach_attaches_a_graph_to_a_project_by_slug(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = project_of(&a).await?;
    let answer = call_tool(&app, &a.user, "graphs-attach", tool_payload("project", &project.slug)).await;
    assert_eq!(answer["isError"], false, "{answer}");
    assert_eq!(Graph::query().first().await?.unwrap().owner_id, project.id);
    Ok(())
}

#[laravel::test]
async fn graphs_attach_attaches_a_graph_to_a_milestone_by_name_within_a_project(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = project_of(&a).await?;
    let milestone =
        create!(ProjectMilestone::factory() { project: &project, name: "Alpha", sort_order: 0_u32 }).await?;
    let mut arguments = tool_payload("milestone", "alpha");
    arguments["project_slug"] = json!(project.slug);
    let answer = call_tool(&app, &a.user, "graphs-attach", arguments).await;
    assert_eq!(answer["isError"], false, "{answer}");
    let graph = Graph::query().first().await?.unwrap();
    assert_eq!(
        (graph.owner_type.as_str(), graph.owner_id),
        (OWNER_MILESTONE, milestone.id)
    );
    Ok(())
}

#[laravel::test]
async fn graphs_attach_returns_the_ingest_problems_as_a_tool_error(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mut arguments = tool_payload("issue", &format!("{}-1", a.team.key));
    arguments["references"][0].as_object_mut().unwrap().remove("purpose");
    let answer = call_tool(&app, &a.user, "graphs-attach", arguments).await;
    assert!(error_text(&answer).contains("references[update].purpose"), "{answer}");
    assert_eq!(Graph::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn graphs_attach_reports_an_owner_that_does_not_exist(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let answer = call_tool(
        &app,
        &a.user,
        "graphs-attach",
        tool_payload("issue", &format!("{}-999", a.team.key)),
    )
    .await;
    assert_eq!(error_text(&answer), format!("{}-999 not found.", a.team.key));
    Ok(())
}

// ---- who may attach (decision D75) ----

/// PHP checks no role: an owner, an admin, a member and a guest each attach (and replace) a graph.
#[laravel::test]
async fn every_role_may_attach_a_graph(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let identifier = format!("{}-{}", a.team.key, a.issues[0].number);
    let mut versions = Vec::new();
    for role in ["owner", "admin", "member", "guest"] {
        let user = if role == "owner" {
            a.user.clone()
        } else {
            let user = app::models::User::factory().create().await?;
            join(&a.workspace, &user, role).await?;
            user
        };
        let answer = call_tool(&app, &user, "graphs-attach", tool_payload("issue", &identifier)).await;
        assert_eq!(answer["isError"], false, "{role}: {answer}");
        versions.push(payload(&answer)["version"].clone());
    }
    assert_eq!(versions, [json!(1), json!(2), json!(3), json!(4)]);
    let graph = Graph::query().first().await?.unwrap();
    assert_eq!(
        graph.created_by_user_id,
        Some(a.user.id),
        "the creator stays the first one"
    );
    Ok(())
}

/// An archived issue is an owner (PHP finds it); a trashed one is not.
#[laravel::test]
async fn an_archived_issue_takes_a_graph_and_a_trashed_one_does_not(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let archived = Issue::factory()
        .in_team(&a.team, &a.states[2], &a.user)
        .create()
        .number(10)
        .archived_at(laravel::now())
        .await?;
    let trashed = Issue::factory()
        .in_team(&a.team, &a.states[2], &a.user)
        .create()
        .number(11)
        .await?;
    ws.trash(&trashed).await?;
    let key = &a.team.key;
    let ok = call_tool(
        &app,
        &a.user,
        "graphs-attach",
        tool_payload("issue", &format!("{key}-{}", archived.number)),
    )
    .await;
    assert_eq!(ok["isError"], false, "{ok}");
    let gone = call_tool(
        &app,
        &a.user,
        "graphs-attach",
        tool_payload("issue", &format!("{key}-{}", trashed.number)),
    )
    .await;
    assert_eq!(error_text(&gone), format!("{key}-11 not found."));
    Ok(())
}

/// The cost arguments of D62 and D77 rely on it: `/mcp` reads at most the framework's default body
/// (`LimitBody`, 2 MiB; the route sets no other). A larger graph payload is refused before any tool
/// runs, and nothing is written.
#[laravel::test]
async fn the_mcp_body_is_capped_at_two_mebibytes(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mut arguments = tool_payload("issue", &format!("{}-1", a.team.key));
    let post = async |arguments: &Value| {
        let body = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "graphs-attach", "arguments": arguments },
        })
        .to_string();
        let size = body.len();
        let response = app
            .post("/mcp")
            .acting_as(&a.user)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .body(body)
            .await;
        (size, response.status().as_u16())
    };
    arguments["summary"] = json!("s".repeat(2 * 1024 * 1024 - 1_500));
    let (size, status) = post(&arguments).await;
    assert!(size <= 2 * 1024 * 1024, "{size}");
    assert_eq!(status, 200, "a body just under the cap is read");
    arguments["summary"] = json!("s".repeat(2 * 1024 * 1024));
    let (size, status) = post(&arguments).await;
    assert!(size > 2 * 1024 * 1024, "{size}");
    assert_eq!(status, 413, "a body past the cap is refused");
    assert_eq!(Graph::query().count().await?, 0);
    Ok(())
}

/// Review 4.3 fix 1 N4: a duplicate on the graph title key that no fresh view can see (a corrupt
/// graph of another workspace holding this owner's type, id and title: `ws.query` reads graphs by
/// `workspace_id` only, D81) reaches the root through the transaction's error chain as
/// `IngestConflict`, is retried, and the last error keeps the database's own message (the key). The
/// tool answers `-32603` as PHP would and writes nothing.
#[laravel::test]
async fn a_title_duplicate_no_view_can_see_ends_with_the_databases_error(app: Application) -> laravel::Result<()> {
    use app::modules::graphs::ingest::IngestConflict;
    let (a, b) = two_workspaces(&app).await?;
    let issue = a.issues[0].clone();
    laravel::db::query!(
        "INSERT INTO graphs (workspace_id, owner_type, owner_id, title, summary, stage, repo, `ref`, version, created_at, updated_at) \
         VALUES ({b.workspace.id}, {OWNER_ISSUE}, {issue.id}, 'Milestones', 's', 'planned', 'r', 'main', 1, NOW(), NOW())"
    )
    .update()
    .await?;
    let ws = a.door().await?;
    let graph = validate(&graph_payload(json!({}))).unwrap();
    let error = ingest(&ws, &GraphOwner::Issue(Box::new(issue.clone())), &graph, a.user.id)
        .await
        .expect_err("the corrupt copy holds the title key");
    let conflict = error
        .downcast_ref::<IngestConflict>()
        .unwrap_or_else(|| panic!("the conflict survives the transaction's error chain: {error:#}"));
    assert!(
        conflict.cause.contains("graphs_owner_type_owner_id_title_unique"),
        "the database's error is kept: {}",
        conflict.cause
    );
    let mut arguments = graph_payload(json!({}));
    arguments["owner_type"] = json!("issue");
    arguments["owner"] = json!(format!("{}-{}", a.team.key, issue.number));
    let answer = support::mcp::call(&app, &a.user, "graphs-attach", arguments).await;
    assert_eq!(answer["error"]["code"], -32603, "{answer}");
    assert_eq!(
        Graph::query()
            .filter(Graph::workspace_id.eq(a.workspace.id))
            .count()
            .await?,
        0
    );
    assert_eq!(GraphNode::query().count().await?, 0, "nothing written");
    Ok(())
}
