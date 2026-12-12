use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

/// Seconds a statement waits for a row lock before MySQL answers 1205, unless
/// `DB_LOCK_WAIT_TIMEOUT` says otherwise. MySQL's own default (and so PHP's) is 50.
const DEFAULT_LOCK_WAIT_SECONDS: u64 = 5;
/// The largest value MySQL accepts for `innodb_lock_wait_timeout`.
const MAX_LOCK_WAIT_SECONDS: u64 = 1_073_741_824;

#[config::section]
fn database(env: &Env) -> Database {
    // `Database::from_env` names the default connection `postgres` when `DB_CONNECTION` is unset,
    // and the `mysql` connection below would then go unused.
    let mut database = Database {
        default: env.get("DB_CONNECTION").unwrap_or_else(|| "mysql".to_owned()),
        ..Database::default()
    };

    database
        .add_connection(
            "mysql",
            // The PHP schema's `timestamp` columns hold whole seconds, so write whole seconds.
            ConnectionConfig::new("mysql://root@127.0.0.1:3306/open_aims_rust")
                .time_precision(0)
                // Deliberate deviation (framework-notes "Task 2.9"): each wait for a row lock is
                // bounded at `DB_LOCK_WAIT_TIMEOUT` seconds instead of MySQL's 50, so a request
                // behind a held row gets an error before the 30 s handler timeout cuts it off.
                .initialize(lock_wait_statement(env)),
        )
        .apply_env(env);

    database
}

/// The session statement for [`lock_wait_seconds`]. Built once per boot from a number, never from
/// text; leaked because a connection's initial statements are `'static`.
fn lock_wait_statement(env: &Env) -> &'static str {
    format!("SET SESSION innodb_lock_wait_timeout = {}", lock_wait_seconds(env)).leak()
}

/// `DB_LOCK_WAIT_TIMEOUT` as a whole number of seconds; empty, zero or not a number is the
/// default (read as text, so a bad value does not stop the application from booting).
fn lock_wait_seconds(env: &Env) -> u64 {
    env.get::<String>("DB_LOCK_WAIT_TIMEOUT")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map_or(DEFAULT_LOCK_WAIT_SECONDS, |seconds| seconds.min(MAX_LOCK_WAIT_SECONDS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_wait_comes_from_the_environment_or_defaults_to_five_seconds() {
        let seconds = |value: Option<&str>| {
            let env = Env::from_iter(value.map(|value| ("DB_LOCK_WAIT_TIMEOUT", value)));
            lock_wait_seconds(&env)
        };
        assert_eq!(seconds(None), 5);
        assert_eq!(seconds(Some("12")), 12);
        assert_eq!(seconds(Some(" 3 ")), 3);
        for refused in ["0", "", "five", "-1", "2.5"] {
            assert_eq!(seconds(Some(refused)), 5, "{refused:?}");
        }
        assert_eq!(seconds(Some("99999999999")), MAX_LOCK_WAIT_SECONDS);
    }
}
