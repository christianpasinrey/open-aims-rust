//! The view a call names, and the filters of one given with names: stored in the shape the page
//! stores (`views::filters`), with the ids of what they name.

use serde_json::{Map, Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::names::{Found, find, listed};
use crate::mcp::validation::{php_string, php_trim};
use crate::modules::projects::mcp::named::named_project;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{Label, Team};
use crate::modules::views::lookup::visible_to;
use crate::modules::views::models::IssueView;
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::members::member_users;

const STATES: [&str; 6] = ["triage", "backlog", "unstarted", "started", "completed", "canceled"];
const PRIORITIES: [&str; 5] = ["none", "urgent", "high", "medium", "low"];
const MAX_LABELS: usize = 100;

/// The caller's own view, by name or id. Another's is named in the refusal, never changed.
pub async fn own_named_view(ws: &CurrentWorkspace, reference: &str) -> Result<IssueView, ToolError> {
    let reference = php_trim(reference);
    let visible = ws
        .query::<IssueView>()
        .filter(visible_to(ws.user_id()))
        .order_by(IssueView::name)
        .order_by(IssueView::id)
        .get()
        .await?;
    let describe = |view: &IssueView| format!("«{}» (id {}, {})", view.name, view.id, view.scope);
    let (own, others): (Vec<&IssueView>, Vec<&IssueView>) =
        visible.iter().partition(|view| view.owner_user_id == ws.user_id());
    let matching = |views: &[&IssueView]| {
        views
            .iter()
            .copied()
            .filter(|view| view.name.to_lowercase() == reference.to_lowercase() || view.id.to_string() == reference)
            .cloned()
            .collect::<Vec<_>>()
    };

    let mut mine = matching(&own);
    if mine.len() == 1 {
        return Ok(mine.remove(0));
    }
    if mine.len() > 1 {
        return Err(ToolError::message(laravel::lang::get!(
            "You have several views “:text”: :views. Repeat with view = its id. Nothing has changed.",
            text = reference,
            views = listed(mine.iter().map(describe))
        )));
    }
    let theirs = matching(&others);
    if !theirs.is_empty() {
        return Err(ToolError::message(laravel::lang::get!(
            "Only its author can change or delete :views. Nothing has changed.",
            views = listed(theirs.iter().map(describe))
        )));
    }
    Err(ToolError::message(laravel::lang::get!(
        "You have no view “:text”. Your views: :views.",
        text = reference,
        views = listed(own.into_iter().map(describe))
    )))
}

/// The team `key` names, or a refusal that lists the workspace's.
pub async fn view_team(ws: &CurrentWorkspace, key: &str) -> Result<Team, ToolError> {
    let mut teams = ws.query::<Team>().order_by(Team::key).get().await?;
    match teams
        .iter()
        .position(|team| team.key.eq_ignore_ascii_case(php_trim(key)))
    {
        Some(at) => Ok(teams.swap_remove(at)),
        None => Err(ToolError::message(laravel::lang::get!(
            "There is no team “:text” in this workspace. Teams: :teams.",
            text = key,
            teams = listed(teams.iter().map(|team| format!("{} ({})", team.key, team.name)))
        ))),
    }
}

/// `filters` as it is stored. An unknown field or value is refused: the page would drop it in silence.
pub async fn stored_filters(
    ws: &CurrentWorkspace,
    team_of_the_view: Option<&Team>,
    filters: &Value,
) -> Result<Value, ToolError> {
    let empty = Map::new();
    let filters = filters.as_object().unwrap_or(&empty);
    let known = ["team", "assignee", "state", "priority", "project", "labels"];
    if let Some(unknown) = filters.keys().find(|field| !known.contains(&field.as_str())) {
        return Err(invalid_filter(unknown, &known.join(", ")));
    }
    let given = |field: &str| {
        filters
            .get(field)
            .filter(|value| !value.is_null())
            .map(|value| php_trim(&php_string(value)).to_owned())
            .filter(|text| !text.is_empty())
    };
    let mut stored = Map::new();

    let mut team = team_of_the_view.cloned();
    if let (None, Some(key)) = (&team, given("team")) {
        let named = view_team(ws, &key).await?;
        stored.insert("team".to_owned(), json!(named.key));
        team = Some(named);
    }
    if let Some(who) = given("assignee").map(|who| who.to_lowercase()) {
        let stored_as = if matches!(who.as_str(), "me" | "unassigned") {
            who
        } else {
            match workspace_member(ws, Some(&who), ws.user_id()).await? {
                Ok(Some(id)) => id.to_string(),
                _ => {
                    return Err(ToolError::message(laravel::lang::get!(
                        "“:person” is not a member of this workspace. Nothing has changed.",
                        person = who
                    )));
                }
            }
        };
        stored.insert("assignee".to_owned(), json!(stored_as));
    }
    if let Some(state) = given("state").map(|state| state.to_lowercase()) {
        if !STATES.contains(&state.as_str()) {
            return Err(invalid_filter("state", &STATES.join(", ")));
        }
        stored.insert("state".to_owned(), json!(state));
    }
    if let Some(priority) = given("priority").map(|priority| priority.to_lowercase()) {
        let level = PRIORITIES
            .iter()
            .position(|name| *name == priority)
            .or_else(|| priority.parse::<usize>().ok().filter(|level| *level < PRIORITIES.len()))
            .ok_or_else(|| invalid_filter("priority", "0-4, none, urgent, high, medium, low"))?;
        stored.insert("priority".to_owned(), json!(level));
    }
    if let Some(project) = given("project") {
        let named = named_project(ws, &project).await?;
        stored.insert("project".to_owned(), json!(named.project.id));
    }
    let ids = label_ids(ws, team.as_ref(), filters.get("labels")).await?;
    if !ids.is_empty() {
        stored.insert("labels".to_owned(), json!(ids));
    }
    Ok(Value::Object(stored))
}

fn invalid_filter(field: &str, options: &str) -> ToolError {
    ToolError::message(laravel::lang::get!(
        "The filter `:field` is not valid. Options: :options. Nothing has been saved.",
        field = field,
        options = options
    ))
}

async fn label_ids(ws: &CurrentWorkspace, team: Option<&Team>, names: Option<&Value>) -> Result<Vec<u64>, ToolError> {
    let names: Vec<String> = match names {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(names)) => names.iter().map(php_string).collect(),
        Some(name) => vec![php_string(name)],
    };
    if names.len() > MAX_LABELS {
        return Err(invalid_filter("labels", &format!("0-{MAX_LABELS}")));
    }
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut labels = ws
        .query::<Label>()
        .order_by(Label::name)
        .order_by(Label::id)
        .get()
        .await?;
    if let Some(team) = team {
        labels.retain(|label| label.team_id == team.id);
    }
    let teams = ws.query::<Team>().get().await?;
    let describe = |label: &Label| {
        let key = teams
            .iter()
            .find(|team| team.id == label.team_id)
            .map_or("", |team| team.key.as_str());
        format!("{} ({key})", label.name)
    };
    let mut ids = Vec::new();
    for name in &names {
        match find(&labels, name, |label| &label.name, |_| "") {
            Found::One(label) => {
                if !ids.contains(&label.id) {
                    ids.push(label.id);
                }
            }
            Found::Several(several) => {
                return Err(ToolError::message(laravel::lang::get!(
                    "Several labels match “:text”: :candidates. Repeat with team_key.",
                    text = name,
                    candidates = listed(several.into_iter().map(describe))
                )));
            }
            Found::ByWords(_) | Found::Nothing => {
                return Err(ToolError::message(laravel::lang::get!(
                    "There is no label “:text”. Labels: :labels.",
                    text = name,
                    labels = listed(labels.iter().map(describe))
                )));
            }
        }
    }
    Ok(ids)
}

