//! PHP's `InitiativeListController::index`: the workspace's initiatives with the projects they group.
//!
//! The projects of an initiative are the live ones of the workspace; their issues are counted with
//! the archived ones and without the trashed (D49), tallied in memory (D48), so the number of queries
//! does not depend on how many initiatives or projects there are. An owner who is not a member of the
//! workspace is not shown (D46).

use std::collections::{HashMap, HashSet};

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::initiatives::models::{Initiative, InitiativeProject};
use crate::modules::projects::counts::{Archived, issue_counts};
use crate::modules::projects::list::workspace_members;
use crate::modules::projects::lookup::user_json;
use crate::modules::projects::models::Project;
use crate::modules::workspaces::members::member_users;

/// `InitiativeState::cases()`, in PHP's declaration order.
pub const STATES: [&str; 4] = ["planned", "active", "completed", "canceled"];
/// PHP's `CASE state WHEN 'active' THEN 0 ...`: the order of the list; any other state is last.
const STATE_ORDER: [&str; 4] = ["active", "planned", "completed", "canceled"];
const DESCRIPTION_CHARS: usize = 200;

#[laravel::query]
pub struct IndexQuery {
    pub state: Option<String>,
    pub owner: Option<String>,
}

pub async fn index(ws: CurrentWorkspace, Query(query): Query<IndexQuery>) -> laravel::Result<Page> {
    let state = query
        .state
        .map(|state| state.to_ascii_lowercase())
        .filter(|state| STATES.contains(&state.as_str()));
    let owner = query.owner.as_deref().and_then(digits_to_int);

    let mut initiatives = ws.query::<Initiative>();
    if let Some(state) = &state {
        initiatives = initiatives.filter(Initiative::state.eq(state));
    }
    if let Some(owner) = owner {
        initiatives = initiatives.filter(Initiative::owner_user_id.eq(owner.unsigned_abs()));
    }
    // The database orders by `sort_order` and name (its own collation); the state comes first, in
    // memory and stable, because PHP's `CASE` has an `ELSE`.
    let mut initiatives = initiatives
        .order_by(Initiative::sort_order)
        .order_by(Initiative::name)
        .order_by(Initiative::id)
        .get()
        .await?;
    initiatives.sort_by_key(|initiative| {
        STATE_ORDER
            .iter()
            .position(|state| *state == initiative.state)
            .unwrap_or(STATE_ORDER.len())
    });

    let ids: Vec<u64> = initiatives.iter().map(|initiative| initiative.id).collect();
    let links = if ids.is_empty() {
        Vec::new()
    } else {
        ws.query::<InitiativeProject>()
            .filter(InitiativeProject::initiative_id.is_in(ids))
            .order_by(InitiativeProject::project_id)
            .order_by(InitiativeProject::id)
            .get()
            .await?
    };
    let linked: Vec<u64> = links
        .iter()
        .map(|link| link.project_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    // The live projects of the workspace: a link to a trashed project, or to one of another
    // workspace, counts for nothing.
    let live: Vec<u64> = if linked.is_empty() {
        Vec::new()
    } else {
        ws.query::<Project>()
            .filter(Project::id.is_in(linked))
            .pluck(Project::id)
            .await?
    };
    let live_set: HashSet<u64> = live.iter().copied().collect();
    let counts = issue_counts(&ws, &live, Archived::Included).await?;
    let mut projects_of: HashMap<u64, Vec<u64>> = HashMap::new();
    for link in &links {
        if live_set.contains(&link.project_id) {
            projects_of.entry(link.initiative_id).or_default().push(link.project_id);
        }
    }

    let owners = member_users(
        &ws,
        initiatives.iter().filter_map(|initiative| initiative.owner_user_id),
    )
    .await?;

    let rows: Vec<Value> = initiatives
        .iter()
        .map(|initiative| {
            let projects = projects_of.get(&initiative.id).map_or(&[][..], Vec::as_slice);
            let tallies: Vec<(u64, u64)> = projects
                .iter()
                .map(|project| counts.get(project).copied().unwrap_or((0, 0)))
                .collect();
            let total_issues: u64 = tallies.iter().map(|(total, _)| total).sum();
            let completed_issues: u64 = tallies.iter().map(|(_, completed)| completed).sum();
            let completion = weighted_completion(&tallies);
            json!({
                "id": initiative.id,
                "name": initiative.name,
                "slug": initiative.slug,
                "description": initiative.description.as_deref().filter(|text| !text.is_empty() && *text != "0").map(|text| text.chars().take(DESCRIPTION_CHARS).collect::<String>()),
                "state": initiative.state,
                "color": initiative.color,
                "icon": initiative.icon,
                "start_date": initiative.start_date.map(|day| day.to_string()),
                "target_date": initiative.target_date.map(|day| day.to_string()),
                "completed_at": initiative.completed_at.as_ref().map(iso8601),
                "owner": initiative.owner_user_id.and_then(|id| owners.get(&id)).map(user_json),
                "parent_initiative_id": initiative.parent_initiative_id,
                "projects_count": projects.len(),
                "total_issues": total_issues,
                "completed_issues": completed_issues,
                "completion_percent": completion,
            })
        })
        .collect();

    Ok(inertia::render(
        "initiatives/Index",
        props! {
            initiatives => rows,
            states => states_json(),
            members => workspace_members(&ws).await?,
            filters => json!({ "state": state, "owner": owner }),
        },
    ))
}

/// `completion_percent`: the projects' percentages weighted by their issue count (`max(total, 1)`),
/// rounded as PHP's `(int) round(..)` does; each `(total, completed)` is one project. The sum runs in
/// the projects' order on doubles, as PHP's does.
fn weighted_completion(projects: &[(u64, u64)]) -> u64 {
    let (mut sum, mut weight) = (0.0_f64, 0.0_f64);
    for &(total, completed) in projects {
        #[allow(clippy::cast_precision_loss)]
        let (percent, project_weight) = (
            if total > 0 {
                (completed as f64 / total as f64) * 100.0
            } else {
                0.0
            },
            total.max(1) as f64,
        );
        sum += percent * project_weight;
        weight += project_weight;
    }
    if weight > 0.0 {
        // PHP 8.4 rounds half away from zero on the exact double, with no pre-rounding.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rounded = (sum / weight).round() as u64;
        rounded
    } else {
        0
    }
}

/// `{value: Ucfirst}` in the enum's order.
fn states_json() -> Value {
    Value::Object(
        STATES
            .iter()
            .map(|state| {
                let mut label = state.to_string();
                label[..1].make_ascii_uppercase();
                ((*state).to_owned(), Value::String(label))
            })
            .collect(),
    )
}

/// `ctype_digit($value) && $value !== ''` then `(int) $value`, which saturates.
fn digits_to_int(value: &str) -> Option<i64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.parse().unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::weighted_completion;

    /// `([(total, completed)], (int) round(..))`, run through PHP 8.4.16 with the controller's own
    /// arithmetic. The `(c/t)*100` of 57/200, 23/40, 29/200 and 113/200 is a hair under the half, which
    /// PHP 8.4 (no pre-rounding) rounds down.
    #[test]
    fn rounds_like_php() {
        for (projects, expected) in [
            (vec![], 0),
            (vec![(0, 0)], 0),
            (vec![(3, 2), (3, 1), (0, 0)], 43),
            (vec![(8, 1)], 13),
            (vec![(200, 57)], 28),
            (vec![(40, 23)], 57),
            (vec![(200, 29)], 14),
            (vec![(200, 113)], 56),
            (vec![(7, 3), (11, 5), (13, 6)], 45),
            (vec![(3, 1), (3, 1), (3, 1)], 33),
            (vec![(1, 1), (0, 0)], 50),
            (vec![(6, 1), (6, 5)], 50),
            (vec![(9, 4), (2, 1), (17, 8)], 46),
        ] {
            assert_eq!(weighted_completion(&projects), expected, "{projects:?}");
        }
    }
}
