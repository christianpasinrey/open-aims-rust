//! PHP's `TeamProvisioner`: a team and the six workflow states every team starts with.
//!
//! [`create_team`] is the one entry point for code that makes a team (the `POST /teams` handler now,
//! workspace creation and the `teams-create` tool later): the team and its states are written in one
//! transaction, so a failure while provisioning leaves no team behind.

use std::collections::HashSet;

use laravel::db;
use laravel::model::Fill;
use laravel::validation::InvalidInput;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::teams::models::{Team, WorkflowState};

/// The colour PHP gives a team created without one.
const DEFAULT_COLOR: &str = "#6366f1";
/// `teams.key` is `varchar(8)`.
const KEY_LENGTH: usize = 8;

/// A workflow state a new team starts with.
pub struct DefaultState {
    pub name: &'static str,
    pub kind: &'static str,
    pub color: &'static str,
}

/// `TeamProvisioner::DEFAULT_STATES`, in order: a state's `position` is its index here.
pub const DEFAULT_STATES: [DefaultState; 6] = [
    DefaultState {
        name: "Triage",
        kind: "triage",
        color: "#94a3b8",
    },
    DefaultState {
        name: "Backlog",
        kind: "backlog",
        color: "#64748b",
    },
    DefaultState {
        name: "Todo",
        kind: "unstarted",
        color: "#475569",
    },
    DefaultState {
        name: "In Progress",
        kind: "started",
        color: "#facc15",
    },
    DefaultState {
        name: "Done",
        kind: "completed",
        color: "#10b981",
    },
    DefaultState {
        name: "Canceled",
        kind: "canceled",
        color: "#ef4444",
    },
];

/// What PHP's `create($workspace, $name, $key, $color, $icon)` takes.
#[derive(Debug, Clone)]
pub struct NewTeam {
    pub name: String,
    pub key: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
}

#[derive(Fill)]
#[fills(Team)]
struct TeamRow {
    name: String,
    key: String,
    color: String,
    icon: Option<String>,
}

#[derive(Fill)]
#[fills(WorkflowState)]
struct StateRow {
    team_id: u64,
    name: String,
    kind: String,
    color: String,
    position: u16,
}

/// Creates a team in the door's workspace and provisions it, atomically.
///
/// An empty `key` (or none) is generated from the name and made unique within the workspace; an
/// explicit one is normalised (upper case, letters and digits, at most 8) and not checked here:
/// the table's unique index refuses a duplicate, and callers that want a friendly error check first
/// (the form does). The caller decides who may create teams (PHP: workspace `owner` or `admin`).
///
/// The root of `POST /teams` and `teams-create`: the OUTERMOST transaction, run again after a
/// deadlock ([`retrying_deadlocks`]).
pub async fn create_team(ws: &CurrentWorkspace, input: NewTeam) -> laravel::Result<Team> {
    retrying_deadlocks(|| {
        let input = input.clone();
        async move { db::transaction(async |_| create_team_with(ws, input.clone(), &DEFAULT_STATES).await).await }
    })
    .await
}

/// How many times a root of team creation runs before a deadlock is the answer.
const TEAM_CREATE_ATTEMPTS: u32 = 5;

/// Runs `attempt` (a whole root transaction that starts from the same input and reaches nothing
/// outside the database) again after a deadlock, up to [`TEAM_CREATE_ATTEMPTS`] times, with a short
/// random pause first. While a team creation waits for the workspace lock, later foreign-key locks
/// on the workspace row queue behind it, which can close a cycle with a project create (holding the
/// workspace row, waiting on a team row) and an issue create (holding that team row, waiting on the
/// workspace row); InnoDB picks the team creation, which holds nothing yet, as the victim (review
/// I1, measured in task 3.11). The framework's own retry (`transaction_with_attempts`) runs again at
/// once and met the same cycle three times in a row in one of three probe runs; the pause lets the
/// other two finish first.
pub async fn retrying_deadlocks<T, F>(mut attempt: impl FnMut() -> F) -> laravel::Result<T>
where
    F: Future<Output = laravel::Result<T>>,
{
    let mut tries = 1;
    loop {
        // Boxed: the future of a whole team creation is deep, and a debug build would overflow the
        // 2 MiB test-thread stack with it inline.
        match Box::pin(attempt()).await {
            Err(error) if tries < TEAM_CREATE_ATTEMPTS && is_deadlock(&error) => {
                let jitter = u64::from(laravel::now().timestamp().subsec_nanosecond().unsigned_abs() % 40);
                laravel::task::sleep(std::time::Duration::from_millis(10 + jitter + 20 * u64::from(tries))).await;
                tries += 1;
            }
            result => return result,
        }
    }
}