/// The view with its filters by name, as the tool takes them.
pub async fn view_json(ws: &CurrentWorkspace, view: &IssueView) -> laravel::Result<Value> {
    let mut filters = view.filters.as_object().cloned().unwrap_or_default();
    if let Some(id) = filters
        .get("assignee")
        .and_then(|who| php_string(who).parse::<u64>().ok())
    {
        let people = member_users(ws, [id]).await?;
        filters.insert(
            "assignee".to_owned(),
            json!(people.get(&id).map(|person| &person.email)),
        );
    }
    if let Some(id) = filters.get("project").and_then(|id| php_string(id).parse::<u64>().ok()) {
        let project = ws.query::<Project>().filter(Project::id.eq(id)).first().await?;
        filters.insert("project".to_owned(), json!(project.map(|project| project.name)));
    }
    if let Some(Value::Array(ids)) = filters.get("labels") {
        let ids: Vec<u64> = ids.iter().filter_map(|id| php_string(id).parse().ok()).collect();
        let names = ws
            .query::<Label>()
            .filter(Label::id.is_in(ids))
            .order_by(Label::name)
            .pluck(Label::name)
            .await?;
        filters.insert("labels".to_owned(), json!(names));
    }
    let team = match view.team_id {
        Some(id) => ws.query::<Team>().filter(Team::id.eq(id)).first().await?,
        None => None,
    };
    Ok(json!({
        "id": view.id,
        "name": view.name,
        "description": view.description,
        "scope": view.scope,
        "team_key": team.map(|team| team.key),
        "filters": filters,
        "grouping": view.grouping,
        "sorting": view.sorting,
        "url": format!("/views/{}", view.id),
    }))
}
