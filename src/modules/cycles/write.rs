//! PHP's `CycleWriteController`: create a cycle and edit one, and the fork's: close one. Any member may write, a guest too (no
//! policy in PHP, decision D21); neither route records activity.
//!
//! Numbering. PHP reads `max(number) + 1` in a transaction with no lock, so two creates at once, or
//! an explicit number already in use, meet `cycles_team_id_number_unique` and answer `500` (decision
//! D33). Here [`create_cycle`] takes the team's row lock before it reads the highest number, so
//! creates of one team run one after the other, and a number already in use is [`NewCycleError::NumberTaken`]
//! (a `422` on `number`). The unique key stays as the backstop and its refusal is mapped to the same error.

use laravel::db;
use laravel::inertia;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::time::tz::TimeZone;
use laravel::validation::{InvalidInput, Sometimes};
use serde_json::json;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::cycles::lookup::{self, route_number, team_from_query};
use crate::modules::cycles::models::Cycle;
use crate::modules::cycles::planner::{self, CarryTo, CloseError, Closed, next_dates};
use crate::modules::teams::models::Team;

/// The dates a `timestamp` column holds: `1970-01-02` (the column refuses the epoch itself) to
/// `2038-01-19`. PHP's insert past them is a `500`; here they are not valid dates.
const FIRST_DAY: &str = "1970-01-02";
const LAST_DAY: &str = "2038-01-19";

#[laravel::query]
pub struct TeamQuery {
    pub team: Option<String>,
}

