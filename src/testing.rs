use laravel::Application;
use laravel::config::database::{Database, Source};
use laravel::foundation::ApplicationBuilder;

/// Every test database is a copy of this one; anything else could be real data.
const TEST_DATABASE_PREFIX: &str = "open_aims_rust_test";

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            // The PHP answers the suite compares with are in English; `tests/spanish.rs` covers `es`.
            ("APP_LOCALE", "en"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .with_config(|config, _| refuse_non_test_database(&config.database))
        .refresh_database()
}

/// Panic before `refresh_database` touches anything unless the default connection is a test database.
fn refuse_non_test_database(database: &Database) {
    let name = database
        .connections
        .get(&database.default)
        .and_then(|connection| database_name(&connection.source));

    if !name
        .as_deref()
        .is_some_and(|name| name.starts_with(TEST_DATABASE_PREFIX))
    {
        panic!(
            "refusing to run tests against database {:?}: the test database name must start with \
             `{TEST_DATABASE_PREFIX}`. Copy `.env.testing.example` to `.env.testing` \
             (without it the harness falls back to `.env`).",
            name.as_deref().unwrap_or("<unknown>")
        );
    }
}

fn database_name(source: &Source) -> Option<String> {
    match source {
        Source::Url(url) => {
            let path = url.split(['?', '#']).next()?.rsplit_once('/')?.1;
            (!path.is_empty()).then(|| path.to_owned())
        }
        Source::MySql(options) | Source::MariaDb(options) => options.database.clone(),
        #[allow(unreachable_patterns)]
        _ => None,
    }
}
