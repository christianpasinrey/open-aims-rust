//! PHP's `LabelWriteController` and `LabelPreviewController`: a team's labels page, quick-create,
//! edit, delete and the hover preview.

use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::{Sometimes, ValidRequest};
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::{IssueLabel, Label, Team};

/// The column default of `labels.color`, which PHP's `store` writes explicitly.
const DEFAULT_COLOR: &str = "#64748b";

#[laravel::input]
#[validate(authenticated)]
pub struct StoreLabel {
    #[validate(required, max_length(80))]
    name: String,
    #[validate(required.message("The color field must be a string."), max_length(9), invalid = "The color field must be a string.")]
    color: Sometimes<String>,
    #[validate(max_length(255))]
    description: Sometimes<Option<String>>,
}

#[laravel::input(fills = Label)]
#[validate(authenticated)]
pub struct EditLabel {
    #[validate(required, max_length(80))]
    name: Sometimes<String>,
    #[validate(required.message("The color field must be a string."), max_length(9), invalid = "The color field must be a string.")]
    color: Sometimes<String>,
    #[validate(max_length(255))]
    description: Sometimes<Option<String>>,
}

#[derive(Fill)]
#[fills(Label)]
struct NewLabel {
    team_id: u64,
    name: String,
    color: String,
    description: Option<String>,
}

pub async fn index(ws: CurrentWorkspace, Params(key): Params<String>) -> laravel::Result<Page> {
    let team = resolve_team(&ws, &key).await?;
    let labels = ws
        .query::<Label>()
        .filter(Label::team_id.eq(team.id))
        .order_by(Label::name)
        .get()
        .await?;
    let mut counts = issue_counts(&ws, labels.iter().map(|label| label.id).collect()).await?;

    Ok(inertia::render(
        "teams/Labels",
        props! {
            team => json!({ "id": team.id, "name": team.name, "key": team.key, "color": team.color }),
            labels => labels.iter().map(|label| json!({
                "id": label.id,
                "name": label.name,
                "color": label.color,
                "description": label.description,
                "issues_count": counts.remove(&label.id).unwrap_or(0),
            })).collect::<Vec<_>>(),
        },
    ))
}

pub async fn store(
    ws: CurrentWorkspace,
    Params(key): Params<String>,
    form: ValidRequest<StoreLabel>,
) -> laravel::Result<Response> {
    let team = resolve_team(&ws, &key).await?;
    let wants_json = form.request().wants_json();

    // PHP's `firstOrCreate` on (team_id, name): the column's collation makes the match case-insensitive.
    let existing = ws
        .query::<Label>()
        .filter(Label::team_id.eq(team.id) & Label::name.eq(&form.name))
        .first()
        .await?;
    let label = match existing {
        Some(label) => label,
        None => {
            ws.create(NewLabel {
                team_id: team.id,
                name: form.name.clone(),
                color: form
                    .color
                    .present()
                    .cloned()
                    .unwrap_or_else(|| DEFAULT_COLOR.to_string()),
                description: form.description.present().cloned().flatten(),
            })
            .await?
        }
    };

    if wants_json {
        let body = json!({ "id": label.id, "team_id": label.team_id, "name": label.name, "color": label.color });
        return Ok((StatusCode::CREATED, Json(body)).into_response());
    }

    Ok(Redirect::back().into_response())
}

pub async fn update(
    ws: CurrentWorkspace,
    Params(id): Params<u64>,
    Valid(input): Valid<EditLabel>,
) -> laravel::Result<Redirect> {
    let label = resolve_label(&ws, id).await?;
    ws.update(&label, input).await?;

    Ok(Redirect::back())
}

pub async fn destroy(ws: CurrentWorkspace, Params(id): Params<u64>) -> laravel::Result<Redirect> {
    let label = resolve_label(&ws, id).await?;
    ws.force_delete(&label).await?;

    Ok(Redirect::back())
}

/// What `LabelPreviewController` meant to answer: PHP counts from the table `issue_label`, which
/// does not exist, so its endpoint is a `500`. Here the count is the label's live issues, as on the
/// labels page.
pub async fn preview(ws: CurrentWorkspace, Params(id): Params<u64>) -> laravel::Result<Json<Value>> {
    let label = resolve_label(&ws, id).await?;
    let team = ws.query::<Team>().filter(Team::id.eq(label.team_id)).first().await?;
    let total = issue_counts(&ws, vec![label.id]).await?.remove(&label.id).unwrap_or(0);

    Ok(Json(json!({
        "id": label.id,
        "name": label.name,
        "color": label.color,
        "description": label.description,
        "team": team.map(|team| json!({ "id": team.id, "name": team.name, "key": team.key })),
        "issues": { "total": total },
    })))
}

async fn resolve_team(ws: &CurrentWorkspace, key: &str) -> laravel::Result<Team> {
    ws.query::<Team>()
        .filter(Team::key.eq(key.to_ascii_uppercase()))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Team not found."))
}

async fn resolve_label(ws: &CurrentWorkspace, id: u64) -> laravel::Result<Label> {
    ws.query::<Label>()
        .filter(Label::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Label not found."))
}

/// PHP's `withCount('issues')`: per label, the issues of this workspace that are not soft-deleted.
async fn issue_counts(ws: &CurrentWorkspace, label_ids: Vec<u64>) -> laravel::Result<HashMap<u64, u64>> {
    let live = ws.query::<Issue>().select_column(Issue::id);
    let rows = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::label_id.is_in(label_ids) & IssueLabel::issue_id.is_in(live))
        .get()
        .await?;
    let mut counts = HashMap::new();
    for row in rows {
        *counts.entry(row.label_id).or_insert(0) += 1;
    }

    Ok(counts)
}
