//! The world `tools/reference/sections/p4-3-ingest.php` dumped `mcp-calls-graphs-ingest.json` from,
//! and the replay of its cases: arguments name a milestone as `@milestone:<project>/<name>` (or
//! `@milestone0:` for its id with a leading zero), answers write its id as `<milestone:..>`, a
//! generated list of functions is `<functions:R:N>`, and every case carries the database effects PHP
//! left (the graph tables' counts per workspace and, after a write, the graph it wrote with its
//! references, edges and nodes). Keep the two in step. `tools/reference/sections/p4-4-read.php`
//! builds the same world for `mcp-calls-graphs-read.json` (Task 4.4; graph ids as `@graph:<title>`
//! in arguments and `<graph:<title>>` in texts): keep the three in step.

use app::models::User;
use app::modules::graphs::models::{Graph, GraphEdge, GraphNode, GraphReference};
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::Team;
use laravel::Application;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde_json::{Map, Value, json};

use super::join;
use super::mcp::{call, normalize};
use super::php_dataset::PhpDataset;
use super::php_dump::php_dump_dataset;

/// The fixture file this world belongs to.
pub const GRAPHS_INGEST_FILE: &str = "mcp-calls-graphs-ingest.json";

fn at(app: &Application, time: &str) {
    app.travel_to(format!("2026-01-15T{time}Z").parse::<Timestamp>().unwrap());
}

pub struct GraphsWorld {
    pub data: PhpDataset,
    pub dan: User,
    /// `(label, id)` of every milestone of the two workspaces (`B:` before B's labels).
    pub milestones: Vec<(String, u64)>,
}

impl GraphsWorld {
    pub fn user(&self, name: &str) -> &User {
        match name {
            "user_d" => &self.dan,
            other => self.data.user(other),
        }
    }

