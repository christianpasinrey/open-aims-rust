//! PHP's `App\Modules\Graphs\Http\Controllers`: the `/map` page and the four JSON routes the graph
//! viewer reads (`MapPageController`, `GraphMapController`, `OwnerGraphsController`,
//! `GraphShowController`, `GraphImpactController`). Lean over the 4.3–4.5 core; every read goes
//! through the door, and a graph, owner, project or milestone of another workspace answers as a
//! missing one. No role check (D75): every member reads.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value, json};

use super::impact::{self, analyse};
use super::models::{Graph, OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT};
use super::natural::{insertion_sort_by, strnatcmp};
use super::owner::describe_owners;
use super::read::{MAX_OWNER_GRAPHS, graph_by_id};
use super::scope::graph_scope;
use super::view::{for_graph, for_map, summary_of};
use super::vocabulary::CONTEXTS;
use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::mcp::validation::{Rules, field_errors, php_int};
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::teams::models::Team;

/// The `/map` page lists at most this many projects in its picker (by name, then id), plus the
/// selected one when the cap left it out. PHP lists every project; a recorded deviation (D69's rule:
/// no list sized by stored data without a cap).
pub const MAX_MAP_PROJECTS: u64 = 500;

/// The map's filters, PHP's rules (`Rule::in(GraphVocabulary::CONTEXTS)` written out; a unit test
/// ties the list to [`CONTEXTS`]).
const MAP_RULES: Rules = &[
    ("project", "nullable|string|max:200"),
    ("milestone", "nullable|integer|min:1"),
    (
        "context",
        "nullable|in:backend,frontend,tests,database,infra,config,docs,other",
    ),
];

/// `GraphImpact::MAX_DEPTH` is 3.
const IMPACT_RULES: Rules = &[("depth", "nullable|integer|min:1|max:3")];

/// PHP's `NotFoundHttpException('No active workspace.')`: the extractor's "no workspace" (a `403`)
/// becomes the controllers' `404`; any other failure propagates. A request that does not expect
/// JSON never gets here without a workspace: the onboarding gate redirects it first, as PHP's
/// `RequireWorkspace`.
fn workspace(door: Result<CurrentWorkspace, laravel::Error>) -> laravel::Result<CurrentWorkspace> {
    match door {
        Ok(door) => Ok(door),
        Err(error) if error.status() == 403 => {
            Err(laravel::abort_with(404, laravel::lang::get!("No active workspace.")))
        }
        Err(error) => Err(error),
    }
}

/// `$request->validate($rules)` over the query string: the fields `rules` name, read as PHP's
/// `parse_str` (the last value wins; `name[]`/`name[key]` make an array), trimmed and with an empty
/// string as `null` (`TrimStrings`, `ConvertEmptyStringsToNull`). A failure is Laravel's: a redirect
/// back with the errors for a page, a `422` for JSON.
fn validated_query(request: &Request, rules: Rules) -> laravel::Result<Map<String, Value>> {
    let mut input = Map::new();
    for (name, text) in url::form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes()) {
        let Some((field, _)) = rules
            .iter()
            .find(|(field, _)| name == *field || name.strip_prefix(*field).is_some_and(is_bracketed))
        else {
            continue;
        };
        let value = input_string(&text);
        if name == *field {
            input.insert((*field).to_owned(), value);
            continue;
        }
        let key = name[field.len() + 1..].split(']').next().unwrap_or_default();
        let entry = input.entry((*field).to_owned()).or_insert(Value::Null);
        match (key.is_empty(), &mut *entry) {
            (true, Value::Array(items)) => items.push(value),
            (false, Value::Object(items)) => {
                items.insert(key.to_owned(), value);
            }
            (false, Value::Array(items)) => {
                // PHP turns the list into a map keyed by position; only the count matters here.
                let mut map: Map<String, Value> = (0..).map(|i: usize| i.to_string()).zip(items.drain(..)).collect();
                map.insert(key.to_owned(), value);
                *entry = Value::Object(map);
            }
            (true, Value::Object(items)) => {
                let next = items.len().to_string();
                items.insert(next, value);
            }
            (true, slot) => *slot = Value::Array(vec![value]),
            (false, slot) => *slot = Value::Object(Map::from_iter([(key.to_owned(), value)])),
        }
    }
    let errors = field_errors(&Value::Object(input.clone()), rules);
    if errors.is_empty() {
        return Ok(input);
    }
    let mut invalid = InvalidInput::new();
    for (field, messages) in errors {
        for message in messages {
            invalid.add(field, message);
        }
    }
    Err(invalid.into())
}

/// Whether what follows a field's name makes it an array for PHP's `parse_str`: a `[` with a `]`
/// after it. An unclosed `[` becomes `_` there (`milestone[` is the variable `milestone_`), which no
/// rule reads.
fn is_bracketed(rest: &str) -> bool {
    rest.starts_with('[') && rest.contains(']')
}

