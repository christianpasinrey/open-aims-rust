//! PHP's `ProjectPreviewController::show`: the hover card of a project reference.

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::text;
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::Issue;
use crate::modules::projects::lookup::{project_by_slug, user_json};
use crate::modules::workspaces::members::member_users;

const SUMMARY_CHARS: usize = 280;

pub async fn show(ws: CurrentWorkspace, Params(slug): Params<String>) -> laravel::Result<Json<Value>> {
    let project = project_by_slug(&ws, &slug).await??;

    let of_project = || ws.query::<Issue>().filter(Issue::project_id.eq(project.id));
    // Trashed issues are never counted, archived ones are; "completed" is `completed_at`, not the state.
    let total = of_project().count().await?;
    let completed = of_project().filter(Issue::completed_at.is_not_null()).count().await?;
    // PHP's JSON drops the zero fraction (`0.0` is `0`, `1.0` is `1`).
    let progress = text::php_number(if total == 0 {
        0.0
    } else {
        #[allow(clippy::cast_precision_loss)]
        let ratio = completed as f64 / total as f64;
        (ratio * 100.0).round() / 100.0
    });
    let lead = member_users(&ws, project.lead_user_id).await?;

    Ok(Json(json!({
        "name": project.name,
        "slug": project.slug,
        "description": summary(project.description.as_deref(), SUMMARY_CHARS),
        "state": project.state,
        "color": project.color,
        "icon": project.icon,
        "start_date": project.start_date.map(|day| day.to_string()),
        "target_date": project.target_date.map(|day| day.to_string()),
        "completed_at": project.completed_at.as_ref().map(iso8601),
        "lead": project.lead_user_id.and_then(|id| lead.get(&id)).map(user_json),
        "issues": { "total": total, "completed": completed, "progress": progress },
    })))
}

/// `strip_tags`, runs of whitespace collapsed to one space and trimmed, cut at `max` characters
/// followed by `…`.
fn summary(body: Option<&str>, max: usize) -> Option<String> {
    let body = body.filter(|body| !body.is_empty())?;
    let stripped = text::strip_tags(body);
    let plain = stripped
        .split([' ', '\t', '\n', '\u{b}', '\u{c}', '\r'])
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if plain.chars().count() <= max {
        return Some(plain);
    }
    Some(format!("{}…", plain.chars().take(max).collect::<String>()))
}