/// What a new cycle is made of; the default is the team's next sprint.
#[derive(Default)]
pub struct NewCycleInput {
    /// `None` is "Sprint N"; a blank string is kept as it is (the tool's PHP stores it). The page never passes
    /// one: the request middleware turns "" and whitespace into null before the handler reads it, so a new caller
    /// that skips that middleware must decide for itself.
    pub name: Option<String>,
    pub number: Option<u32>,
    /// First and last day; `None` follows the team's cadence ([`next_dates`]).
    pub dates: Option<(Timestamp, Timestamp)>,
    pub description: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewCycleError {
    /// The team already has a cycle with that number.
    NumberTaken,
    /// The team already holds the last number a cycle can have (PHP: a `500` from the insert).
    NoNumberLeft,
    /// The team's cadence reaches past the last day a cycle can have.
    NoDatesLeft,
}

#[derive(Fill)]
#[fills(Cycle)]
struct NewCycle {
    team_id: u64,
    name: String,
    number: u32,
    description: Option<String>,
    starts_at: Timestamp,
    ends_at: Timestamp,
}

/// Creates a cycle of `team`: its number is `max(number) + 1` unless one is given (`0` counts as
/// not given, as PHP's), its name `Sprint N` unless one is given (a blank one is kept: the page never
/// passes one, the request middleware turns "" into null, and the tool's PHP stores `""`). Joins the
/// caller's transaction
/// (or opens one); the team row is locked first, so the highest number is read behind every create
/// of the team that came before and no two creates can pick the same number.
///
/// Call it as the first statement of the transaction: the read of the highest number must see what
/// the previous holder of the lock committed, which a snapshot taken earlier would not.
pub async fn create_cycle(
    ws: &CurrentWorkspace,
    team: &Team,
    input: NewCycleInput,
) -> laravel::Result<Result<Cycle, NewCycleError>> {
    db::transaction(async |_| {
        let team = ws.lock(team).await?;
        let number = match input.number.filter(|number| *number != 0) {
            Some(number) => {
                let taken = ws
                    .query::<Cycle>()
                    .filter(Cycle::team_id.eq(team.id) & Cycle::number.eq(number))
                    .first()
                    .await?;
                if taken.is_some() {
                    return Ok(Err(NewCycleError::NumberTaken));
                }
                number
            }
            None => {
                let highest = ws
                    .query::<Cycle>()
                    .filter(Cycle::team_id.eq(team.id))
                    .order_by(Cycle::number.desc())
                    .value(Cycle::number)
                    .await?
                    .unwrap_or(0);
                match highest.checked_add(1) {
                    Some(number) => number,
                    None => return Ok(Err(NewCycleError::NoNumberLeft)),
                }
            }
        };
        let (starts_at, ends_at) = match input.dates {
            Some(dates) => dates,
            None => match cadence_dates(ws, &team).await? {
                Some((first, last)) => (midnight(first), midnight(last)),
                None => return Ok(Err(NewCycleError::NoDatesLeft)),
            },
        };
        let name = input.name.unwrap_or_else(|| format!("Sprint {number}"));
        let created = ws
            .create(NewCycle {
                team_id: team.id,
                name,
                number,
                description: input.description,
                starts_at,
                ends_at,
            })
            .await;
        match created {
            Ok(cycle) => Ok(Ok(cycle)),
            Err(error) if db::is_unique_violation(&error) => Ok(Err(NewCycleError::NumberTaken)),
            Err(error) => Err(error),
        }
    })
    .await
}

/// The days of the team's next sprint, after the one that ends last.
async fn cadence_dates(ws: &CurrentWorkspace, team: &Team) -> laravel::Result<Option<(Date, Date)>> {
    let last_end = ws
        .query::<Cycle>()
        .filter(Cycle::team_id.eq(team.id))
        .order_by(Cycle::ends_at.desc())
        .value(Cycle::ends_at)
        .await?;
    Ok(next_dates(
        last_end.map(|end| end.to_zoned_datetime(TimeZone::UTC).date()),
        laravel::now().date(),
        team.sprint_length_weeks,
        team.sprint_start_weekday,
    ))
}

/// Without dates the team's sprint cadence decides them; one date alone is refused.
#[laravel::input]
#[validate(authenticated)]
struct StoreCycle {
    #[validate(max_length(255))]
    name: Option<String>,
    #[validate(min_value(1), max_value(4_294_967_295))]
    number: Option<i64>,
    starts_at: Option<Date>,
    #[validate(after_or_equal(starts_at))]
    ends_at: Option<Date>,
    description: Option<String>,
}

/// A day at midnight UTC, as PHP stores a date it was given without a time.
pub(crate) fn midnight(day: Date) -> Timestamp {
    format!("{day}T00:00:00Z")
        .parse()
        .expect("a calendar date is a timestamp")
}

/// Whether a cycle may start or end on `day`: the web route and `cycles-create` both refuse a day
/// the column cannot hold (deviation; PHP's insert fails).
pub(crate) fn in_range(day: Date) -> bool {
    let (first, last): (Date, Date) = (FIRST_DAY.parse().unwrap(), LAST_DAY.parse().unwrap());
    day >= first && day <= last
}

/// The message of a day out of [`in_range`], for the field labelled `label` (`starts at`).
pub(crate) fn out_of_range_text(label: &str) -> String {
    laravel::lang::get!(
        "The :label field must be a valid date.",
        label = laravel::lang::get!(label)
    )
}

fn required_with(field: &str, label: &str, other: &str) -> laravel::Error {
    let text = laravel::lang::get!(
        "The :attribute field is required when :values is present.",
        attribute = laravel::lang::get!(label),
        values = laravel::lang::get!(other)
    );
    InvalidInput::new().with(field, text).into()
}

fn out_of_range(field: &str, label: &str) -> laravel::Error {
    InvalidInput::new().with(field, out_of_range_text(label)).into()
}

/// `POST /cycles?team=KEY`.
pub async fn store(
    ws: CurrentWorkspace,
    Query(query): Query<TeamQuery>,
    request: Request,
) -> laravel::Result<Redirect> {
    let team = team_from_query(&ws, query.team.as_deref()).await??;
    let form: StoreCycle = request.validate().await?;
    let dates = match (form.starts_at, form.ends_at) {
        (None, None) => None,
        (None, Some(_)) => return Err(required_with("starts_at", "starts at", "ends at")),
        (Some(_), None) => return Err(required_with("ends_at", "ends at", "starts at")),
        (Some(first), _) if !in_range(first) => return Err(out_of_range("starts_at", "starts at")),
        (_, Some(last)) if !in_range(last) => return Err(out_of_range("ends_at", "ends at")),
        (Some(first), Some(last)) => Some((midnight(first), midnight(last))),
    };

    let created = create_cycle(
        &ws,
        &team,
        NewCycleInput {
            name: form.name,
            number: form.number.and_then(|number| u32::try_from(number).ok()),
            dates,
            description: form.description,
        },
    )
    .await?;
    let cycle = created.map_err(refused)?;
    Ok(Redirect::to(format!("/cycles/{}?team={}", cycle.number, team.key)))
}

fn refused(error: NewCycleError) -> laravel::Error {
    let (field, message) = match error {
        NewCycleError::NumberTaken => ("number", laravel::lang::get!("The number has already been taken.")),
        NewCycleError::NoNumberLeft => ("team", laravel::lang::get!("No cycle number is left for this team.")),
        NewCycleError::NoDatesLeft => (
            "team",
            laravel::lang::get!("No dates are left for this team's next sprint."),
        ),
    };
    InvalidInput::new().with(field, message).into()
}

#[laravel::input]
#[validate(authenticated)]
struct CloseCycle {
    #[validate(required, one_of(["next", "backlog"]))]
    carry_to: String,
}

/// `POST /cycles/{number}/close?team=KEY` (from the fork): any member may, as with the other writes.
pub async fn close(
    ws: CurrentWorkspace,
    Params(number): Params<String>,
    Query(query): Query<TeamQuery>,
    request: Request,
) -> laravel::Result<Redirect> {
    let number = route_number(&number)?;
    let (team, cycle) = lookup::resolve(&ws, query.team.as_deref(), number).await??;
    let form: CloseCycle = request.validate().await?;
    let carry_to = if form.carry_to == "next" {
        CarryTo::Next
    } else {
        CarryTo::Backlog
    };

    let closed = match planner::close(&ws, &team, &cycle, carry_to).await? {
        Ok(closed) => closed,
        Err(CloseError::AlreadyClosed) => {
            return Err(laravel::abort_with(
                409,
                laravel::lang::get!("This sprint is already closed."),
            ));
        }
        Err(CloseError::NoNextSprint(error)) => return Err(refused(error)),
    };
    inertia::flash(
        "toast",
        json!({ "type": "success", "message": closed_text(&cycle, &closed) }),
    )?;

    Ok(Redirect::back())
}

pub(crate) fn closed_text(cycle: &Cycle, closed: &Closed) -> String {
    let mut text = laravel::lang::get!(":name closed.", name = cycle.name);
    if let Some(next) = &closed.next {
        text.push(' ');
        text.push_str(&match closed.moved {
            1 => laravel::lang::get!("1 issue moves to :next.", next = next.name),
            count => laravel::lang::get!(":count issues move to :next.", count = count, next = next.name),
        });
    }
    if closed.to_backlog > 0 {
        text.push(' ');
        text.push_str(&match closed.to_backlog {
            1 => laravel::lang::get!("1 issue goes back to the backlog."),
            count => laravel::lang::get!(":count issues go back to the backlog.", count = count),
        });
    }
    text
}

#[laravel::input]
#[validate(authenticated)]
struct EditCycle {
    #[validate(required, max_length(255))]
    name: Sometimes<String>,
    description: Sometimes<Option<String>>,
    #[validate(required)]
    starts_at: Sometimes<Date>,
    #[validate(required)]
    ends_at: Sometimes<Date>,
    completed_at: Sometimes<Option<Date>>,
}

/// The validated keys of PHP's `update`. `team_id` and `number` are not in a fill: a request body
/// cannot move or renumber a cycle. There is no order check between the dates (decision D36).
#[derive(Default, Fill)]
#[fills(Cycle)]
pub(crate) struct CycleChanges {
    pub name: Sometimes<String>,
    pub description: Sometimes<Option<String>>,
    pub starts_at: Sometimes<Timestamp>,
    pub ends_at: Sometimes<Timestamp>,
    pub completed_at: Sometimes<Option<Timestamp>>,
}

/// `PATCH /cycles/{number}?team=KEY`: the team and the cycle first (`404` before any validation).
pub async fn update(
    ws: CurrentWorkspace,
    Params(number): Params<String>,
    Query(query): Query<TeamQuery>,
    request: Request,
) -> laravel::Result<Redirect> {
    let number = route_number(&number)?;
    let (_, cycle) = lookup::resolve(&ws, query.team.as_deref(), number).await??;
    let form: EditCycle = request.validate().await?;

    let day = |value: &Sometimes<Date>, field: &str, label: &str| -> laravel::Result<Sometimes<Timestamp>> {
        match value {
            Sometimes::Present(day) if !in_range(*day) => Err(out_of_range(field, label)),
            Sometimes::Present(day) => Ok(Sometimes::Present(midnight(*day))),
            Sometimes::Missing => Ok(Sometimes::Missing),
        }
    };
    let completed_at = match form.completed_at {
        Sometimes::Present(Some(day)) if !in_range(day) => return Err(out_of_range("completed_at", "completed at")),
        Sometimes::Present(Some(day)) => Sometimes::Present(Some(midnight(day))),
        Sometimes::Present(None) => Sometimes::Present(None),
        Sometimes::Missing => Sometimes::Missing,
    };
    ws.update(
        &cycle,
        CycleChanges {
            name: form.name,
            description: form.description,
            starts_at: day(&form.starts_at, "starts_at", "starts at")?,
            ends_at: day(&form.ends_at, "ends_at", "ends at")?,
            completed_at,
        },
    )
    .await?;

    Ok(Redirect::back())
}
