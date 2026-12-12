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
        php_round(ratio, 2)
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

/// PHP's `round($value, $places)`: half away from zero on the decimal value, so `0.285` rounds to
/// `0.29` although the double is a hair under it. The scaled value is first cut to 15 significant
/// digits (what PHP's pre-rounding does), which turns `28.499999999999996` into `28.5`.
fn php_round(value: f64, places: i32) -> f64 {
    let factor = 10_f64.powi(places);
    let scaled: f64 = format!("{:.14e}", value * factor).parse().unwrap_or(value * factor);
    scaled.round() / factor
}

#[cfg(test)]
mod tests {
    use super::php_round;

    /// `(completed, total, round(completed / total, 2))` where the naive `(x * 100).round() / 100`
    /// differs, taken from PHP 8.4 (`round($c / $t, 2)`).
    #[test]
    fn rounds_decimal_halves_like_php() {
        for (completed, total, expected) in [
            (23.0, 40.0, 0.58),
            (46.0, 80.0, 0.58),
            (69.0, 120.0, 0.58),
            (92.0, 160.0, 0.58),
            (29.0, 200.0, 0.15),
            (57.0, 200.0, 0.29),
            (113.0, 200.0, 0.57),
            (115.0, 200.0, 0.58),
            (138.0, 240.0, 0.58),
            (161.0, 280.0, 0.58),
            (184.0, 320.0, 0.58),
            (207.0, 360.0, 0.58),
        ] {
            assert_eq!(php_round(completed / total, 2), expected, "{completed}/{total}");
        }
        assert_eq!(php_round(0.285, 2), 0.29);
        assert_eq!(php_round(0.145, 2), 0.15);
        assert_eq!(php_round(1.005, 2), 1.01);
    }

    /// The exact answer is integer arithmetic: half up of `100 * c / t`.
    #[test]
    fn matches_exact_decimal_rounding_for_every_ratio_up_to_400() {
        for total in 1_u64..=400 {
            for completed in 0..=total {
                let exact = ((200 * completed + total) / (2 * total)) as f64 / 100.0;
                #[allow(clippy::cast_precision_loss)]
                let ratio = completed as f64 / total as f64;
                assert_eq!(php_round(ratio, 2), exact, "{completed}/{total}");
            }
        }
    }
}
