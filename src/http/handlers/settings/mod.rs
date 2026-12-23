//! The settings pages, as PHP's `App\Http\Controllers\Settings`.

pub mod developer;
pub mod personal_tokens;
pub mod profile;
pub mod security;

use laravel::inertia::{self, Page};
use laravel::prelude::*;

/// PHP's `Route::redirect('settings', '/settings/profile')`.
pub async fn index() -> Redirect {
    Redirect::to("/settings/profile")
}

pub async fn appearance() -> Page {
    inertia::render("settings/Appearance", ())
}