    pub fn workspaces(&self) -> [(&'static str, u64); 2] {
        [("A", self.data.a.workspace.id), ("B", self.data.b.workspace.id)]
    }
}

/// The dump's two workspaces with `p43-` emails and slugs, Cleo (member) and Dan (guest) of Alpha
/// Lab, `zeta` with milestones `Beta`, `beta` and `Gamma`, a trashed `old` with `Ancient`, a trashed
/// ENG-4 and an archived ENG-5. Leaves the clock at the dump's request time.
pub async fn graphs_world(app: &Application) -> laravel::Result<GraphsWorld> {
    let (mut a, mut b) = php_dump_dataset(app).await?;
    for (side, email, slug) in [
        (&mut a, "p43-ada@example.test", "p43-alpha-lab"),
        (&mut b, "p43-ben@example.test", "p43-beta-works"),
    ] {
        let (user_id, workspace_id) = (side.user.id, side.workspace.id);
        laravel::db::query!("UPDATE users SET email = {email} WHERE id = {user_id}")
            .update()
            .await?;
        laravel::db::query!("UPDATE workspaces SET slug = {slug} WHERE id = {workspace_id}")
            .update()
            .await?;
        side.user.email = email.to_owned();
        side.workspace.slug = slug.to_owned();
    }
    let ws_a = a.door().await?;

    at(app, "10:00:00");
    let cleo = create!(User::factory() {
        name: "Cleo Example",
        email: "p43-cleo@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;
    join(&a.workspace, &cleo, "member").await?;
    at(app, "10:01:00");
    let dan = create!(User::factory() {
        name: "Dan Example",
        email: "p43-dan@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;
    join(&a.workspace, &dan, "guest").await?;

    at(app, "10:02:00");
    let zeta = create!(Project::factory() {
        workspace: &a.workspace,
        name: "Zeta",
        slug: "zeta",
        creator_user_id: a.user.id,
        color: "#a855f7",
    })
    .await?;
    for (order, name) in (0_u32..).zip(["Beta", "beta", "Gamma"]) {
        create!(ProjectMilestone::factory() { project: &zeta, name: name, sort_order: order }).await?;
    }
    at(app, "10:03:00");
    let old = create!(Project::factory() {
        workspace: &a.workspace,
        name: "Old",
        slug: "old",
        creator_user_id: a.user.id,
        color: "#a855f7",
    })
    .await?;
    create!(ProjectMilestone::factory() { project: &old, name: "Ancient", sort_order: 0_u32 }).await?;
    ws_a.trash(&old).await?;

    at(app, "10:04:00");
    let todo = a.state("Todo").clone();
    let trashed = Issue::factory()
        .in_team(&a.team, &todo, &a.user)
        .create()
        .number(4)
        .title("Trashed issue")
        .await?;
    ws_a.trash(&trashed).await?;
    Issue::factory()
        .in_team(&a.team, &todo, &a.user)
        .create()
        .number(5)
        .title("Archived issue")
        .archived_at(laravel::now())
        .await?;
    let mut team: Team = a.team.clone();
    update!(team { issue_counter: 5_u64 }).await?;

    at(app, "12:00:00");
    let mut milestones = Vec::new();
    for (prefix, workspace_id) in [("", a.workspace.id), ("B:", b.workspace.id)] {
        let projects = Project::query()
            .filter(Project::workspace_id.eq(workspace_id))
            .get()
            .await?;
        let mut rows = Vec::new();
        for project in &projects {
            for milestone in ProjectMilestone::query()
                .filter(ProjectMilestone::project_id.eq(project.id))
                .get()
                .await?
            {
                rows.push((milestone.id, format!("{prefix}{}/{}", project.slug, milestone.name)));
            }
        }
        rows.sort();
        milestones.extend(rows.into_iter().map(|(id, label)| (label, id)));
    }
    Ok(GraphsWorld {
        data: PhpDataset { a, b, c: Some(cleo) },
        dan,
        milestones,
    })
}

// ---- Replaying the cases -------------------------------------------------------------------

/// The arguments as sent: milestone placeholders resolved, generated functions expanded.
pub fn resolve(world: &GraphsWorld, value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(|item| resolve(world, item)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| (key.clone(), resolve(world, item)))
                .collect(),
        ),
        Value::String(text) => {
            if let Some(rest) = text.strip_prefix("@milestone") {
                let (zero, label) = rest.split_once(':').unwrap();
                let id = world
                    .milestones
                    .iter()
                    .find(|(known, _)| known == label)
                    .unwrap_or_else(|| panic!("no milestone {label}"))
                    .1;
                return Value::String(format!("{zero}{id}"));
            }
            if let Some(spec) = text.strip_prefix("<functions:").and_then(|rest| rest.strip_suffix('>')) {
                let (reference, count) = spec.split_once(':').unwrap();
                let count: usize = count.parse().unwrap();
                return Value::Array(
                    (0..count)
                        .map(|f| json!({ "name": format!("f{reference}_{f}"), "signature": "s", "visibility": "public", "summary": "s" }))
                        .collect(),
                );
            }
            value.clone()
        }
        other => other.clone(),
    }
}

/// The answer's text with milestone ids written as the fixture writes them.
fn swap_text(world: &GraphsWorld, text: &str) -> String {
    let mut text = text.to_owned();
    for (label, id) in &world.milestones {
        for (from, to) in [
            (
                format!("\"identifier\":\"{id}\""),
                format!("\"identifier\":\"<milestone:{label}>\""),
            ),
            (
                format!("/milestones/{id}\""),
                format!("/milestones/<milestone:{label}>\""),
            ),
            (
                format!("Milestone {id} not found"),
                format!("Milestone <milestone:{label}> not found"),
            ),
            (
                format!("Milestone 0{id} not found"),
                format!("Milestone 0<milestone:{label}> not found"),
            ),
        ] {
            text = text.replace(&from, &to);
        }
    }
    text
}

fn iso(at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |at| json!(at.to_string()))
}

async fn email(id: Option<u64>) -> laravel::Result<Value> {
    Ok(match id {
        None => Value::Null,
        Some(id) => User::query()
            .filter(User::id.eq(id))
            .value(User::email)
            .await?
            .map_or(Value::Null, Value::String),
    })
}

async fn owner_label(owner_type: &str, id: u64) -> laravel::Result<String> {
    use app::modules::graphs::models::{OWNER_ISSUE, OWNER_PROJECT};
    if owner_type == OWNER_ISSUE {
        let Some(issue) = Issue::query().filter(Issue::id.eq(id)).first().await? else {
            return Ok(format!("issue:#{id}"));
        };
        let key = Team::query()
            .filter(Team::id.eq(issue.team_id))
            .value(Team::key)
            .await?;
        return Ok(format!("issue:{}-{}", key.unwrap_or_default(), issue.number));
    }
    if owner_type == OWNER_PROJECT {
        let slug = Project::query().filter(Project::id.eq(id)).value(Project::slug).await?;
        return Ok(format!("project:{}", slug.unwrap_or_else(|| format!("#{id}"))));
    }
    let Some(milestone) = ProjectMilestone::query()
        .filter(ProjectMilestone::id.eq(id))
        .first()
        .await?
    else {
        return Ok(format!("milestone:#{id}"));
    };
    let slug = Project::query()
        .filter(Project::id.eq(milestone.project_id))
        .value(Project::slug)
        .await?
        .unwrap_or_default();
    Ok(format!("milestone:{slug}/{}", milestone.name))
}

/// The section's `$p43_counts`.
pub async fn counts(workspaces: [(&'static str, u64); 2]) -> laravel::Result<Value> {
    let mut out = Map::new();
    for (label, workspace_id) in workspaces {
        let graph_ids = Graph::query()
            .filter(Graph::workspace_id.eq(workspace_id))
            .pluck(Graph::id)
            .await?;
        out.insert(
            label.to_owned(),
            json!({
                "graphs": graph_ids.len(),
                "graph_nodes": GraphNode::query().filter(GraphNode::workspace_id.eq(workspace_id)).count().await?,
                "graph_references": GraphReference::query().filter(GraphReference::graph_id.is_in(graph_ids.clone())).count().await?,
                "graph_edges": GraphEdge::query().filter(GraphEdge::graph_id.is_in(graph_ids)).count().await?,
            }),
        );
    }
    Ok(Value::Object(out))
}

/// The section's `$p43_graph`.
pub async fn graph_effects(graph_id: u64) -> laravel::Result<Value> {
    let graph = Graph::query().filter(Graph::id.eq(graph_id)).first().await?.unwrap();
    let node_key = async |id: u64| -> laravel::Result<String> {
        Ok(GraphNode::query()
            .filter(GraphNode::id.eq(id))
            .value(GraphNode::key)
            .await?
            .unwrap_or_default())
    };
    let references = GraphReference::query()
        .filter(GraphReference::graph_id.eq(graph_id))
        .get()
        .await?;
    let mut out = json!({
        "owner": owner_label(&graph.owner_type, graph.owner_id).await?,
        "title": graph.title,
        "summary": graph.summary,
        "stage": graph.stage,
        "repo": graph.repo,
        "ref": graph.ref_,
        "version": graph.version,
        "by": email(graph.created_by_user_id).await?,
        "created_at": iso(graph.created_at),
        "updated_at": iso(graph.updated_at),
    });
    let mut keyed = Vec::new();
    for reference in &references {
        keyed.push((node_key(reference.graph_node_id).await?, reference));
    }
    keyed.sort_by(|one, other| one.0.cmp(&other.0));
    if keyed.len() > 40 {
        let keys: Vec<&String> = keyed.iter().map(|(key, _)| key).collect();
        out["references"] = json!(keys.len());
        out["first_keys"] = json!(keys[..3]);
        out["last_keys"] = json!(keys[keys.len() - 3..]);
        out["edges"] = json!(
            GraphEdge::query()
                .filter(GraphEdge::graph_id.eq(graph_id))
                .count()
                .await?
        );
        return Ok(out);
    }
    out["references"] = Value::Array(
        keyed
            .iter()
            .map(|(key, reference)| {
                json!({
                    "key": key,
                    "context": reference.context,
                    "role": reference.role,
                    "change": reference.change,
                    "description": reference.description,
                    "purpose": reference.purpose,
                    "summary": reference.summary,
                    "meta": reference.meta,
                    "created_at": iso(reference.created_at),
                })
            })
            .collect(),
    );
    let mut edges = Vec::new();
    for edge in GraphEdge::query()
        .filter(GraphEdge::graph_id.eq(graph_id))
        .get()
        .await?
    {
        edges.push((
            node_key(edge.source_node_id).await?,
            node_key(edge.target_node_id).await?,
            edge.relation.clone(),
            edge.label.clone(),
            iso(edge.created_at),
        ));
    }
    edges.sort_by(|one, other| (&one.0, &one.1, &one.2).cmp(&(&other.0, &other.1, &other.2)));
    out["edges"] = Value::Array(
        edges
            .into_iter()
            .map(|(source, target, relation, label, created)| json!([source, target, relation, label, created]))
            .collect(),
    );
    let mut nodes = Vec::new();
    let node_ids: Vec<u64> = references.iter().map(|reference| reference.graph_node_id).collect();
    for node in GraphNode::query().filter(GraphNode::id.is_in(node_ids)).get().await? {
        let parent = match node.parent_node_id {
            Some(id) => Value::String(node_key(id).await?),
            None => Value::Null,
        };
        nodes.push((
            node.key.clone(),
            json!({
                "key": node.key,
                "kind": node.kind,
                "repo": node.repo,
                "parent": parent,
                "file_path": node.file_path,
                "language": node.language,
                "namespace": node.namespace,
                "class_name": node.class_name,
                "class_type": node.class_type,
                "function_name": node.function_name,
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
                "last_referenced_at": iso(node.last_referenced_at),
                "created_at": iso(node.created_at),
                "updated_at": iso(node.updated_at),
            }),
        ));
    }
    nodes.sort_by(|one, other| one.0.cmp(&other.0));
    out["nodes"] = Value::Array(nodes.into_iter().map(|(_, node)| node).collect());
    Ok(out)
}

pub struct Outcome {
    /// The JSON-RPC reply, milestone ids written as placeholders.
    pub reply: Value,
    pub effects: Value,
}

/// Replays every case once, in file order, on one fresh world (each case at its own frozen clock).
pub async fn replay_all(app: &Application, cases: &[Value]) -> laravel::Result<Vec<Outcome>> {
    let world = Box::pin(graphs_world(app)).await?;
    let mut outcomes = Vec::with_capacity(cases.len());
    for case in cases {
        app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
        let tool = case["tool"].as_str().unwrap();
        let arguments = resolve(&world, &case["arguments"]);
        let user = world.user(case["as"].as_str().unwrap());
        let mut reply = Box::pin(call(app, user, tool, arguments)).await;
        let mut effects = json!({ "counts": counts(world.workspaces()).await? });
        if let Some(text) = reply["result"]["content"][0]["text"].as_str().map(str::to_owned) {
            if tool == "graphs-attach" && reply["result"]["isError"] == false {
                let id = serde_json::from_str::<Value>(&text).unwrap()["id"].as_u64().unwrap();
                effects["graph"] = Box::pin(graph_effects(id)).await?;
            }
            reply["result"]["content"][0]["text"] = Value::String(swap_text(&world, &text));
        }
        outcomes.push(Outcome { reply, effects });
    }
    Ok(outcomes)
}

static OUTCOMES: tokio::sync::OnceCell<Vec<Outcome>> = tokio::sync::OnceCell::const_new();

/// This port's answer where it differs from PHP's on purpose (decisions D61 and D62): PHP answered
/// `-32603` or wrote the graph; the port refuses with these problems and writes nothing.
pub fn deviation(case: &str) -> Option<&'static str> {
    Some(match case {
        "graphs_attach_references_not_an_array_is_a_500_in_php"
        | "graphs_attach_references_a_number_is_a_500_in_php" => {
            "Invalid graph: references: The references field must be an array."
        }
        "graphs_attach_resources_not_an_array_is_a_500_in_php" => {
            "Invalid graph: resources: The resources field must be an array."
        }
        "graphs_attach_resource_without_id_matches_a_null_reference_id_is_a_500_in_php" => {
            "Invalid graph: references.0.id: The references.0.id field is required. resources.0.id: The resources.0.id field is required."
        }
        "graphs_attach_resource_id_array_matches_a_reference_id_array_is_a_500_in_php" => {
            "Invalid graph: references.0.id: The references.0.id field must be a string. resources.0.id: The resources.0.id field must be a string."
        }
        "graphs_attach_empty_class_without_namespace_is_a_500_in_php" => {
            "Invalid graph: references[empty].namespace: The references.0.namespace field is required when references.0.class is present. references[empty].class_type: The references.0.class_type field is required when references.0.class is present."
        }
        "graphs_attach_function_key_longer_than_1024_is_a_500_in_php" => {
            "Invalid graph: references[long].functions.0.name: the canonical key is longer than 1024 characters."
        }
        "graphs_attach_arrays_of_101" => {
            "Invalid graph: references[update].implements: The references.0.implements field must not have more than 100 items. references[update].functions.0.side_effects: The references.0.functions.0.side_effects field must not have more than 100 items. references[update].functions.0.throws: The references.0.functions.0.throws field must not have more than 100 items."
        }
        "graphs_attach_2001_functions" => "Invalid graph: functions: at most 2000 functions in all.",
        "graphs_attach_2001_functions_with_other_problems" => {
            "Invalid graph: stage: The selected stage is invalid. functions: at most 2000 functions in all."
        }
        _ => return None,
    })
}

/// Runs fixture case `name` of `mcp-calls-graphs-ingest.json` (all cases replay once, in order, on
/// one world) and compares the answer and the database effects with PHP's.
pub async fn assert_graphs_case(app: &Application, cases: &[Value], name: &str) -> laravel::Result<()> {
    let position = cases
        .iter()
        .position(|case| case["name"] == name)
        .expect("a case of the file");
    let case = &cases[position];
    let outcomes = OUTCOMES.get_or_try_init(|| Box::pin(replay_all(app, cases))).await?;
    let outcome = &outcomes[position];
    let (reply, expected) = (&outcome.reply, &case["response"]);
    assert_eq!(reply["jsonrpc"], "2.0", "{name}");

    if let Some(text) = deviation(name) {
        assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
        assert_eq!(
            reply["result"]["content"][0]["text"], text,
            "{name}: the documented deviation"
        );
        // Nothing written: the counts are those the case before left (PHP's writes it rolled back
        // after reading them do not count).
        let before = &cases[..position]
            .iter()
            .rev()
            .find(|earlier| earlier.get("php_rolled_back").is_none())
            .expect("an earlier case")["effects"]["counts"];
        assert_eq!(outcome.effects["counts"], *before, "{name}: nothing written");
        assert!(outcome.effects.get("graph").is_none(), "{name}");
        return Ok(());
    }

    if let Some(error) = expected.get("error") {
        assert_eq!(reply.get("error"), Some(error), "{name}: {reply}");
    } else {
        assert!(reply.get("error").is_none(), "{name}: {reply}");
        let actual = &reply["result"];
        assert_eq!(actual["isError"], expected["isError"], "{name}: {actual}");
        let expected_text = expected["content"][0]["text"].as_str().unwrap();
        match serde_json::from_str::<Value>(expected_text) {
            Ok(expected_payload) if expected_payload.is_object() || expected_payload.is_array() => {
                let text = actual["content"][0]["text"].as_str().unwrap();
                let payload = normalize(&serde_json::from_str(text).unwrap(), "graph");
                assert_eq!(payload, expected_payload, "{name}");
                assert_eq!(
                    super::mcp::keys(&payload),
                    super::mcp::keys(&expected_payload),
                    "{name}: key order"
                );
            }
            _ => assert_eq!(actual["content"][0]["text"], expected_text, "{name}"),
        }
    }
    assert_eq!(outcome.effects, case["effects"], "{name}: the database effects");
    Ok(())
}

// ---- Task 4.4: `mcp-calls-graphs-read.json` (section `p4-4-read.php`, same world) ----------

/// The fixture file of the read and delete tools.
pub const GRAPHS_READ_FILE: &str = "mcp-calls-graphs-read.json";

/// `@graph:<title>` resolved to the id the attach of that title answered.
fn resolve_graphs(graphs: &[(String, u64)], value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(|item| resolve_graphs(graphs, item)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| (key.clone(), resolve_graphs(graphs, item)))
                .collect(),
        ),
        Value::String(text) => match text.strip_prefix("@graph:") {
            Some(title) => json!(
                graphs
                    .iter()
                    .find(|(known, _)| known == title)
                    .unwrap_or_else(|| panic!("no graph {title}"))
                    .1
            ),
            None => value.clone(),
        },
        other => other.clone(),
    }
}

/// Replays every case of the read file once, in file order, on one fresh world.
pub async fn replay_read(app: &Application, cases: &[Value]) -> laravel::Result<Vec<Outcome>> {
    let world = Box::pin(graphs_world(app)).await?;
    let mut graphs: Vec<(String, u64)> = Vec::new();
    let mut outcomes = Vec::with_capacity(cases.len());
    for case in cases {
        app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
        let tool = case["tool"].as_str().unwrap();
        let arguments = resolve_graphs(&graphs, &resolve(&world, &case["arguments"]));
        let user = world.user(case["as"].as_str().unwrap());
        let mut reply = Box::pin(call(app, user, tool, arguments.clone())).await;
        if case["name"] == "graphs_delete_as_a_guest" {
            // PHP lets a guest delete; the port refuses (ruling D121). An owner then deletes the
            // graph, so the later cases see the rows PHP left.
            assert_eq!(
                super::mcp::error_text(&reply["result"]),
                "Los invitados no pueden hacer esto."
            );
            reply = Box::pin(call(app, world.user("user_a"), tool, arguments)).await;
        }
        let effects = json!({ "counts": counts(world.workspaces()).await? });
        if let Some(text) = reply["result"]["content"][0]["text"].as_str().map(str::to_owned) {
            if tool == "graphs-attach" && reply["result"]["isError"] == false {
                let id = serde_json::from_str::<Value>(&text).unwrap()["id"].as_u64().unwrap();
                graphs.push((case["arguments"]["title"].as_str().unwrap().to_owned(), id));
            }
            let mut text = swap_text(&world, &text);
            for (title, id) in &graphs {
                text = text
                    .replace(
                        &format!("Graph {id} not found"),
                        &format!("Graph <graph:{title}> not found"),
                    )
                    .replace(
                        &format!("delete graph {id} ("),
                        &format!("delete graph <graph:{title}> ("),
                    );
            }
            reply["result"]["content"][0]["text"] = Value::String(text);
        }
        outcomes.push(Outcome { reply, effects });
    }
    Ok(outcomes)
}

static READ_OUTCOMES: tokio::sync::OnceCell<Vec<Outcome>> = tokio::sync::OnceCell::const_new();

/// Runs fixture case `name` of `mcp-calls-graphs-read.json` (all cases replay once, in order, on one
/// world) and compares the answer, its key order and the row counts with PHP's.
pub async fn assert_graphs_read_case(app: &Application, cases: &[Value], name: &str) -> laravel::Result<()> {
    let position = cases
        .iter()
        .position(|case| case["name"] == name)
        .expect("a case of the file");
    let case = &cases[position];
    let outcomes = READ_OUTCOMES
        .get_or_try_init(|| Box::pin(replay_read(app, cases)))
        .await?;
    let outcome = &outcomes[position];
    let (reply, expected) = (&outcome.reply, &case["response"]);
    assert_eq!(reply["jsonrpc"], "2.0", "{name}");
    if let Some(error) = expected.get("error") {
        assert_eq!(reply.get("error"), Some(error), "{name}: {reply}");
    } else {
        assert!(reply.get("error").is_none(), "{name}: {reply}");
        let actual = &reply["result"];
        assert_eq!(actual["isError"], expected["isError"], "{name}: {actual}");
        let expected_text = expected["content"][0]["text"].as_str().unwrap();
        match serde_json::from_str::<Value>(expected_text) {
            Ok(expected_payload) if expected_payload.is_object() || expected_payload.is_array() => {
                let text = actual["content"][0]["text"].as_str().unwrap();
                let payload = normalize(&serde_json::from_str(text).unwrap(), "graph");
                assert_eq!(payload, expected_payload, "{name}");
                assert_eq!(
                    super::mcp::keys(&payload),
                    super::mcp::keys(&expected_payload),
                    "{name}: key order"
                );
            }
            _ => assert_eq!(actual["content"][0]["text"], expected_text, "{name}"),
        }
    }
    assert_eq!(outcome.effects, case["effects"], "{name}: the database effects");
    Ok(())
}

// ---- Task 4.5: `mcp-calls-graphs-map.json` (section `p4-5-map-impact.php`) ------------------

/// The fixture file of `graphs-map` and `graphs-impact`.
pub const GRAPHS_MAP_FILE: &str = "mcp-calls-graphs-map.json";

/// [`graphs_world`] plus what `p4-5-map-impact.php` adds at 10:05: a completed milestone
/// `zeta/Shipped` and ENG-6 `Platform extra` (Todo) in project `platform`, milestone `Alpha`.
pub async fn map_world(app: &Application) -> laravel::Result<GraphsWorld> {
    let mut world = Box::pin(graphs_world(app)).await?;
    let a = &world.data.a;
    at(app, "10:05:00");
    let project = async |slug: &str| -> laravel::Result<Project> {
        Ok(Project::query()
            .filter(Project::workspace_id.eq(a.workspace.id) & Project::slug.eq(slug))
            .first()
            .await?
            .expect("a project of the world"))
    };
    let zeta = project("zeta").await?;
    let shipped = create!(ProjectMilestone::factory() {
        project: &zeta,
        name: "Shipped",
        sort_order: 3_u32,
        completed_at: laravel::now(),
    })
    .await?;
    let platform = project("platform").await?;
    let alpha = ProjectMilestone::query()
        .filter(ProjectMilestone::project_id.eq(platform.id) & ProjectMilestone::name.eq("Alpha"))
        .first()
        .await?
        .expect("platform's milestone Alpha");
    Issue::factory()
        .in_team(&a.team, a.state("Todo"), &a.user)
        .create()
        .number(6)
        .title("Platform extra")
        .project_id(platform.id)
        .project_milestone_id(alpha.id)
        .await?;
    let mut team: Team = Team::query()
        .filter(Team::id.eq(a.team.id))
        .first()
        .await?
        .expect("the team");
    update!(team { issue_counter: 6_u64 }).await?;
    at(app, "12:00:00");
    world.milestones.push(("zeta/Shipped".to_owned(), shipped.id));
    Ok(world)
}

/// This port's answer where it differs from PHP's on purpose: D66, a milestone of a trashed project
/// is not found (PHP's `GraphScope` finds it and answers an empty subgraph).
pub fn map_deviation(case: &str) -> Option<&'static str> {
    match case {
        "graphs_map_subgraph_milestone_of_a_trashed_project" => Some("Milestone <milestone:old/Ancient> not found."),
        _ => None,
    }
}

