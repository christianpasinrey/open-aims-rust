//! PHP: `App\Modules\Issues\Mcp\Tools\LabelsEnsure`.
//!
//! "The same label" is PHP's rule: the trimmed name lower-cased with `mb_strtolower`, within one
//! team. The column's collation (`utf8mb4_unicode_ci`, and the unique key `labels_team_id_name_unique`
//! over it) is wider: it also ignores accents, so `Café` and `Cafe` are one label to the database.
//! PHP's second insert then answers a 500 (after the first label was written: PHP has no
//! transaction). Here the label the collation calls the same is reported as existing instead.
//!
//! Safety under two identical concurrent calls (decision D18): the whole find-or-create runs in
//! one transaction that first locks the team's row (`ws.lock`), so the second call waits, then
//! finds what the first created. A label insert by any other writer (the web's quick-create included)
//! takes a shared lock on the team row for its foreign key, so it waits for this transaction too.
//! The unique key stays the backstop for a writer that would not: each insert runs in its own
//! savepoint (a unique violation leaves the transaction usable) and a refusal is read back, with a
//! locking read that sees the other writer's committed row, as "already existed". It also catches
//! two names of one call that only the collation calls equal (`Café`, `Cafe`): the names are looked
//! up once, before the first insert (review M10).

use std::collections::HashMap;

use async_trait::async_trait;
use laravel::db;
use laravel::model::Fill;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::models::{Label, Team};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::palette;

const DESCRIPTION: &str = "Idempotently create labels on a team. Pass the label names you need and any \
     that are missing are created; the ones already there are left untouched (matching is \
     case-insensitive, so \"Bug\" will not be duplicated as \"bug\"). Returns `created` and \
     `existing`. Run this before issues-create / issues-update when you are not sure the labels \
     exist — those tools never create labels and would report unknown names in `labels_unknown` \
     instead.";

const RULES: Rules = &[
    ("team_key", "required|string|max:16"),
    ("labels", "required|array|min:1|max:100"),
    ("labels.*", "string|max:64"),
    ("color", r"nullable|string|max:9|regex:/^#[0-9A-Fa-f]{3,8}$/"),
];

pub struct LabelsEnsure;

#[async_trait]
impl Tool for LabelsEnsure {
    fn name(&self) -> &'static str {
        "labels-ensure"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team_key": { "description": "Team key (e.g. \"LAM\").", "type": "string" },
                "labels": {
                    "description": "Label names to guarantee exist on the team. Matching is case-insensitive.",
                    "items": { "type": "string" },
                    "type": "array",
                },
                "color": {
                    "description": "Hex colour (e.g. \"#22c55e\") applied to labels created by this call. \
                                    Existing labels keep their colour. Defaults to the team label colour.",
                    "type": "string",
                },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["team_key", "labels"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(labels_ensure(ctx, &arguments).await)
    }
}

#[derive(Fill)]
#[fills(Label)]
struct NewLabel {
    team_id: u64,
    name: String,
    color: String,
}

async fn labels_ensure(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&LabelsEnsure, arguments)?;
    let team_key = args.get("team_key").map(php_string).unwrap_or_default();

    let Some(team) = ws
        .query::<Team>()
        .filter(Team::key.eq(team_key.to_ascii_uppercase()))
        .first()
        .await?
    else {
        return Err(ToolError::message(format!(
            "Team '{team_key}' not found in workspace '{}'.",
            ws.workspace().slug
        )));
    };

    // PHP: `$data['color'] ?? null`, then `array_filter` drops a null: the column default applies.
    let color = args.get("color").map_or_else(|| palette::LABEL.to_owned(), php_string);
    let names: Vec<String> = args.items("labels").into_iter().map(php_string).collect();

    let (created, existing) = ensure_labels(&ws, &team, &names, &color).await?;

    Ok(json!({ "team_key": team.key, "created": created, "existing": existing }))
}

/// Finds or creates each name in order, in one transaction (PHP has none: a failure there leaves
/// the labels written before it). Returns what was created and what already existed, each under the
/// name the label has, without repeats. Public so a test can make a later insert fail.
pub async fn ensure_labels(
    ws: &CurrentWorkspace,
    team: &Team,
    names: &[String],
    color: &str,
) -> laravel::Result<(Vec<String>, Vec<String>)> {
    db::transaction(async |_| ensure(ws, team, names, color).await).await
}

