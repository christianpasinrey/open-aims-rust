//! Re-running a whole root transaction after a deadlock, with a short random pause: the roots of
//! team creation (`POST /teams`, `teams-create`, workspace onboarding; task 3.11) and the project
//! label attach (Phase 3 close-out, final review I2).

use laravel::db;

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
///
/// **Outermost only.** A deadlock rolls back the whole server-side transaction, so a retry inside a
/// caller's transaction would run again on a connection whose work InnoDB already undid, its
/// statements committing one by one (the framework caps a nested `transaction_with_attempts` at one
/// attempt for this reason). The helper cannot see the depth itself (`laravel-rust-database` 0.3.0
/// exposes it only on an open `Transaction`), so each attempt's transaction calls [`outermost`]
/// first: nested, the root refuses to run at all.
pub async fn retrying_deadlocks<T, F>(attempt: impl FnMut() -> F) -> laravel::Result<T>
where
    F: Future<Output = laravel::Result<T>>,
{
    retrying_conflicts(attempt, |_| false).await
}

/// [`retrying_deadlocks`] that also runs the root again after an error `conflict` recognises: a
/// refusal that a fresh snapshot resolves (a concurrent first insert of the same unique key, which
/// the root's own snapshot cannot see). Same bound, same pause, same outermost-only rule.
pub async fn retrying_conflicts<T, F>(
    mut attempt: impl FnMut() -> F,
    conflict: impl Fn(&laravel::Error) -> bool,
) -> laravel::Result<T>
where
    F: Future<Output = laravel::Result<T>>,
{
    let mut tries = 1;
    loop {
        // Boxed: the future of a whole team creation is deep, and a debug build would overflow the
        // 2 MiB test-thread stack with it inline.
        match Box::pin(attempt()).await {
            Err(error) if tries < TEAM_CREATE_ATTEMPTS && (is_deadlock(&error) || conflict(&error)) => {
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

/// The guard of a root that [`retrying_deadlocks`] runs: `level` is its transaction's
/// (`Transaction::level()`, 1 for the outermost). A client-side check, no statement, so the
/// root's lock stays its first statement.
pub fn outermost(level: usize) -> laravel::Result<()> {
    if level == 1 {
        Ok(())
    } else {
        Err(laravel::Error::msg(
            "a root that retries deadlocks must be the outermost transaction",
        ))
    }
}