/// The case before which the section trashes project `zeta` alone, by a row update with the clock
/// of the case before (block 8 of `p4-5-map-impact.php`: a milestone whose project was trashed after
/// the attach, final parity review I1).
const ZETA_TRASHED_BEFORE: &str = "graphs_impact_milestone_of_a_trashed_project";

/// Trashes project `slug` of A alone, its milestones left live (PHP's own trash trashes them too).
async fn trash_project_alone(world: &GraphsWorld, slug: &str) -> laravel::Result<()> {
    let mut project = Project::query()
        .filter(Project::workspace_id.eq(world.data.a.workspace.id) & Project::slug.eq(slug))
        .first()
        .await?
        .expect("a project of the world");
    update!(project {
        deleted_at: Some(laravel::now())
    })
    .await?;
    Ok(())
}

/// Replays every case of the map file once, in file order, on one fresh [`map_world`].
pub async fn replay_map(app: &Application, cases: &[Value]) -> laravel::Result<Vec<Outcome>> {
    let world = Box::pin(map_world(app)).await?;
    let mut graphs: Vec<(String, u64)> = Vec::new();
    let mut outcomes = Vec::with_capacity(cases.len());
    for case in cases {
        if case["name"] == ZETA_TRASHED_BEFORE {
            trash_project_alone(&world, "zeta").await?;
        }
        app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
        let tool = case["tool"].as_str().unwrap();
        let arguments = resolve_graphs(&graphs, &resolve(&world, &case["arguments"]));
        let user = world.user(case["as"].as_str().unwrap());
        let mut reply = Box::pin(call(app, user, tool, arguments)).await;
        let effects = json!({ "counts": counts(world.workspaces()).await? });
        if let Some(text) = reply["result"]["content"][0]["text"].as_str().map(str::to_owned) {
            if tool == "graphs-attach" && reply["result"]["isError"] == false {
                let id = serde_json::from_str::<Value>(&text).unwrap()["id"].as_u64().unwrap();
                graphs.push((case["arguments"]["title"].as_str().unwrap().to_owned(), id));
            }
            let mut text = swap_text(&world, &text);
            for (title, id) in &graphs {
                text = text.replace(
                    &format!("Graph {id} not found"),
                    &format!("Graph <graph:{title}> not found"),
                );
            }
            reply["result"]["content"][0]["text"] = Value::String(text);
        }
        outcomes.push(Outcome { reply, effects });
    }
    Ok(outcomes)
}

