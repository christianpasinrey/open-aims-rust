use laravel::http::{Next, middleware};
use laravel::prelude::*;

/// PHP's `HandleAppearance`: shares the theme the frontend stored in the `appearance` cookie.
/// The cookie is attacker-controlled, so it only selects one of three fixed strings.
#[middleware]
pub async fn handle_appearance(request: Request, next: Next) -> Response {
    laravel::view::share("locale", laravel::lang::locale().replace('_', "-"));
    laravel::view::share("appearance", appearance(request.cookie("appearance").as_deref()));

    next.run(request).await
}

fn appearance(cookie: Option<&str>) -> &'static str {
    match cookie {
        Some("light") => "light",
        Some("dark") => "dark",
        _ => "system",
    }
}
