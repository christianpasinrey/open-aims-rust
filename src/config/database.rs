use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "mysql",
            // The PHP schema's `timestamp` columns hold whole seconds, so write whole seconds. The
            // driver forces `time_zone = '+00:00'`; PHP never sets it, so MySQL reads Laravel's UTC
            // text in the server's default zone. Restore that default to read PHP's rows as PHP does.
            ConnectionConfig::new("mysql://root@127.0.0.1:3306/open_aims_rust")
                .time_precision(0)
                .initialize("SET time_zone = DEFAULT"),
        )
        .apply_env(env);

    database
}