/// The section's key orders (D83), applied to the port's answer: node ids are not comparable with
/// PHP's (the ingest inserts one attach's new nodes level by level, PHP in payload order), so the
/// collections the port orders by node id are compared by key: neighbours by distance then key,
/// edges by from, to, relation, subgraph nodes by key, equal hotspot counts by key.
pub fn by_keys(mut payload: Value) -> Value {
    fn text(value: &Value, field: &str) -> String {
        value[field].as_str().unwrap_or_default().to_owned()
    }
    fn sort(list: &mut Value, key: impl Fn(&Value) -> (i64, String, String, String)) {
        if let Some(items) = list.as_array_mut() {
            items.sort_by_key(|item| key(item));
        }
    }
    let edge = |edge: &Value| (0, text(edge, "from"), text(edge, "to"), text(edge, "relation"));
    if payload.get("neighbors").is_some() {
        sort(&mut payload["neighbors"], |node| {
            (
                node["distance"].as_i64().unwrap_or_default(),
                text(node, "key"),
                String::new(),
                String::new(),
            )
        });
        sort(&mut payload["edges"], edge);
    }
    if payload.get("stats").is_some() {
        sort(&mut payload["nodes"], |node| {
            (0, text(node, "key"), String::new(), String::new())
        });
        sort(&mut payload["edges"], edge);
    }
    if payload.get("hotspots").is_some() {
        sort(&mut payload["hotspots"], |node| {
            (
                -node["graphs"].as_i64().unwrap_or_default(),
                text(node, "key"),
                String::new(),
                String::new(),
            )
        });
    }
    payload
}