/// A query value after `TrimStrings` and `ConvertEmptyStringsToNull`.
fn input_string(text: &str) -> Value {
    let trimmed = text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '\u{feff}' | '\u{200b}' | '\u{200e}'));
    if trimmed.is_empty() {
        Value::Null
    } else {
        Value::String(trimmed.to_owned())
    }
}

/// The validated map filters: `project` (a string), `milestone` (PHP's `(int)` of the integer the
/// rule accepted, at least 1) and `context`.
struct MapFilters {
    project: Option<String>,
    milestone: Option<u64>,
    context: Option<String>,
}

fn map_filters(request: &Request) -> laravel::Result<MapFilters> {
    let input = validated_query(request, MAP_RULES)?;
    let text = |field: &str| input.get(field).and_then(Value::as_str).map(str::to_owned);
    Ok(MapFilters {
        project: text("project"),
        milestone: input
            .get("milestone")
            .filter(|value| !value.is_null())
            .and_then(|value| u64::try_from(php_int(value)).ok()),
        context: text("context"),
    })
}

/// `GET /map`: the `graphs/Map` page with its filters, the project picker and the contexts; the
/// graph itself is fetched from `/graphs/map`.
pub async fn map_page(ws: Result<CurrentWorkspace, laravel::Error>, request: Request) -> laravel::Result<Page> {
    let ws = workspace(ws)?;
    let filters = map_filters(&request)?;
    let mut projects = ws
        .query::<Project>()
        .order_by(Project::name)
        .order_by(Project::id)
        .limit(MAX_MAP_PROJECTS)
        .get()
        .await?;
    // A selected project past the cap is appended, so the picker can show it (review 4.6 m5). Only
    // a full list can have left it out; compared by id, as the slug's collation decides the match.
    if let Some(slug) = filters.project.as_deref()
        && projects.len() as u64 == MAX_MAP_PROJECTS
        && let Some(selected) = ws.query::<Project>().filter(Project::slug.eq(slug)).first().await?
        && !projects.iter().any(|project| project.id == selected.id)
    {
        projects.push(selected);
    }
    let projects: Vec<Value> = projects
        .into_iter()
        .map(|project| json!({ "slug": project.slug, "name": project.name, "color": project.color, "icon": project.icon }))
        .collect();
    Ok(inertia::render(
        "graphs/Map",
        props! {
            filters => json!({ "project": filters.project, "milestone": filters.milestone, "context": filters.context }),
            projects => projects,
            contexts => CONTEXTS,
        },
    ))
}

/// `GET /graphs/map`: every graph of the workspace merged, or what a project or a milestone
/// contributed (`graph_scope`; not found: `404` with its message), narrowed to one context.
pub async fn map(ws: Result<CurrentWorkspace, laravel::Error>, request: Request) -> laravel::Result<Json<Value>> {
    let ws = workspace(ws)?;
    let filters = map_filters(&request)?;
    let scope = graph_scope(&ws, filters.project.as_deref(), filters.milestone)
        .await?
        .map_err(|missing| laravel::abort_with(404, missing.to_string()))?;
    Ok(Json(for_map(&ws, scope, filters.context.as_deref()).await?))
}

/// The owner a Graphs section belongs to, read through the door.
enum Owner {
    Issue(Issue),
    Project(Project),
    Milestone(ProjectMilestone, Project),
}

impl Owner {
    fn morph(&self) -> (&'static str, u64) {
        match self {
            Self::Issue(issue) => (OWNER_ISSUE, issue.id),
            Self::Project(project) => (OWNER_PROJECT, project.id),
            Self::Milestone(milestone, _) => (OWNER_MILESTONE, milestone.id),
        }
    }
}

/// PHP's `OwnerGraphsController::owner`: an issue of the workspace (a trashed one is not found), a
/// live project, or a milestone the door shows (its project live).
async fn find_owner(ws: &CurrentWorkspace, kind: &str, id: u64) -> laravel::Result<Option<Owner>> {
    Ok(match kind {
        "issue" => ws
            .query::<Issue>()
            .filter(Issue::id.eq(id))
            .first()
            .await?
            .map(Owner::Issue),
        "project" => ws
            .query::<Project>()
            .filter(Project::id.eq(id))
            .first()
            .await?
            .map(Owner::Project),
        _ => {
            let Some(milestone) = ws
                .query::<ProjectMilestone>()
                .filter(ProjectMilestone::id.eq(id))
                .first()
                .await?
            else {
                return Ok(None);
            };
            ws.query::<Project>()
                .filter(Project::id.eq(milestone.project_id))
                .first()
                .await?
                .map(|project| Owner::Milestone(milestone, project))
        }
    })
}