fn is_deadlock(error: &laravel::Error) -> bool {
    error
        .downcast_ref::<db::DatabaseError>()
        .and_then(db::DatabaseError::as_server_error)
        .is_some_and(|server| server.kind == db::ErrorKind::Deadlock)
}

/// [`create_team`] with the states to provision spelled out; the seam the rollback test uses.
///
/// Team creations of one workspace run one at a time (decision D54): the workspace row is locked
/// first (`ws.lock_workspace`), so the key probes below, plain reads, see every team an earlier
/// creator committed, and a create that loses the race to the same generated key waits for the
/// winner's commit and then takes the next suffix (`DES`, then `DES2`) instead of answering "The key
/// has already been taken.". Neither locking probes nor retrying on the unique index would do
/// without new deadlocks (measured, framework-notes "Task 3.11"). Run it as the outermost
/// transaction, or right after `create_workspace` in the onboarding transaction (whose workspace
/// row that transaction inserted, so no one else can create teams in it).
pub async fn create_team_with(ws: &CurrentWorkspace, input: NewTeam, states: &[DefaultState]) -> laravel::Result<Team> {
    db::transaction(async |_| {
        ws.lock_workspace().await?;
        let name = php_trim(&input.name);
        let name = if name.is_empty() { "Team" } else { name };
        let key = match input.key.as_deref() {
            Some(key) if !key.is_empty() => normalize_key(key),
            _ => unique_key(ws, &generate_key(name)).await?,
        };
        let created = ws
            .create(TeamRow {
                name: name.to_owned(),
                key,
                color: input
                    .color
                    .filter(|color| !color.is_empty())
                    .unwrap_or_else(|| DEFAULT_COLOR.to_owned()),
                icon: input.icon,
            })
            .await;
        let team = match created {
            Ok(team) => team,
            // The unique index is the backstop for what the form's check missed (PHP: a 500).
            Err(error) if db::is_unique_violation(&error) => return Err(key_taken(None).into()),
            Err(error) => return Err(error),
        };
        provision_with(ws, &team, states).await?;
        Ok(team)
    })
    .await
}

/// The validation errors plus `The key has already been taken.`, in the order of PHP's rules
/// (`name`, `key`, `color`, `icon`; a field's own messages first).
pub fn key_taken(errors: Option<InvalidInput>) -> InvalidInput {
    let mut merged = InvalidInput::new();
    for field in ["name", "key", "color", "icon"] {
        if let Some(errors) = &errors {
            for (name, messages) in errors.errors() {
                if name == field {
                    for message in messages {
                        merged.add(field, message.clone());
                    }
                }
            }
        }
        if field == "key" {
            merged.add("key", "The key has already been taken.");
        }
    }
    merged
}

/// Creates the default workflow states of `team` (which must be in the door's workspace).
pub async fn provision(ws: &CurrentWorkspace, team: &Team) -> laravel::Result<()> {
    provision_with(ws, team, &DEFAULT_STATES).await
}

async fn provision_with(ws: &CurrentWorkspace, team: &Team, states: &[DefaultState]) -> laravel::Result<()> {
    for (position, state) in (0_u16..).zip(states) {
        ws.create(StateRow {
            team_id: team.id,
            name: state.name.to_owned(),
            kind: state.kind.to_owned(),
            color: state.color.to_owned(),
            position,
        })
        .await?;
    }
    Ok(())
}

/// PHP's `suggestKey`: the key a team named `name` would get.
pub async fn suggest_key(ws: &CurrentWorkspace, name: &str) -> laravel::Result<String> {
    unique_key(ws, &generate_key(name)).await
}

