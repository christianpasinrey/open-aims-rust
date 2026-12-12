//! How the cycle routes find their team and cycle: the team from `?team=KEY`, the cycle by its
//! number inside that team (PHP's numbers are unique per team, not globally). Both go through the
//! door, so a key or a number of another workspace answers exactly like one that does not exist.

use laravel::errors::Status;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::cycles::models::Cycle;
use crate::modules::teams::models::Team;

/// The three `404` texts of PHP's cycle controllers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Status)]
#[status(404)]
pub enum CycleLookupError {
    #[error("Team is required.")]
    TeamRequired,
    #[error("Team not found.")]
    TeamNotFound,
    #[error("Cycle not found.")]
    CycleNotFound,
}

/// The team `?team=KEY` names in the door's workspace: a missing or blank key is `TeamRequired`,
/// a key nobody (here) owns is `TeamNotFound`. PHP upper-cases the key (`strtoupper`, ASCII only).
pub async fn team_from_query(
    ws: &CurrentWorkspace,
    key: Option<&str>,
) -> laravel::Result<Result<Team, CycleLookupError>> {
    let Some(key) = key.filter(|key| !key.is_empty()) else {
        return Ok(Err(CycleLookupError::TeamRequired));
    };
    let team = ws
        .query::<Team>()
        .filter(Team::key.eq(key.to_ascii_uppercase()))
        .first()
        .await?;
    Ok(team.ok_or(CycleLookupError::TeamNotFound))
}

/// The team's cycle with that number.
pub async fn cycle_by_number(ws: &CurrentWorkspace, team: &Team, number: u32) -> laravel::Result<Option<Cycle>> {
    ws.query::<Cycle>()
        .filter(Cycle::team_id.eq(team.id) & Cycle::number.eq(number))
        .first()
        .await
}

/// The `{number}` of the URL: digits only (PHP's route constraint `\d+`; anything else is the
/// router's plain `404`), and a number no `u32` holds names no cycle (decision D37; PHP: a
/// `TypeError` once it overflows an `i64`), which is `None`.
pub fn route_number(raw: &str) -> Result<Option<u32>, laravel::Error> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(laravel::abort(404));
    }
    Ok(raw.parse().ok())
}

/// The cycle of `?team=KEY` and `{number}`, or the `404` PHP gives, team first.
pub async fn resolve(
    ws: &CurrentWorkspace,
    key: Option<&str>,
    number: Option<u32>,
) -> laravel::Result<Result<(Team, Cycle), CycleLookupError>> {
    let team = match team_from_query(ws, key).await? {
        Ok(team) => team,
        Err(error) => return Ok(Err(error)),
    };
    let cycle = match number {
        Some(number) => cycle_by_number(ws, &team, number).await?,
        None => None,
    };
    Ok(cycle.map(|cycle| (team, cycle)).ok_or(CycleLookupError::CycleNotFound))
}