/// PHP's `OwnerGraphsController::describe`.
async fn describe(ws: &CurrentWorkspace, owner: &Owner) -> laravel::Result<Value> {
    Ok(match owner {
        Owner::Issue(issue) => {
            let key = ws
                .query::<Team>()
                .filter(Team::id.eq(issue.team_id))
                .first()
                .await?
                .map_or_else(|| "?".to_owned(), |team| team.key);
            json!({
                "type": "issue",
                "id": issue.id,
                "name": format!("{key}-{} {}", issue.number, issue.title),
                "url": format!("/issues/{key}-{}", issue.number),
            })
        }
        Owner::Project(project) => json!({
            "type": "project",
            "id": project.id,
            "name": project.name,
            "url": format!("/projects/{}", project.slug),
        }),
        Owner::Milestone(milestone, project) => json!({
            "type": "milestone",
            "id": milestone.id,
            "name": milestone.name,
            "url": format!("/projects/{}/milestones/{}", project.slug, milestone.id),
        }),
    })
}

/// `GET /graphs/owners/{type}/{id}`: the graphs of an issue; of a project with those of its
/// milestones and issues; of a milestone with those of its issues (`graph_scope`, D65: a trashed
/// issue's graphs included, their owner `null`). Without nodes, in PHP's order (see [`sort_listing`]).
/// At most [`MAX_OWNER_GRAPHS`] graphs (D69), and then `truncated: true`: the owner's own graphs
/// first, then milestones' before issues', the oldest by id inside each group (a trashed issue's
/// graph, last in PHP's order, is cut with the issues' in SQL).
pub async fn owner_graphs(
    ws: Result<CurrentWorkspace, laravel::Error>,
    Params((kind, id)): Params<(String, String)>,
) -> laravel::Result<Json<Value>> {
    if !matches!(kind.as_str(), "issue" | "project" | "milestone") {
        return Err(laravel::abort(404));
    }
    let id = route_id_or_404(&id)?;
    let ws = workspace(ws)?;
    let not_found = || laravel::abort_with(404, laravel::lang::get!("Owner not found."));
    let owner = match id {
        Some(id) => find_owner(&ws, &kind, id).await?,
        None => None,
    };
    let Some(owner) = owner else {
        return Err(not_found());
    };
    let (owner_type, owner_id) = owner.morph();
    let scope = match &owner {
        Owner::Issue(_) => Graph::owner_type.eq(OWNER_ISSUE) & Graph::owner_id.eq(owner_id),
        Owner::Project(project) => graph_scope(&ws, Some(&project.slug), None)
            .await?
            .map_err(|_| not_found())?,
        Owner::Milestone(milestone, _) => graph_scope(&ws, None, Some(milestone.id))
            .await?
            .map_err(|_| not_found())?,
    };
    // The cut keeps a prefix of PHP's order as far as SQL can tell it (review 4.6 m1): the owner's
    // own graphs first, then the rest by owner type (a project's scope holds no other project, so
    // the rest are milestones then issues, which `owner_type` descending orders), each group by id.
    let own = Graph::owner_type.eq(owner_type) & Graph::owner_id.eq(owner_id);
    let mut graphs = ws
        .query::<Graph>()
        .filter(scope.clone() & own.clone())
        .order_by(Graph::id)
        .limit(MAX_OWNER_GRAPHS + 1)
        .get()
        .await?;
    let room = (MAX_OWNER_GRAPHS + 1).saturating_sub(graphs.len() as u64);
    if room > 0 && !matches!(owner, Owner::Issue(_)) {
        graphs.extend(
            ws.query::<Graph>()
                .filter(scope & !own)
                .order_by(Graph::owner_type.desc())
                .order_by(Graph::id)
                .limit(room)
                .get()
                .await?,
        );
    }
    let truncated = graphs.len() as u64 > MAX_OWNER_GRAPHS;
    graphs.truncate(MAX_OWNER_GRAPHS as usize);

    let mut owners: Vec<(String, u64)> = graphs
        .iter()
        .map(|graph| (graph.owner_type.clone(), graph.owner_id))
        .collect();
    owners.sort_unstable();
    owners.dedup();
    let described = describe_owners(&ws, &owners).await?;
    let mut listing: Vec<Value> = graphs
        .iter()
        .map(|graph| {
            let mut entry = summary_of(graph);
            entry["own"] = json!(graph.owner_type == owner_type && graph.owner_id == owner_id);
            entry["owner"] = described
                .get(&(graph.owner_type.clone(), graph.owner_id))
                .cloned()
                .unwrap_or(Value::Null);
            entry
        })
        .collect();
    sort_listing(&mut listing);

    let mut answer = json!({ "owner": describe(&ws, &owner).await?, "graphs": listing });
    if truncated {
        answer["truncated"] = json!(true);
    }
    Ok(Json(answer))
}

