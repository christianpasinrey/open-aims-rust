use laravel::prelude::*;

/// PHP's `Route::redirect('dashboard', '/issues')`, Fortify's home after login.
#[laravel::auth::page(home)]
pub async fn show() -> Redirect {
    Redirect::to("/issues")
}
