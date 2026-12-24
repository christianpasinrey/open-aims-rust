use laravel::foundation::ApplicationBuilder;
use laravel::validation::PasswordRule;
use laravel::{Application, inertia, model};

use crate::config::proxies::Proxies;
use crate::config::theme::ThemeSettings;
use laravel::cookie::EncryptCookies;

use crate::http::middleware::{
    HandleInertiaRequests, confine_clients, handle_appearance, pin_https, require_workspace, resolve_workspace,
    security_headers, share_workspace,
};
use crate::leaked_password::LeakedPasswordCheck;
use crate::mcp::Registry;
use crate::models::User;
use crate::theme::Theme;
use crate::{guides, modules, routes};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_config(|config, _| refuse_debug_in_production(config.app.env.is_production(), config.app.debug))
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .channels(routes::channels::routes)
                .routes(routes::mcp::routes)
                .routes(routes::oauth::routes)
                .routes(modules::offers::routes::signed)
                .routes(modules::support::routes::public)
                .routes(modules::review::routes::api)
                .health("/up");
        })
        .with_services(|app| {
            app.instance(mcp_registry());
            let production = app.config().app.env.is_production();
            app.instance(password_defaults(production));
            app.instance(Theme::load(app.config().section::<ThemeSettings>()));
            app.instance(LeakedPasswordCheck { enabled: production });
        })
        .with_middleware(|middleware, config| {
            let proxies = config.section::<Proxies>().list();
            if !proxies.is_empty() {
                middleware.trust_proxies(proxies);
            }
            middleware.append(security_headers);
            if config.app.env.is_production() {
                middleware.append(pin_https);
            }
            // PHP's `encryptCookies(except: [...])`: the frontend writes both cookies itself...
            middleware.replace(EncryptCookies::except(["appearance", "sidebar_state"]));
            middleware.web(|web| {
                // Same order as PHP's web group: the workspace resolves before Inertia shares props.
                web.append(handle_appearance)
                    .append(confine_clients)
                    .append(resolve_workspace)
                    .append(require_workspace)
                    .append(share_workspace)
                    .append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

/// With debug on, the framework answers errors with debug pages and JSON 500s that carry the file,
/// line and cause chain, SQL included. Refusing to boot is the only check that cannot be forgotten.
pub fn refuse_debug_in_production(production: bool, debug: bool) {
    if production && debug {
        panic!(
            "APP_DEBUG=true is not allowed when APP_ENV=production: debug responses expose file paths, \
             SQL and the cause chain of every error. Set APP_DEBUG=false."
        );
    }
}

pub fn create() -> Application {
    configure().create()
}

/// PHP's `Password::defaults`: strict in production only, Laravel's minimum of 8 elsewhere. PHP's
/// `uncompromised()` is [`crate::leaked_password::NotLeaked`].
pub fn password_defaults(production: bool) -> PasswordRule {
    if production {
        PasswordRule::min(12).mixed_case().letters().numbers().symbols()
    } else {
        PasswordRule::min(8)
    }
}

/// Every module's `tools()`, then the server's own guides and prompts, in the order
/// PHP lists them (`tests/mcp_contract.rs` checks it).
pub fn mcp_registry() -> Registry {
    let tools = [
        modules::cycles::tools(),
        modules::graphs::tools(),
        modules::initiatives::tools(),
        modules::issues::tools(),
        modules::agents::tools(),
        modules::review::tools(),
        modules::changes::tools(),
        modules::clients::tools(),
        modules::offers::tools(),
        modules::projects::tools(),
        modules::teams::tools(),
        modules::views::tools(),
        modules::workspaces::tools(),
    ]
    .into_iter()
    .flatten()
    .collect();

    Registry::new(tools, guides::resources(), guides::prompts())
}

#[cfg(test)]
mod tests {
    use super::refuse_debug_in_production;

    #[test]
    #[should_panic(expected = "APP_DEBUG=true is not allowed")]
    fn production_with_debug_does_not_boot() {
        refuse_debug_in_production(true, true);
    }

    #[test]
    fn every_other_combination_boots() {
        refuse_debug_in_production(true, false);
        refuse_debug_in_production(false, true);
        refuse_debug_in_production(false, false);
    }
}
