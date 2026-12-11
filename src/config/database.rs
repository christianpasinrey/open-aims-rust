use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "mysql",
            // The PHP schema's `timestamp` columns hold whole seconds, so write whole seconds.
            ConnectionConfig::new("mysql://root@127.0.0.1:3306/open_aims_rust").time_precision(0),
        )
        .apply_env(env);

    database
}
