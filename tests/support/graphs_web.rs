//! Task 4.6: the world `tools/reference/sections/p4-6-web.php` dumped `graphs-web.json` and
//! `inertia-graphs-map.json` from (keep the two in step), and the section's helpers: placeholders in
//! URIs, the milestone and graph ids written in answers, and the keyed form of a drawn graph.

use app::models::User;
use app::modules::graphs::models::GraphNode;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::Team;
use laravel::Application;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde_json::{Value, json};

use super::graphs_world::{GraphsWorld, map_world, resolve};
use super::mcp::call;

/// The fixture files of the web routes.
pub const GRAPHS_WEB_FILE: &str = "graphs-web.json";
pub const GRAPHS_MAP_PAGES_FILE: &str = "inertia-graphs-map.json";

fn at(app: &Application, time: &str) {
    app.travel_to(format!("2026-01-15T{time}Z").parse::<Timestamp>().unwrap());
}

/// [`map_world`] plus what `p4-6-web.php` adds: at 10:06 project `web` (milestones `M1`, `M2`) and
/// project `lone`, ENG-7 (`lone`), ENG-8 (`web`), ENG-9 and ENG-10 (`web`, `M1`); at 10:07 Nora, a
/// user with no workspace (`user_n`).
pub struct WebWorld {
    pub world: GraphsWorld,
    pub nora: User,
}

impl WebWorld {
    pub fn user(&self, name: &str) -> &User {
        match name {
            "user_n" => &self.nora,
            other => self.world.user(other),
        }
    }
}