/// PHP's `trim()` default set.
fn php_trim(value: &str) -> &str {
    value.trim_matches([' ', '\t', '\n', '\r', '\0', '\u{b}'])
}

/// `preg_replace('/[^A-Z0-9]/', '', strtoupper($key))`, cut to 8, or `TEAM` when nothing is left.
pub fn normalize_key(key: &str) -> String {
    let clean: String = key
        .to_ascii_uppercase()
        .chars()
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        .collect();
    if clean.is_empty() {
        "TEAM".to_owned()
    } else {
        clean.chars().take(KEY_LENGTH).collect()
    }
}

/// PHP's `generateKey`: the initials of the first words (up to 4), or the first 3 characters of a
/// single word. PHP's `?: 'TEAM'` also replaces the string `"0"`, which is falsy there.
fn generate_key(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    let words: Vec<&str> = upper
        .split(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit()))
        .filter(|word| !word.is_empty())
        .collect();

    let base: String = if words.len() >= 2 {
        let mut base = String::new();
        for word in &words {
            base.extend(word.chars().next());
            if base.len() >= 4 {
                break;
            }
        }
        base
    } else {
        words
            .first()
            .map(|word| word.chars().take(3).collect())
            .unwrap_or_default()
    };

    if base.is_empty() || base == "0" {
        "TEAM".to_owned()
    } else {
        base.chars().take(KEY_LENGTH).collect()
    }
}

/// PHP's `uniqueKey`: `base`, else `base` cut to leave room for a suffix 2 to 999, else the first 4
/// characters plus the last 4 digits of the Unix time.
///
/// PHP reads once per candidate (up to 999 reads, all under the workspace lock here): the port reads
/// the workspace's keys that start like every candidate does (the base cut to what a three-digit
/// suffix leaves) once, and walks the same sequence in memory (review m4). The column compares
/// case-insensitively, so the comparison here does too.
async fn unique_key(ws: &CurrentWorkspace, base: &str) -> laravel::Result<String> {
    let base = if base.is_empty() { "TEAM" } else { base };
    let common: String = base.chars().take(KEY_LENGTH - 3).collect();
    let taken: HashSet<String> = ws
        .query::<Team>()
        .filter(Team::key.starts_with(&common))
        .pluck(Team::key)
        .await?
        .into_iter()
        .map(|key| key.to_ascii_uppercase())
        .collect();
    let free = |key: &str| !taken.contains(&key.to_ascii_uppercase());
    if free(base) {
        return Ok(base.to_owned());
    }
    for number in 2..1000 {
        let suffix = number.to_string();
        let keep = KEY_LENGTH.saturating_sub(suffix.len()).max(1);
        let candidate = format!("{}{suffix}", base.chars().take(keep).collect::<String>());
        if free(&candidate) {
            return Ok(candidate);
        }
    }
    let seconds = laravel::now().timestamp().as_second().to_string();
    let tail = &seconds[seconds.len().saturating_sub(4)..];
    Ok(format!("{}{tail}", base.chars().take(4).collect::<String>()))
}

/// Keys are unique per workspace, compared by the column's collation (case-insensitively).
pub async fn key_exists(ws: &CurrentWorkspace, key: &str) -> laravel::Result<bool> {
    ws.query::<Team>().filter(Team::key.eq(key)).exists().await
}

#[cfg(test)]
mod tests {
    use super::{generate_key, normalize_key};

    #[test]
    fn keys_follow_php() {
        for (name, key) in [
            ("Engineering", "ENG"),
            ("Design", "DES"),
            ("Patient Care Platform", "PCP"),
            ("a b c d e f", "ABCD"),
            ("!!!", "TEAM"),
            ("0", "TEAM"),
            ("00", "00"),
            ("Ünï", "N"),
            ("x", "X"),
        ] {
            assert_eq!(generate_key(name), key, "{name}");
        }
        assert_eq!(normalize_key("my-key!"), "MYKEY");
        assert_eq!(normalize_key("!!"), "TEAM");
        assert_eq!(normalize_key("abcdefghijk"), "ABCDEFGH");
    }
}
