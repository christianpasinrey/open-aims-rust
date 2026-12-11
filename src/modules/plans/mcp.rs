//! How MCP tools present a plan (PHP: `App\Core\Mcp\AttachesPlan::planSummary`).

use serde_json::{Value, json};

use super::models::Plan;
use crate::models::php_date;

/// The plan's summary, or `null` without a plan.
pub fn plan_summary(plan: Option<&Plan>) -> Value {
    let Some(plan) = plan else {
        return Value::Null;
    };

    json!({
        "id": plan.id,
        "format": plan.format,
        "libs": plan.libs,
        "version": plan.version,
        "content_preview": plan.content.chars().take(500).collect::<String>(),
        "url": laravel::url::to(&format!("/plans/{}/raw", plan.id)),
        "uploaded_at": plan.created_at.as_ref().map(php_date::iso8601),
    })
}