/// PHP's `sortBy` of the listing: own graphs first, then by owner type (project, milestone, issue,
/// anything else — a `null` owner — last), `strnatcmp` of the owner's identifier, `strcmp` of the
/// title. Stable: ties keep the id order the graphs were read in (D83). At most
/// [`MAX_OWNER_GRAPHS`] entries: the insertion sort's quadratic cost is bounded.
pub fn sort_listing(listing: &mut [Value]) {
    fn rank(entry: &Value) -> u8 {
        match entry["owner"]["type"].as_str() {
            Some("project") => 0,
            Some("milestone") => 1,
            Some("issue") => 2,
            _ => 9,
        }
    }
    fn identifier(entry: &Value) -> &str {
        entry["owner"]["identifier"].as_str().unwrap_or_default()
    }
    fn title(entry: &Value) -> &str {
        entry["title"].as_str().unwrap_or_default()
    }
    // Not `sort_by`: it may panic on a comparator that is not a total order (security scan,
    // Task 4.6); member data reaches `strnatcmp` here.
    insertion_sort_by(listing, |a, b| {
        let own = |entry: &Value| entry["own"].as_bool().unwrap_or(false);
        own(b)
            .cmp(&own(a))
            .then_with(|| rank(a).cmp(&rank(b)))
            .then_with(|| strnatcmp(identifier(a), identifier(b)))
            .then_with(|| title(a).as_bytes().cmp(title(b).as_bytes()))
    });
}

/// `GET /graphs/{graph}`: one graph with its nodes and links (`summary_of` + `for_graph`).
pub async fn show(
    ws: Result<CurrentWorkspace, laravel::Error>,
    Params(graph): Params<String>,
) -> laravel::Result<Json<Value>> {
    let id = route_id_or_404(&graph)?;
    let ws = workspace(ws)?;
    let graph = found(&ws, id).await?;
    let mut answer = summary_of(&graph);
    if let (Some(answer), Value::Object(drawn)) = (answer.as_object_mut(), for_graph(&ws, &graph).await?) {
        answer.extend(drawn);
    }
    Ok(Json(answer))
}

/// `GET /graphs/{graph}/impact?depth=`: the impact at `depth` (1–3, default 2).
pub async fn impact(
    ws: Result<CurrentWorkspace, laravel::Error>,
    Params(graph): Params<String>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let id = route_id_or_404(&graph)?;
    let ws = workspace(ws)?;
    let input = validated_query(&request, IMPACT_RULES)?;
    let depth = input.get("depth").filter(|value| !value.is_null()).map_or(2, php_int);
    let graph = found(&ws, id).await?;
    let depth = u8::try_from(depth.clamp(1, i64::from(impact::MAX_DEPTH))).unwrap_or(2);
    Ok(Json(analyse(&ws, &graph, depth).await?))
}

/// The graph of this workspace, or PHP's `404 Graph not found.` (another workspace's id, a missing
/// one and a number past `u64` alike).
async fn found(ws: &CurrentWorkspace, id: Option<u64>) -> laravel::Result<Graph> {
    let graph = match id {
        Some(id) => graph_by_id(ws, id).await?,
        None => None,
    };
    graph.ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Graph not found.")))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{CONTEXTS, IMPACT_RULES, MAP_RULES, sort_listing};
    use crate::mcp::validation::field_errors;

    #[test]
    fn the_context_rule_lists_the_vocabulary() {
        let rule = MAP_RULES.iter().find(|(field, _)| *field == "context").unwrap().1;
        assert_eq!(rule, format!("nullable|in:{}", CONTEXTS.join(",")));
        assert_eq!(field_errors(&json!({ "depth": "4" }), IMPACT_RULES).len(), 1);
    }

    #[test]
    fn the_listing_sorts_as_php() {
        let entry = |own: bool, kind: Option<&str>, identifier: &str, title: &str| -> Value {
            json!({
                "title": title,
                "own": own,
                "owner": kind.map(|kind| json!({ "type": kind, "identifier": identifier })),
            })
        };
        let mut listing = vec![
            entry(false, None, "", "Gone"),
            entry(false, Some("issue"), "ENG-10", "Ten"),
            entry(false, Some("issue"), "ENG-9", "b"),
            entry(false, Some("issue"), "ENG-9", "B"),
            entry(false, Some("milestone"), "12", "M"),
            entry(true, Some("project"), "web", "web plan"),
            entry(true, Some("project"), "web", "Web plan"),
            entry(false, Some("milestone"), "9", "N"),
        ];
        sort_listing(&mut listing);
        let titles: Vec<&str> = listing.iter().map(|entry| entry["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["Web plan", "web plan", "N", "M", "B", "b", "Ten", "Gone"]);
    }
}
