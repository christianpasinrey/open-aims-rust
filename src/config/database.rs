use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "mysql",
            // The PHP schema's `timestamp` columns hold whole seconds, so write whole seconds.
            ConnectionConfig::new("mysql://root@127.0.0.1:3306/open_aims_rust")
                .time_precision(0)
                // A row lock not granted within 5 s is an error (1205) instead of a wait of up to
                // MySQL's default 50 s. The write tools retry it (`transaction_with_attempts(3, ..)`
                // retries 1205 too), so a call behind a lock that is never released answers a
                // JSON-RPC error after about 15 s, inside the 30 s handler timeout, instead of
                // being cut off with a 503 by the handler timeout (measured in task 2.9,
                // `a_call_behind_a_held_lock_answers_within_a_bound`).
                .initialize("SET SESSION innodb_lock_wait_timeout = 5"),
        )
        .apply_env(env);

    database
}