/// The team's label of that name, created when it is missing.
pub(crate) async fn ensure_label(
    ws: &CurrentWorkspace,
    team: &Team,
    name: &str,
    color: &str,
) -> laravel::Result<Label> {
    ensure_labels(ws, team, &[name.to_owned()], color).await?;
    ws.query::<Label>()
        .filter(Label::team_id.eq(team.id) & Label::name.eq(name))
        .first_or_fail()
        .await
}

async fn ensure(
    ws: &CurrentWorkspace,
    team: &Team,
    names: &[String],
    color: &str,
) -> laravel::Result<(Vec<String>, Vec<String>)> {
    // Serialises every call that ensures this team's labels: read the names, then insert.
    ws.lock(team).await?;

    let mut by_lower: HashMap<String, String> = ws
        .query::<Label>()
        .filter(Label::team_id.eq(team.id))
        .order_by(Label::id)
        .pluck(Label::name)
        .await?
        .into_iter()
        .map(|name| (name.to_lowercase(), name))
        .collect();

    // The names the lower-case match misses, looked up under the column's collation in one query
    // (review M10). Rows come back only for spellings the collation calls equal to a stored label
    // (accents): only then is each such name looked up on its own, to learn which label it is. Two
    // names of this call that only the collation calls equal meet the unique key on insert, and
    // the second is read back below as existing, as before.
    let missing: Vec<String> = names
        .iter()
        .map(|raw| php_trim(raw))
        .filter(|name| !name.is_empty() && !by_lower.contains_key(&name.to_lowercase()))
        .map(str::to_owned)
        .collect();
    let collation_matches = !missing.is_empty() && !same_by_collation_any(ws, team, missing).await?.is_empty();

    let (mut created, mut existing): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    for raw in names {
        let name = php_trim(raw);
        if name.is_empty() {
            continue;
        }
        let lower = name.to_lowercase();

        let canonical = match by_lower.get(&lower) {
            Some(canonical) => Some(canonical.clone()),
            None if collation_matches => same_by_collation(ws, team, name).await?,
            None => None,
        };
        if let Some(canonical) = canonical {
            by_lower.insert(lower, canonical.clone());
            if !existing.contains(&canonical) {
                existing.push(canonical);
            }
            continue;
        }

        // Its own savepoint: a refusal by the unique key must not spoil the caller's transaction.
        let inserted = db::transaction(async |_| {
            ws.create(NewLabel {
                team_id: team.id,
                name: name.to_owned(),
                color: color.to_owned(),
            })
            .await
        })
        .await;
        match inserted {
            Ok(label) => {
                by_lower.insert(lower, label.name.clone());
                created.push(label.name);
            }
            Err(error) if db::is_unique_violation(&error) => {
                // Another writer created it first; the read below is a locking one (see the function).
                let Some(canonical) = same_by_collation(ws, team, name).await? else {
                    return Err(error);
                };
                by_lower.insert(lower, canonical.clone());
                if !existing.contains(&canonical) {
                    existing.push(canonical);
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok((created, existing))
}

/// The stored names of the team's labels the column's collation calls equal to any of `names`,
/// with the same locking read as [`same_by_collation`].
async fn same_by_collation_any(ws: &CurrentWorkspace, team: &Team, names: Vec<String>) -> laravel::Result<Vec<String>> {
    ws.query::<Label>()
        .filter(Label::team_id.eq(team.id) & Label::name.is_in(names))
        .order_by(Label::id)
        .shared_lock()
        .pluck(Label::name)
        .await
}

/// The team's label whose name the column's collation calls equal to `name` (its stored spelling).
/// A locking read: under REPEATABLE READ a plain read would keep the snapshot taken before another
/// writer committed, and miss the very row that made the insert fail.
async fn same_by_collation(ws: &CurrentWorkspace, team: &Team, name: &str) -> laravel::Result<Option<String>> {
    ws.query::<Label>()
        .filter(Label::team_id.eq(team.id) & Label::name.eq(name))
        .order_by(Label::id)
        .shared_lock()
        .value(Label::name)
        .await
}
