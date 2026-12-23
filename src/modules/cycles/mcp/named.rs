//! The sprint a call names: a team key, optional when the workspace has one team, and a number or
//! "current", which is also what a call without a number means.

use serde_json::{Value, json};

use super::{cycle_url, start_of_day, team_by_key};
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::names::listed;
use crate::mcp::validation::{Validated, php_string, php_trim};
use crate::models::php_date::iso8601;
use crate::modules::cycles::list::date_string;
use crate::modules::cycles::lookup::cycle_by_number;
use crate::modules::cycles::models::Cycle;
use crate::modules::teams::models::Team;

/// The sprints an answer lists when it does not know the one named.
const CANDIDATES: u64 = 10;

pub async fn named_team(ws: &CurrentWorkspace, args: &Validated<'_>) -> Result<Team, ToolError> {
    let key = args.get("team_key").map(php_string).unwrap_or_default();
    let key = php_trim(&key);
    if !key.is_empty() {
        return team_by_key(ws, key).await;
    }
    let mut teams = ws.query::<Team>().order_by(Team::key).get().await?;
    if teams.len() == 1 {
        return Ok(teams.remove(0));
    }
    Err(ToolError::message(laravel::lang::get!(
        "Pass team_key. Teams of this workspace: :teams.",
        teams = listed(teams.into_iter().map(|team| team.key))
    )))
}

pub async fn named_cycle(ws: &CurrentWorkspace, args: &Validated<'_>) -> Result<(Team, Cycle), ToolError> {
    let team = named_team(ws, args).await?;
    let text = args.get("cycle").map(php_string).unwrap_or_default();
    let text = php_trim(&text);
    if matches!(text.to_lowercase().as_str(), "" | "current" | "actual") {
        let cycle = current_cycle(ws, &team).await?;
        return Ok((team, cycle));
    }

    let Some(number) = text.parse::<u32>().ok().filter(|number| *number > 0) else {
        return Err(ToolError::message(laravel::lang::get!(
            "“:text” is not a sprint number. Pass the number (e.g. 3) or \"current\".",
            text = text
        )));
    };
    match cycle_by_number(ws, &team, number).await? {
        Some(cycle) => Ok((team, cycle)),
        None => Err(ToolError::message(laravel::lang::get!(
            ":team has no sprint :number. Its sprints: :sprints.",
            team = team.key,
            number = number,
            sprints = sprints_of(ws, &team).await?
        ))),
    }
}

/// The open sprint that holds today.
pub async fn current_cycle(ws: &CurrentWorkspace, team: &Team) -> Result<Cycle, ToolError> {
    let now = laravel::now().timestamp();
    let cycle = ws
        .query::<Cycle>()
        .filter(
            Cycle::team_id.eq(team.id)
                & Cycle::completed_at.is_null()
                & Cycle::starts_at.le(now)
                & Cycle::ends_at.ge(start_of_day(now)),
        )
        .order_by(Cycle::starts_at.desc())
        .first()
        .await?;
    match cycle {
        Some(cycle) => Ok(cycle),
        None => Err(ToolError::message(laravel::lang::get!(
            ":team has no sprint under way. Its sprints: :sprints.",
            team = team.key,
            sprints = sprints_of(ws, team).await?
        ))),
    }
}

async fn sprints_of(ws: &CurrentWorkspace, team: &Team) -> Result<String, ToolError> {
    let cycles = ws
        .query::<Cycle>()
        .filter(Cycle::team_id.eq(team.id))
        .order_by(Cycle::number.desc())
        .limit(CANDIDATES)
        .get()
        .await?;
    Ok(listed(cycles.into_iter().map(|cycle| {
        if cycle.completed_at.is_some() {
            laravel::lang::get!(":number (:name, closed)", number = cycle.number, name = cycle.name)
        } else {
            format!("{} ({})", cycle.number, cycle.name)
        }
    })))
}

pub fn cycle_json(team: &Team, cycle: &Cycle) -> Value {
    json!({
        "team_key": team.key,
        "number": cycle.number,
        "name": cycle.name,
        "description": cycle.description,
        "starts_at": date_string(&cycle.starts_at),
        "ends_at": date_string(&cycle.ends_at),
        "completed_at": cycle.completed_at.as_ref().map(iso8601),
        "url": cycle_url(cycle.number, &team.key),
    })
}