static MAP_OUTCOMES: tokio::sync::OnceCell<Vec<Outcome>> = tokio::sync::OnceCell::const_new();

/// Runs fixture case `name` of `mcp-calls-graphs-map.json` (all cases replay once, in order, on one
/// world) and compares the answer, its key order and the row counts with PHP's.
pub async fn assert_graphs_map_case(app: &Application, cases: &[Value], name: &str) -> laravel::Result<()> {
    let position = cases
        .iter()
        .position(|case| case["name"] == name)
        .expect("a case of the file");
    let case = &cases[position];
    let outcomes = MAP_OUTCOMES
        .get_or_try_init(|| Box::pin(replay_map(app, cases)))
        .await?;
    let outcome = &outcomes[position];
    let (reply, expected) = (&outcome.reply, &case["response"]);
    assert_eq!(reply["jsonrpc"], "2.0", "{name}");
    if let Some(text) = map_deviation(name) {
        assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
        assert_eq!(
            reply["result"]["content"][0]["text"], text,
            "{name}: the documented deviation"
        );
    } else if let Some(error) = expected.get("error") {
        assert_eq!(reply.get("error"), Some(error), "{name}: {reply}");
    } else {
        assert!(reply.get("error").is_none(), "{name}: {reply}");
        let actual = &reply["result"];
        assert_eq!(actual["isError"], expected["isError"], "{name}: {actual}");
        let expected_text = expected["content"][0]["text"].as_str().unwrap();
        match serde_json::from_str::<Value>(expected_text) {
            Ok(expected_payload) if expected_payload.is_object() || expected_payload.is_array() => {
                let text = actual["content"][0]["text"].as_str().unwrap();
                let mut payload: Value = serde_json::from_str(text).unwrap();
                if case["tool"] == "graphs-map" {
                    payload = by_keys(payload);
                }
                let payload = super::fork::without_additions(case, normalize(&payload, "graph"), &expected_payload);
                assert_eq!(payload, expected_payload, "{name}");
                assert_eq!(
                    super::mcp::keys(&payload),
                    super::mcp::keys(&expected_payload),
                    "{name}: key order"
                );
            }
            _ => assert_eq!(actual["content"][0]["text"], expected_text, "{name}"),
        }
    }
    assert_eq!(outcome.effects, case["effects"], "{name}: the database effects");
    Ok(())
}