pub async fn web_world(app: &Application) -> laravel::Result<WebWorld> {
    let mut world = Box::pin(map_world(app)).await?;
    let a = &world.data.a;
    at(app, "10:06:00");
    let web = create!(Project::factory() {
        workspace: &a.workspace,
        name: "Web",
        slug: "web",
        creator_user_id: a.user.id,
        color: "#0ea5e9",
    })
    .await?;
    let m1 = create!(ProjectMilestone::factory() { project: &web, name: "M1", sort_order: 0_u32 }).await?;
    let m2 = create!(ProjectMilestone::factory() { project: &web, name: "M2", sort_order: 1_u32 }).await?;
    let lone = create!(Project::factory() {
        workspace: &a.workspace,
        name: "Lone",
        slug: "lone",
        creator_user_id: a.user.id,
        color: "#a855f7",
    })
    .await?;
    for (number, title, project, milestone) in [
        (7_u64, "Lone work", lone.id, None),
        (8, "Web gone", web.id, None),
        (9, "Web nine", web.id, Some(m1.id)),
        (10, "Web ten", web.id, Some(m1.id)),
    ] {
        let issue = Issue::factory()
            .in_team(&a.team, a.state("Todo"), &a.user)
            .create()
            .number(number)
            .title(title)
            .project_id(project);
        match milestone {
            Some(milestone) => issue.project_milestone_id(milestone).await?,
            None => issue.await?,
        };
    }
    let mut team: Team = Team::query()
        .filter(Team::id.eq(a.team.id))
        .first()
        .await?
        .expect("the team");
    update!(team { issue_counter: 10_u64 }).await?;
    at(app, "10:07:00");
    let nora = create!(User::factory() {
        name: "Nora Example",
        email: "p46-nora@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;
    at(app, "12:00:00");
    world.milestones.push(("web/M1".to_owned(), m1.id));
    world.milestones.push(("web/M2".to_owned(), m2.id));
    Ok(WebWorld { world, nora })
}

/// Runs the fixture's `setup` calls (each must succeed); the graphs written, by title.
pub async fn web_setup(app: &Application, world: &WebWorld, setup: &[Value]) -> laravel::Result<Vec<(String, u64)>> {
    let mut graphs = Vec::new();
    for case in setup {
        app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
        let tool = case["tool"].as_str().unwrap();
        let arguments = resolve(&world.world, &case["arguments"]);
        let reply = Box::pin(call(app, world.user(case["as"].as_str().unwrap()), tool, arguments)).await;
        assert_eq!(reply["result"]["isError"], false, "{}: {reply}", case["name"]);
        if tool == "graphs-attach" {
            let text = reply["result"]["content"][0]["text"].as_str().unwrap();
            let id = serde_json::from_str::<Value>(text).unwrap()["id"].as_u64().unwrap();
            graphs.push((case["arguments"]["title"].as_str().unwrap().to_owned(), id));
        }
    }
    Ok(graphs)
}

/// The section's `$p46_uri`: `@milestone:<project>/<name>`, `@graph:<title>`, `@issue:<KEY-N>` and
/// `@project:<slug>` (`B:` first for B's) replaced by their ids.
pub async fn web_uri(world: &WebWorld, graphs: &[(String, u64)], uri: &str) -> laravel::Result<String> {
    let mut out = String::new();
    let mut rest = uri;
    while let Some(start) = rest.find('@') {
        out.push_str(&rest[..start]);
        let (kind, after) = rest[start + 1..].split_once(':').expect("a placeholder");
        // A milestone label holds one `/`; every placeholder ends at `?`, `&` or the next `/`.
        let mut slashes = usize::from(kind == "milestone");
        let end = after
            .find(|c: char| {
                if c == '/' {
                    if slashes == 0 {
                        return true;
                    }
                    slashes -= 1;
                    return false;
                }
                c == '?' || c == '&'
            })
            .unwrap_or(after.len());
        let label = &after[..end];
        let (workspace, name) = match label.strip_prefix("B:") {
            Some(name) => (world.world.data.b.workspace.id, name),
            None => (world.world.data.a.workspace.id, label),
        };
        let id = match kind {
            "milestone" => {
                world
                    .world
                    .milestones
                    .iter()
                    .find(|(known, _)| known == label)
                    .unwrap_or_else(|| panic!("no milestone {label}"))
                    .1
            }
            "graph" => {
                graphs
                    .iter()
                    .find(|(known, _)| known == label)
                    .unwrap_or_else(|| panic!("no graph {label}"))
                    .1
            }
            "project" => Project::query()
                .filter(Project::workspace_id.eq(workspace) & Project::slug.eq(name))
                .value(Project::id)
                .await?
                .unwrap_or_else(|| panic!("no project {label}")),
            "issue" => {
                let (key, number) = name.split_once('-').unwrap();
                let team = Team::query()
                    .filter(Team::workspace_id.eq(workspace) & Team::key.eq(key))
                    .value(Team::id)
                    .await?
                    .unwrap();
                Issue::query()
                    .filter(Issue::team_id.eq(team) & Issue::number.eq(number.parse::<u64>().unwrap()))
                    .value(Issue::id)
                    .await?
                    .unwrap_or_else(|| panic!("no issue {label}"))
            }
            other => panic!("no placeholder {other}"),
        };
        out.push_str(&id.to_string());
        rest = &after[end..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The section's `$p46_swapText`.
pub fn web_swap_text(world: &WebWorld, graphs: &[(String, u64)], text: &str) -> String {
    let mut text = text.to_owned();
    for (label, id) in &world.world.milestones {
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
            (format!("milestone={id}"), format!("milestone=<milestone:{label}>")),
            (
                format!("milestone=%2B{id}"),
                format!("milestone=%2B<milestone:{label}>"),
            ),
        ] {
            text = text.replace(&from, &to);
        }
    }
    for (title, id) in graphs {
        text = text.replace(
            &format!("Graph {id} not found"),
            &format!("Graph <graph:{title}> not found"),
        );
    }
    text
}

/// The section's `$p46_keyed`: a drawn graph or map with node ids replaced by keys (`<node:KEY>` for
/// a node's `id` and `parent_id`, the key for a link's ends), nodes sorted by key, links by source,
/// target, relation (byte order, as `strcmp`). Anything else unchanged.
pub async fn keyed(mut payload: Value) -> laravel::Result<Value> {
    if !(payload.get("nodes").is_some_and(Value::is_array) && payload.get("links").is_some_and(Value::is_array)) {
        return Ok(payload);
    }
    async fn key_of(id: u64) -> laravel::Result<String> {
        Ok(GraphNode::query()
            .filter(GraphNode::id.eq(id))
            .value(GraphNode::key)
            .await?
            .unwrap_or_default())
    }
    for node in payload["nodes"].as_array_mut().unwrap() {
        node["id"] = json!(format!("<node:{}>", node["key"].as_str().unwrap()));
        if let Some(parent) = node["parent_id"].as_u64() {
            node["parent_id"] = json!(format!("<node:{}>", key_of(parent).await?));
        }
    }
    for link in payload["links"].as_array_mut().unwrap() {
        link["source"] = json!(key_of(link["source"].as_u64().unwrap()).await?);
        link["target"] = json!(key_of(link["target"].as_u64().unwrap()).await?);
    }
    let text = |value: &Value, field: &str| value[field].as_str().unwrap_or_default().to_owned();
    payload["nodes"]
        .as_array_mut()
        .unwrap()
        .sort_by_key(|node| text(node, "key"));
    payload["links"]
        .as_array_mut()
        .unwrap()
        .sort_by_key(|link| (text(link, "source"), text(link, "target"), text(link, "relation")));
    Ok(payload)
}
