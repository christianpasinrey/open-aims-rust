use laravel::inertia;
use serde_json::json;

/// The message the next page shows in a corner (`resources/js/lib/flashToast.ts`).
pub fn success(message: String) -> laravel::Result<()> {
    show("success", message)
}

pub fn warning(message: String) -> laravel::Result<()> {
    show("warning", message)
}

fn show(kind: &str, message: String) -> laravel::Result<()> {
    inertia::flash("toast", json!({ "type": kind, "message": message }))
}
