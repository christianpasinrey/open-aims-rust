//! The team and the label a call names.

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::names::listed;
use crate::mcp::validation::{Validated, php_string, php_trim};
use crate::modules::teams::models::{Label, Team};

/// By its key or its whole name.
pub async fn named_team(ws: &CurrentWorkspace, reference: &str) -> Result<Team, ToolError> {
    let reference = php_trim(reference);
    let mut teams = ws.query::<Team>().order_by(Team::key).get().await?;
    let found = teams
        .iter()
        .position(|team| team.key.eq_ignore_ascii_case(reference))
        .or_else(|| {
            teams
                .iter()
                .position(|team| team.name.to_lowercase() == reference.to_lowercase())
        });
    match found {
        Some(at) => Ok(teams.swap_remove(at)),
        None => Err(ToolError::message(laravel::lang::get!(
            "There is no team “:text” in this workspace. Teams: :teams.",
            text = reference,
            teams = listed(teams.iter().map(|team| format!("{} ({})", team.key, team.name)))
        ))),
    }
}

/// The label `label` names (its name or id), in the team of `team_key` when the call says one.
pub async fn named_label(ws: &CurrentWorkspace, args: &Validated<'_>) -> Result<(Team, Label), ToolError> {
    let reference = args.get("label").map(php_string).unwrap_or_default();
    let reference = php_trim(&reference);
    let key = args.get("team_key").map(php_string).unwrap_or_default();
    let mut labels = ws
        .query::<Label>()
        .order_by(Label::name)
        .order_by(Label::id)
        .get()
        .await?;
    let teams = ws.query::<Team>().get().await?;
    if !php_trim(&key).is_empty() {
        let team = named_team(ws, &key).await?;
        labels.retain(|label| label.team_id == team.id);
    }
    let team_of = |label: &Label| teams.iter().find(|team| team.id == label.team_id);
    let describe = |label: &Label| {
        let key = team_of(label).map_or("", |team| team.key.as_str());
        format!("{} ({key}, id {})", label.name, label.id)
    };
    let matches: Vec<&Label> = labels
        .iter()
        .filter(|label| label.name.to_lowercase() == reference.to_lowercase() || label.id.to_string() == reference)
        .collect();
    match matches.as_slice() {
        [label] => {
            let team = team_of(label).ok_or_else(|| ToolError::failed("a label has a team"))?;
            Ok((team.clone(), (*label).clone()))
        }
        [] => Err(ToolError::message(laravel::lang::get!(
            "There is no label “:text”. Labels: :labels.",
            text = reference,
            labels = listed(labels.iter().map(describe))
        ))),
        several => Err(ToolError::message(laravel::lang::get!(
            "Several labels are called “:text”: :candidates. Repeat with team_key or with its id. Nothing has changed.",
            text = reference,
            candidates = listed(several.iter().map(|label| describe(label)))
        ))),
    }
}
