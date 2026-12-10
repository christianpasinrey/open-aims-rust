use laravel::inertia::{self, Page};

pub async fn show() -> Page {
    inertia::render("Welcome", ())
}
