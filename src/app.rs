use laravel::foundation::ApplicationBuilder;
use laravel::validation::PasswordRule;
use laravel::{Application, inertia, model};

use crate::config::proxies::Proxies;
use crate::http::middleware::{HandleInertiaRequests, example_middleware, resolve_workspace};
use crate::mcp::Registry;
use crate::models::User;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .routes(routes::mcp::routes)
                .health("/up");
        })
        .with_services(|app| {
            app.instance(mcp_registry());
            let rule = password_defaults(app.config().app.env.is_production());
            app.instance(rule);
        })
        .with_errors(|errors, _| {
            // Reset tokens and two-factor codes must not reach the session store as old input...
            errors.dont_flash(["token", "code", "recovery_code"]);
        })
        .with_middleware(|middleware, config| {
            let proxies = config.section::<Proxies>().list();
            if !proxies.is_empty() {
                middleware.trust_proxies(proxies);
            }
            middleware.web(|web| {
                // Same order as PHP's web group: the workspace resolves before Inertia shares props.
                web.append(resolve_workspace)
                    .append(inertia::middleware(HandleInertiaRequests))
                    .append(example_middleware);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}

/// PHP's `Password::defaults`: strict in production only, Laravel's minimum of 8 elsewhere. PHP's
/// production rule also has `uncompromised()` (haveibeenpwned), which the framework does not offer.
pub fn password_defaults(production: bool) -> PasswordRule {
    if production {
        PasswordRule::min(12).mixed_case().letters().numbers().symbols()
    } else {
        PasswordRule::min(8)
    }
}

/// Each module adds its `tools()`, `resources()` and `prompts()` here as it is ported.
fn mcp_registry() -> Registry {
    Registry::new(Vec::new(), Vec::new(), Vec::new())
}
