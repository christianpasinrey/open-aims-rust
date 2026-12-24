//! PHP's `LabelWriteController` and `LabelPreviewController`: a team's labels page, quick-create,
//! edit, delete and the hover preview.

use std::collections::HashMap;

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::teams::handlers::team_by_key;
use crate::modules::teams::models::{IssueLabel, Label, Team};

/// Laravel's `validation.unique` for the `name` attribute.
const NAME_TAKEN: &str = "The name has already been taken.";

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
    pub(crate) name: Sometimes<String>,
    #[validate(required.message("The color field must be a string."), max_length(9), invalid = "The color field must be a string.")]
    pub(crate) color: Sometimes<String>,
    #[validate(max_length(255))]
    pub(crate) description: Sometimes<Option<String>>,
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
    let team = team_by_key(&ws, &key).await?;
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

/// The team is resolved before the body is validated, as PHP does: a missing team is a `404`
/// whatever the body holds.
pub async fn store(ws: CurrentWorkspace, Params(key): Params<String>, request: Request) -> laravel::Result<Response> {
    let team = team_by_key(&ws, &key).await?;
    let form: StoreLabel = request.validate().await?;
    let label = first_or_create(&ws, &team, &form).await?;

    if request.wants_json() {
        let body = json!({ "id": label.id, "team_id": label.team_id, "name": label.name, "color": label.color });
        return Ok((StatusCode::CREATED, Json(body)).into_response());
    }

    Ok(Redirect::back().into_response())
}

/// PHP's `firstOrCreate` on (team_id, name): the column's collation makes the match
/// case-insensitive. PHP has no lock, so of two creates of one name the loser's insert meets the
/// unique key and answers `500`; here the team's row is locked first (as `labels-ensure` does), so
/// the second caller waits and finds the first one's label. A writer that does not lock the team
/// (a rename racing the create) is caught by the unique key inside the insert's own savepoint, and
/// the row is read back with a locking read (a plain one would keep the snapshot from before it).
async fn first_or_create(ws: &CurrentWorkspace, team: &Team, form: &StoreLabel) -> laravel::Result<Label> {
    let same_name = || {
        ws.query::<Label>()
            .filter(Label::team_id.eq(team.id) & Label::name.eq(&form.name))
            .order_by(Label::id)
    };
    db::transaction(async |_| {
        ws.lock(team).await?;
        if let Some(label) = same_name().first().await? {
            return Ok(label);
        }
        let inserted = db::transaction(async |_| {
            ws.create(NewLabel {
                team_id: team.id,
                name: form.name.clone(),
                color: form
                    .color
                    .present()
                    .cloned()
                    .unwrap_or_else(|| crate::palette::LABEL.to_string()),
                description: form.description.present().cloned().flatten(),
            })
            .await
        })
        .await;
        match inserted {
            Err(error) if db::is_unique_violation(&error) => same_name().shared_lock().first().await?.ok_or(error),
            result => result,
        }
    })
    .await
}

/// The label is resolved before the body is validated. Renaming onto a name another label of the
/// team has is a validation error on `name` (PHP lets the unique index fail with a `500`); the
/// index stays the backstop for two renames racing, mapped to the same error.
pub async fn update(ws: CurrentWorkspace, Params(id): Params<u64>, request: Request) -> laravel::Result<Redirect> {
    ws.require_admin("Solo los administradores pueden editar etiquetas.")?;
    let label = resolve_label(&ws, id).await?;
    save_label(&ws, &label, request.validate().await?).await?;

    Ok(Redirect::back())
}

pub(crate) async fn save_label(ws: &CurrentWorkspace, label: &Label, input: EditLabel) -> laravel::Result<Label> {
    if let Some(name) = input.name.present() {
        let taken = ws
            .query::<Label>()
            .filter(Label::team_id.eq(label.team_id) & Label::name.eq(name) & Label::id.ne(label.id))
            .exists()
            .await?;
        if taken {
            invalid!(name => laravel::lang::get!(NAME_TAKEN));
        }
    }
    match ws.update(label, input).await {
        Err(error) if db::is_unique_violation(&error) => invalid!(name => laravel::lang::get!(NAME_TAKEN)),
        result => result,
    }
}

pub async fn destroy(ws: CurrentWorkspace, Params(id): Params<u64>) -> laravel::Result<Redirect> {
    ws.require_admin("Solo los administradores pueden eliminar etiquetas.")?;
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

async fn resolve_label(ws: &CurrentWorkspace, id: u64) -> laravel::Result<Label> {
    ws.query::<Label>()
        .filter(Label::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Label not found.")))
}

/// PHP's `withCount('issues')`: per label, the issues of this workspace that are not soft-deleted.
pub(crate) async fn issue_counts(ws: &CurrentWorkspace, label_ids: Vec<u64>) -> laravel::Result<HashMap<u64, u64>> {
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
