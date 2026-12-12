//! PHP's `CycleListController::index`: one team's cycles, newest first, with the counts of their
//! issues. Four queries whatever the number of cycles and issues (team, states, cycles, issues),
//! the issues grouped in memory. Archived issues count (decision D49); trashed ones and issues of
//! another workspace never do, because the issues come through the door.

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::cycles::burndown::{self, Entry};
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::{Team, WorkflowState};

/// PHP's "nominal capacity" per cycle (the UI shows `scope / 30`).
const NOMINAL_CAPACITY: f64 = 30.0;

#[laravel::query]
pub struct CycleListQuery {
    pub team: Option<String>,
    pub view: Option<String>,
    pub sort: Option<String>,
}

pub async fn index(ws: CurrentWorkspace, Query(query): Query<CycleListQuery>) -> laravel::Result<Page> {
    let key = query
        .team
        .filter(|key| !key.is_empty())
        .map(|key| key.to_ascii_uppercase());

    let teams = ws.query::<Team>();
    let team = match &key {
        Some(key) => teams.filter(Team::key.eq(key)).first().await?,
        None => teams.order_by(Team::name).first().await?,
    };
    let Some(team) = team else {
        return Ok(inertia::render(
            "cycles/Index",
            props! {
                cycles => Vec::<Value>::new(),
                team => Value::Null,
                filters => json!({ "team": key }),
            },
        ));
    };

    let now = laravel::now().timestamp();
    let state_kinds: HashMap<u64, String> = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id))
        .get()
        .await?
        .into_iter()
        .map(|state| (state.id, state.kind))
        .collect();
    let cycles = ws
        .query::<Cycle>()
        .filter(Cycle::team_id.eq(team.id))
        .order_by(Cycle::starts_at.desc())
        .order_by(Cycle::id)
        .get()
        .await?;

    let issues = if cycles.is_empty() {
        Vec::new()
    } else {
        ws.query::<Issue>()
            .filter(Issue::cycle_id.is_in(cycles.iter().map(|cycle| cycle.id).collect::<Vec<_>>()))
            .get()
            .await?
    };
    let mut by_cycle: HashMap<u64, Vec<&Issue>> = HashMap::new();
    for issue in &issues {
        if let Some(cycle_id) = issue.cycle_id {
            by_cycle.entry(cycle_id).or_default().push(issue);
        }
    }

    let kind_of = |issue: &Issue| state_kinds.get(&issue.workflow_state_id).map(String::as_str);
    let mut rows: Vec<CycleRow> = Vec::new();
    for cycle in &cycles {
        let bucket = by_cycle.get(&cycle.id).map(Vec::as_slice).unwrap_or_default();
        let scope = bucket.len();
        let completed = bucket
            .iter()
            .filter(|issue| kind_of(issue) == Some("completed") || issue.completed_at.is_some())
            .count();
        let started = bucket
            .iter()
            .filter(|issue| {
                kind_of(issue) == Some("started") && issue.completed_at.is_none() && issue.canceled_at.is_none()
            })
            .count();

        let current = cycle.starts_at <= now && cycle.ends_at >= now && cycle.completed_at.is_none();
        let finished = cycle.completed_at.is_some() || cycle.ends_at < now;
        let state = if current {
            "current"
        } else if finished {
            "completed"
        } else if cycle.starts_at > now {
            "upcoming"
        } else {
            "planned"
        };
        let burndown = current.then(|| {
            let entries: Vec<Entry<'_>> = bucket
                .iter()
                .map(|issue| Entry {
                    created_at: issue.created_at,
                    started_at: issue.started_at,
                    completed_at: issue.completed_at,
                    state_kind: kind_of(issue),
                })
                .collect();
            burndown::series(&entries, cycle.starts_at, cycle.ends_at, now)
        });

        rows.push(CycleRow {
            number: cycle.number,
            state,
            json: json!({
                "id": cycle.id,
                "number": cycle.number,
                "name": cycle.name,
                "description": cycle.description,
                "starts_at": date_string(&cycle.starts_at),
                "ends_at": date_string(&cycle.ends_at),
                "completed_at": cycle.completed_at.as_ref().map(iso8601),
                "state": state,
                "scope": scope,
                "started": started,
                "completed": completed,
                "of_capacity": (scope as f64 / NOMINAL_CAPACITY * 100.0).round() as i64,
                "burndown": burndown,
            }),
        });
    }

    if let Some(view) = query
        .view
        .as_deref()
        .filter(|view| ["current", "upcoming", "completed"].contains(view))
    {
        rows.retain(|row| row.state == view);
    }
    if query.sort.as_deref() == Some("number_desc") {
        rows.sort_by(|left, right| right.number.cmp(&left.number));
    }

    Ok(inertia::render(
        "cycles/Index",
        props! {
            team => json!({ "id": team.id, "name": team.name, "key": team.key, "color": team.color }),
            cycles => rows.into_iter().map(|row| row.json).collect::<Vec<_>>(),
            filters => json!({
                "team": team.key,
                "view": query.view.as_deref().unwrap_or("all"),
                "sort": query.sort,
            }),
        },
    ))
}

struct CycleRow {
    number: u32,
    state: &'static str,
    json: Value,
}

/// Carbon's `toDateString()` in UTC.
pub(crate) fn date_string(at: &Timestamp) -> String {
    at.strftime("%Y-%m-%d").to_string()
}
